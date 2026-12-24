//! Сборка и жизненный цикл ядра.
//!
//! Порядок запуска: пути → журналирование → пул и PRAGMA → миграции → значения
//! по умолчанию → сервисы → маршрутизатор → bind → сервер. Порядок остановки
//! обратный: сигнал → graceful shutdown сервера → закрытие пула.
//!
//! Настройки, код и зависимость от `data/print_pilot.db` не затрагиваются:
//! ядро всегда работает со своим файлом `studio.sqlite3`.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use chrono::Utc;
use pp_api::ApiState;
use pp_domain::{EventLevel, SETTINGS_SCHEMA_VERSION, Settings};
use pp_service::{
    DashboardService, SettingsService, SpoolService, SystemDescriptor, SystemService,
};
use pp_store::{events, meta, settings};
use rand::RngCore;
use serde_json::json;
use sqlx::SqlitePool;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use crate::config::CoreConfig;
use crate::error::InitError;
use crate::logging::{self, LogGuard};
use crate::paths::{AppPaths, PathSource};

/// Размер токена локальной сессии в байтах.
pub const SESSION_TOKEN_BYTES: usize = 32;

/// Сколько ждём завершения HTTP-сервера при остановке.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// Публичные сведения о запущенном ядре.
#[derive(Debug, Clone)]
pub struct CoreInfo {
    /// Адрес прослушивания.
    pub addr: SocketAddr,
    /// Базовый URL API (`http://127.0.0.1:<port>`).
    pub base_url: String,
    /// Токен локальной сессии.
    pub session_token: String,
    /// Версия ядра.
    pub app_version: &'static str,
    /// Запущено ли внутри десктопной оболочки.
    pub is_desktop: bool,
    /// Пути приложения.
    pub paths: AppPaths,
}

/// Запущенное ядро. Остановка — только через [`Core::shutdown`].
pub struct Core {
    info: CoreInfo,
    cancel: CancellationToken,
    server: JoinHandle<()>,
    pool: SqlitePool,
    printers: pp_service::printers::PrinterService,
    assistant: pp_service::assistant::AssistantService,
    mobile: pp_service::MobileService,
    settings: SettingsService,
    _log_guard: Option<LogGuard>,
}

impl fmt::Debug for Core {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Core")
            .field("addr", &self.info.addr)
            .field("db", &self.info.paths.db_path)
            .finish_non_exhaustive()
    }
}

impl Core {
    /// Сведения для фронтенда и диагностики.
    #[must_use]
    pub fn info(&self) -> &CoreInfo {
        &self.info
    }

    /// Базовый URL API.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.info.base_url
    }

    /// Токен локальной сессии.
    #[must_use]
    pub fn session_token(&self) -> &str {
        &self.info.session_token
    }

    /// Клон сигнала остановки: позволяет внешнему коду инициировать shutdown.
    #[must_use]
    pub fn cancel_token(&self) -> CancellationToken {
        self.cancel.clone()
    }

    /// Обслуживает ли программа телефон.
    #[must_use]
    pub fn serves_phone(&self) -> bool {
        self.mobile.desired().borrow().enabled
    }

    /// Настройки: оболочке нужны язык и поведение при закрытии окна.
    #[must_use]
    pub fn settings(&self) -> &SettingsService {
        &self.settings
    }

    /// Дожидается сигнала остановки извне (API, Ctrl+C, оболочка).
    pub async fn wait_for_shutdown(&self) {
        self.cancel.cancelled().await;
    }

    /// Корректно останавливает ядро.
    ///
    /// Идемпотентность обеспечивает владелец: [`Core`] потребляется по значению.
    pub async fn shutdown(self) -> Result<(), InitError> {
        info!("shutting down core");
        self.cancel.cancel();

        match tokio::time::timeout(SHUTDOWN_TIMEOUT, self.server).await {
            Ok(Ok(())) => {}
            Ok(Err(join_error)) => warn!(error = %join_error, "http server task ended abnormally"),
            Err(_) => warn!("http server did not stop within timeout"),
        }

        if let Err(error) = events::record(
            &self.pool,
            EventLevel::Info,
            "core_stopped",
            "ядро остановлено",
            None,
        )
        .await
        {
            warn!(error = %error, "failed to record shutdown event");
        }

        self.assistant.stop().await;
        self.printers.shutdown().await;
        self.pool.close().await;
        info!("core stopped");
        Ok(())
    }
}

/// Поднимает ядро и возвращает управление, когда API готов принимать запросы.
pub async fn bootstrap(config: CoreConfig) -> Result<Core, InitError> {
    let paths = resolve_paths(&config)?;
    paths.ensure_directories()?;

    let log_guard = logging::init(&paths.log_dir, &config.log_filter)?;

    match start(config, paths).await {
        Ok(mut core) => {
            core._log_guard = Some(log_guard);
            Ok(core)
        }
        Err(error) => {
            error!(%error, "core failed to start");
            Err(error)
        }
    }
}

/// Запуск после включения журнала: любая ошибка отсюда попадает в файл.
async fn start(config: CoreConfig, paths: AppPaths) -> Result<Core, InitError> {
    let changes = pp_service::ChangeFeed::default();
    let feed = changes.clone();
    let pool =
        pp_store::connect_watched(&paths.db_path, move |table| feed.table_written(table)).await?;
    pp_store::backup_before_migrate(&pool, &paths.db_path).await?;
    let migration_report = pp_store::migrate(&pool).await?;
    let seeded = settings::seed_defaults(&pool, &Settings::default()).await?;
    meta::ensure_install(
        &pool,
        &uuid::Uuid::new_v4().to_string(),
        SETTINGS_SCHEMA_VERSION,
    )
    .await?;

    let system = SystemService::new(
        pool.clone(),
        SystemDescriptor {
            data_dir: paths.data_dir_display(),
            log_dir: paths.log_dir_display(),
            db_path: paths.db_path_display(),
            is_desktop: config.desktop,
            started_at: Utc::now(),
            app_version: pp_domain::APP_VERSION.to_owned(),
            build_target: pp_domain::build_target(),
        },
    );

    let session_token = generate_session_token();
    let cancel = CancellationToken::new();
    let downloads = directories::UserDirs::new()
        .and_then(|dirs| dirs.download_dir().map(std::path::Path::to_path_buf));

    let settings_service = SettingsService::new(pool.clone());
    let mut state = ApiState::new(
        settings_service.clone(),
        SpoolService::new(pool.clone()),
        DashboardService::new(pool.clone()),
        system,
        pp_service::AmsSyncService::new(pool.clone()),
        pp_service::LabService::new(pool.clone()),
        pp_service::HistoryService::new(pool.clone())
            .with_files(paths.data_dir.join("prints"), downloads),
        session_token.clone(),
        cancel.clone(),
    );

    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.bind_port)))
        .await
        .map_err(|source| InitError::Bind {
            port: config.bind_port,
            source,
        })?;
    let addr = listener.local_addr()?;
    let install_id = meta::get(&pool, meta::KEY_INSTALL_ID)
        .await?
        .ok_or(pp_service::printers::PrinterError::Vault)?;
    let cloud_login = pp_service::printer_cloud::CloudLogin::new()?;
    let printers = pp_service::printers::PrinterService::start(
        pool.clone(),
        format!("PrintPilot Studio/{install_id}"),
        cancel.child_token(),
    )
    .await?;
    state.printers = Some(printers.clone());
    spawn_ams_usage(
        printers.subscribe(),
        state.ams_sync.clone(),
        cancel.child_token(),
    );
    tokio::spawn(
        state
            .history
            .clone()
            .run(printers.clone(), cancel.child_token()),
    );
    let bridge = pp_service::BridgeService::new(
        printers.clone(),
        pool.clone(),
        &state.history,
        paths.data_dir.join("bridge"),
        cancel.child_token(),
    );
    state.bridge = Some(bridge.clone());
    // Порты и сеть не должны задерживать запуск программы.
    tokio::spawn(async move { bridge.resume().await });
    let assistant = pp_service::assistant::AssistantService::new(
        paths.data_dir.join("assistant"),
        pp_service::assistant::ToolContext {
            spools: state.spools.clone(),
            system: state.system.clone(),
            printers: Some(printers.clone()),
            lab: state.lab.clone(),
            pool: pool.clone(),
        },
    );
    state.assistant = Some(assistant.clone());
    state.cloud_login = Some(std::sync::Arc::new(cloud_login));
    let mobile = pp_service::MobileService::new(
        pool.clone(),
        printers.clone(),
        changes.clone(),
        paths.data_dir.join("mobile"),
    )
    .await?;
    state.changes = changes;
    state.mobile = Some(mobile.clone());
    tokio::spawn(crate::mobile_server::run(
        mobile.clone(),
        pp_api::phone_router(state.clone()),
        cancel.child_token(),
    ));
    let app = pp_api::router(state);

    let server_cancel = cancel.clone();
    let server = tokio::spawn(async move {
        let result = axum::serve(listener, app)
            .with_graceful_shutdown(async move { server_cancel.cancelled().await })
            .await;
        if let Err(error) = result {
            error!(error = %error, "http server terminated with error");
        }
    });

    let payload = json!({
        "addr": addr.to_string(),
        "migrations_total": migration_report.total,
        "migrations_applied_now": migration_report.applied_now,
        "seeded_settings": seeded,
        "desktop": config.desktop,
    });
    if let Err(error) = events::record(
        &pool,
        EventLevel::Info,
        "core_started",
        "ядро запущено",
        Some(&payload),
    )
    .await
    {
        warn!(error = %error, "failed to record startup event");
    }

    info!(
        %addr,
        db = %paths.db_path.display(),
        migrations = migration_report.total,
        "core ready"
    );

    let info = CoreInfo {
        addr,
        base_url: format!("http://{addr}"),
        session_token,
        app_version: pp_domain::APP_VERSION,
        is_desktop: config.desktop,
        paths,
    };

    if let Some(path) = config.bootstrap_file.as_deref() {
        write_bootstrap_file(path, &info)?;
    }

    Ok(Core {
        info,
        cancel,
        server,
        pool,
        printers,
        assistant,
        mobile,
        settings: settings_service,
        _log_guard: None,
    })
}

/// Пишет адрес API и токен сессии в файл (dev/e2e-режим).
///
/// Обычный запуск этот файл не создаёт: токен не должен попадать на диск.
fn write_bootstrap_file(path: &Path, info: &CoreInfo) -> Result<(), InitError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let payload = json!({
        "base_url": info.base_url,
        "session_token": info.session_token,
        "app_version": info.app_version,
        "is_desktop": info.is_desktop,
        "pid": std::process::id(),
    });

    std::fs::write(path, serde_json::to_vec_pretty(&payload)?)?;
    warn!(
        path = %path.display(),
        "bootstrap file written: dev-only feature, token is persisted on disk"
    );
    Ok(())
}

fn resolve_paths(config: &CoreConfig) -> Result<AppPaths, InitError> {
    match &config.data_dir_override {
        Some(dir) => Ok(AppPaths::for_data_dir(dir.clone(), PathSource::Custom)),
        None => AppPaths::resolve(),
    }
}

fn generate_session_token() -> String {
    let mut bytes = [0_u8; SESSION_TOKEN_BYTES];
    rand::rng().fill_bytes(&mut bytes);
    let mut token = String::with_capacity(SESSION_TOKEN_BYTES * 2);
    for byte in bytes {
        token.push_str(&format!("{byte:02x}"));
    }
    token
}

/// Автосписание катушек склада по AMS.
///
/// Следит за снимками принтеров и, когда меняется процент остатка в лотках
/// AMS, списывает привязанные катушки. Без изменений база не трогается.
fn spawn_ams_usage(
    mut snapshots: tokio::sync::watch::Receiver<
        std::collections::BTreeMap<String, pp_domain::printers::PrinterSnapshot>,
    >,
    ams_sync: pp_service::AmsSyncService,
    cancel: CancellationToken,
) {
    tokio::spawn(async move {
        let mut seen: std::collections::HashMap<String, pp_domain::printers::AmsState> =
            std::collections::HashMap::new();
        loop {
            tokio::select! {
                () = cancel.cancelled() => break,
                changed = snapshots.changed() => if changed.is_err() { break },
            }
            let current: Vec<(String, pp_domain::printers::AmsState)> = snapshots
                .borrow_and_update()
                .iter()
                .filter_map(|(id, snapshot)| Some((id.clone(), snapshot.telemetry.ams.clone()?)))
                .collect();
            for (printer_id, ams) in current {
                // Климат и выбранный лоток меняются часто, а склада не касаются.
                let mut key = ams.clone();
                for unit in &mut key.units {
                    unit.humidity = None;
                    unit.temperature = None;
                    unit.trays.iter_mut().for_each(|tray| tray.active = false);
                }
                if seen.get(&printer_id) == Some(&key) {
                    continue;
                }
                match ams_sync.refresh_weights(&printer_id, &ams).await {
                    Ok(count) => {
                        if count > 0 {
                            tracing::info!(printer = %printer_id, count, "ams usage recorded");
                        }
                        seen.insert(printer_id, key);
                    }
                    Err(error) => tracing::warn!(%error, "ams usage refresh failed"),
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_token_is_long_and_hex() {
        let token = generate_session_token();
        assert_eq!(token.len(), SESSION_TOKEN_BYTES * 2);
        assert!(token.chars().all(|ch| ch.is_ascii_hexdigit()));
    }

    #[test]
    fn session_tokens_differ_between_launches() {
        assert_ne!(generate_session_token(), generate_session_token());
    }
}
