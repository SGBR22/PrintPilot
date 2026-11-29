//! Регистрация оборудования и жизненный цикл подключений.
//!
//! Один сервис владеет всеми принтерами профиля: задачи опроса, актуальные
//! снимки, кэш кадров камеры и типизированные команды. Транспорты живут в
//! `printer_bambu` и `printer_klipper`; здесь только общий сценарий.

use std::{
    collections::{BTreeMap, HashMap},
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::Utc;
use pp_domain::{
    printer_workspace::PrinterWorkspace,
    printers::{
        ConnectionState, Printer, PrinterCapabilities, PrinterCommand, PrinterConnection,
        PrinterProtocol, PrinterSnapshot, Telemetry,
    },
};
use pp_store::{
    printers::{self as store, Registration},
    printers_workspace,
};
use serde::Deserialize;
use sqlx::SqlitePool;
use tokio::{
    sync::{Mutex, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::{printer_bambu as bambu, printer_klipper as klipper};

/// Ошибки подключения и управления регистрациями.
#[derive(Debug, thiserror::Error)]
pub enum PrinterError {
    #[error("Некорректные параметры принтера")]
    Invalid,
    #[error("Принтер уже зарегистрирован")]
    Duplicate,
    #[error("Принтер не найден")]
    NotFound,
    #[error("Требуется проверить учётные данные или войти в Bambu Cloud")]
    Authentication,
    #[error("Не удалось проверить сертификат MQTT")]
    Tls,
    #[error("Не удалось связаться с принтером или облаком")]
    Network,
    #[error("Принтер не прислал телеметрию вовремя")]
    Timeout,
    #[error("Системное хранилище учётных данных недоступно")]
    Vault,
    #[error("Принтер не поддерживает эту операцию")]
    Unsupported,
    #[error("Принтер занят: дождитесь окончания печати")]
    Busy,
    #[error(transparent)]
    Store(#[from] pp_store::StoreError),
}

/// Входные параметры. Access Code используется только для Bambu LAN,
/// API key — только для Klipper.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterInput {
    pub name: String,
    pub serial: String,
    pub model: Option<String>,
    pub connection: PrinterConnection,
    pub access_code: Option<String>,
    pub tls_pin: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Debug)]
struct Job {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

type Snapshots = BTreeMap<String, PrinterSnapshot>;

/// Кадр камеры и момент его получения.
type CachedFrame = (Instant, Vec<u8>);

/// Владелец регистраций и источника актуальных снимков.
#[derive(Clone)]
pub struct PrinterService {
    pool: SqlitePool,
    namespace: Arc<str>,
    stop: CancellationToken,
    jobs: Arc<Mutex<HashMap<String, Job>>>,
    snapshots: watch::Sender<Snapshots>,
    http: reqwest::Client,
    camera: Arc<Mutex<HashMap<String, CachedFrame>>>,
    /// Команды выполняются по одной: два одновременных перемещения не должны
    /// обгонять друг друга.
    commands: Arc<Mutex<()>>,
}

impl std::fmt::Debug for PrinterService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PrinterService")
            .field("namespace", &self.namespace)
            .field("http", &self.http)
            .finish_non_exhaustive()
    }
}

impl PrinterService {
    /// Восстанавливает регистрации текущего профиля.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку, если не удалось создать HTTP-клиент или прочитать
    /// сохранённые регистрации.
    pub async fn start(
        pool: SqlitePool,
        namespace: String,
        stop: CancellationToken,
    ) -> Result<Self, PrinterError> {
        let service = Self {
            pool,
            namespace: namespace.into(),
            stop,
            jobs: Default::default(),
            snapshots: watch::channel(BTreeMap::new()).0,
            http: klipper::client()?,
            camera: Default::default(),
            commands: Default::default(),
        };
        let mut jobs = service.jobs.lock().await;
        for row in store::list(&service.pool).await? {
            service.launch(&mut jobs, row);
        }
        drop(jobs);
        Ok(service)
    }

    /// Подписка на объединённое состояние оборудования.
    pub fn subscribe(&self) -> watch::Receiver<Snapshots> {
        self.snapshots.subscribe()
    }

    /// Актуальный снимок одного принтера.
    ///
    /// # Errors
    ///
    /// Возвращает [`PrinterError::NotFound`], если регистрации нет.
    pub fn snapshot(&self, id: &str) -> Result<PrinterSnapshot, PrinterError> {
        self.snapshots
            .borrow()
            .get(id)
            .cloned()
            .ok_or(PrinterError::NotFound)
    }

    /// Получает отпечаток сертификата без передачи учётных данных.
    pub async fn certificate(&self, address: IpAddr) -> Result<String, PrinterError> {
        if address.is_unspecified() || address.is_multicast() {
            return Err(PrinterError::Invalid);
        }
        tokio::time::timeout(Duration::from_secs(6), bambu::fingerprint(address))
            .await
            .map_err(|_| PrinterError::Timeout)?
    }

    /// Проверяет связь до сохранения регистрации.
    pub async fn check(&self, input: PrinterInput) -> Result<(), PrinterError> {
        let (row, supplied) = registration(String::new(), input)?;
        let secret = self.secret(&row, supplied).await?;
        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                tokio::time::timeout(
                    Duration::from_secs(10),
                    klipper::discover(&self.http, &row, secret.as_deref()),
                )
                .await
                .map_err(|_| PrinterError::Timeout)??;
                Ok(())
            }
            _ => {
                let secret = secret.ok_or(PrinterError::Authentication)?;
                let mut telemetry = Telemetry::default();
                tokio::time::timeout(
                    Duration::from_secs(10),
                    bambu::reports(&row, secret, |report| bambu::merge(&mut telemetry, report)),
                )
                .await
                .map_err(|_| PrinterError::Timeout)?
            }
        }
    }

    /// Сохраняет настройки и запускает ровно одну задачу для регистрации.
    pub async fn save(
        &self,
        id: Option<String>,
        input: PrinterInput,
    ) -> Result<Printer, PrinterError> {
        let mut jobs = self.jobs.lock().await;
        let rows = store::list(&self.pool).await?;
        let previous = match &id {
            Some(id) => Some(
                rows.iter()
                    .find(|row| &row.printer.id == id)
                    .ok_or(PrinterError::NotFound)?,
            ),
            None => None,
        };
        let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut input = input;
        if let Some(old) = previous {
            if let (
                PrinterConnection::Local {
                    address,
                    protocol: PrinterProtocol::Bambu,
                    ..
                },
                PrinterConnection::Local {
                    address: old_address,
                    protocol: PrinterProtocol::Bambu,
                    ..
                },
            ) = (&input.connection, &old.printer.connection)
            {
                if address == old_address
                    && input
                        .serial
                        .trim()
                        .eq_ignore_ascii_case(&old.printer.serial)
                {
                    if input.tls_pin.is_none() {
                        input.tls_pin.clone_from(&old.tls_pin);
                    }
                } else if input.access_code.as_ref().is_none_or(String::is_empty) {
                    return Err(PrinterError::Authentication);
                }
            }
        }
        let (mut row, supplied) = registration(id.clone(), input)?;
        if rows
            .iter()
            .any(|other| other.printer.id != id && other.printer.serial == row.printer.serial)
        {
            return Err(PrinterError::Duplicate);
        }
        let old_ref = previous.and_then(|other| other.secret_ref.clone());
        let mut new_ref = None;
        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Bambu,
                ..
            } => {
                if let Some(secret) = supplied {
                    let key = format!("local-{}", uuid::Uuid::new_v4());
                    self.put_secret(&key, secret).await?;
                    new_ref = Some(key.clone());
                    row.secret_ref = Some(key);
                } else {
                    row.secret_ref = old_ref.clone();
                    if old_ref.is_none() {
                        return Err(PrinterError::Authentication);
                    }
                }
            }
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                if let Some(secret) = supplied {
                    let key = format!("klipper-{}", uuid::Uuid::new_v4());
                    self.put_secret(&key, secret).await?;
                    new_ref = Some(key.clone());
                    row.secret_ref = Some(key);
                } else {
                    // API key не обязателен: локальная сеть Moonraker может
                    // доверять клиенту без учётных данных.
                    row.secret_ref = old_ref.clone();
                }
            }
            PrinterConnection::Cloud { .. } => {
                self.secret(&row, None)
                    .await?
                    .ok_or(PrinterError::Authentication)?;
            }
        }
        if let Err(error) = store::save(&self.pool, &row).await {
            if let Some(key) = new_ref {
                self.erase_secret(&key).await;
            }
            return Err(error.into());
        }
        stop_job(jobs.remove(&id)).await;
        if let Some(key) = old_ref.filter(|key| Some(key) != row.secret_ref.as_ref()) {
            self.erase_secret(&key).await;
        }
        let printer = row.printer.clone();
        self.launch(&mut jobs, row);
        Ok(printer)
    }

    /// Удаляет регистрацию и завершает её подключение.
    pub async fn remove(&self, id: &str) -> Result<(), PrinterError> {
        let mut jobs = self.jobs.lock().await;
        let row = store::list(&self.pool)
            .await?
            .into_iter()
            .find(|row| row.printer.id == id)
            .ok_or(PrinterError::NotFound)?;
        store::remove(&self.pool, id).await?;
        stop_job(jobs.remove(id)).await;
        self.snapshots.send_modify(|snapshots| {
            snapshots.remove(id);
        });
        if let Some(key) = row.secret_ref {
            self.erase_secret(&key).await;
        }
        // Токен Bambu Cloud принадлежит аккаунту, а не принтеру. Когда снята
        // последняя регистрация этого аккаунта, секрет больше не нужен:
        // иначе bearer-токен оставался бы в системном хранилище бессрочно.
        if let PrinterConnection::Cloud { account_id } = &row.printer.connection {
            let still_used = store::list(&self.pool).await?.iter().any(|other| {
                matches!(
                    &other.printer.connection,
                    PrinterConnection::Cloud { account_id: other_account } if other_account == account_id
                )
            });
            if !still_used {
                self.erase_secret(account_id).await;
            }
        }
        Ok(())
    }

    /// Отправляет типизированную команду принтеру.
    ///
    /// # Errors
    ///
    /// Возвращает [`PrinterError::Busy`], если команда требует простоя, а
    /// принтер печатает, и ошибку транспорта, если команда не принята.
    pub async fn command(&self, id: &str, command: PrinterCommand) -> Result<(), PrinterError> {
        command.validate().map_err(|_| PrinterError::Invalid)?;
        let row = self.row(id).await?;
        if command.needs_idle() && self.is_busy(id) {
            return Err(PrinterError::Busy);
        }
        let secret = self.secret(&row, None).await?;
        let _gate = self.commands.lock().await;
        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                let profile = klipper::discover(&self.http, &row, secret.as_deref()).await?;
                klipper::command(&self.http, &row, secret.as_deref(), &profile, &command).await
            }
            _ => {
                let secret = secret.ok_or(PrinterError::Authentication)?;
                bambu::command(&row, secret, &command).await
            }
        }
    }

    /// Возвращает один кадр с камеры принтера.
    ///
    /// Кадр кэшируется на полсекунды: несколько вкладок и виджетов не должны
    /// открывать отдельные потоки к принтеру.
    pub async fn camera_frame(&self, id: &str) -> Result<Vec<u8>, PrinterError> {
        if let Some((at, frame)) = self.camera.lock().await.get(id) {
            if at.elapsed() < Duration::from_millis(500) {
                return Ok(frame.clone());
            }
        }
        let row = self.row(id).await?;
        let secret = self.secret(&row, None).await?;
        let frame = match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                let profile = klipper::discover(&self.http, &row, secret.as_deref()).await?;
                let url = profile.camera_snapshot.ok_or(PrinterError::Unsupported)?;
                tokio::time::timeout(
                    Duration::from_secs(8),
                    klipper::snapshot(&self.http, &row, secret.as_deref(), &url),
                )
                .await
                .map_err(|_| PrinterError::Timeout)??
            }
            _ => {
                let code = secret.ok_or(PrinterError::Authentication)?;
                tokio::time::timeout(Duration::from_secs(8), bambu::frame(&row, &code))
                    .await
                    .map_err(|_| PrinterError::Timeout)??
            }
        };
        self.camera
            .lock()
            .await
            .insert(id.to_owned(), (Instant::now(), frame.clone()));
        Ok(frame)
    }

    /// Текущая компоновка рабочего места принтера.
    pub async fn workspace(&self) -> Result<PrinterWorkspace, PrinterError> {
        Ok(printers_workspace::load(&self.pool)
            .await?
            .unwrap_or_default())
    }

    /// Сохраняет компоновку рабочего места принтера.
    pub async fn save_workspace(&self, workspace: &PrinterWorkspace) -> Result<(), PrinterError> {
        printers_workspace::save(&self.pool, workspace).await?;
        Ok(())
    }

    /// Возвращает компоновку к раскладке по умолчанию.
    pub async fn reset_workspace(&self) -> Result<(), PrinterError> {
        printers_workspace::reset(&self.pool).await?;
        Ok(())
    }

    /// Останавливает и дожидается сетевых задач.
    pub async fn shutdown(&self) {
        self.stop.cancel();
        for (_, job) in self.jobs.lock().await.drain() {
            stop_job(Some(job)).await;
        }
    }

    async fn row(&self, id: &str) -> Result<Registration, PrinterError> {
        store::list(&self.pool)
            .await?
            .into_iter()
            .find(|row| row.printer.id == id)
            .ok_or(PrinterError::NotFound)
    }

    fn is_busy(&self, id: &str) -> bool {
        let snapshots = self.snapshots.borrow();
        let Some(snapshot) = snapshots.get(id) else {
            return false;
        };
        matches!(
            snapshot.telemetry.state.as_deref(),
            Some("RUNNING" | "PREPARE" | "PAUSE" | "printing" | "paused")
        )
    }

    fn launch(&self, jobs: &mut HashMap<String, Job>, row: Registration) {
        let id = row.printer.id.clone();
        let mut snapshot = PrinterSnapshot {
            printer: row.printer.clone(),
            connection: ConnectionState::Connecting,
            stale: true,
            received_at: None,
            telemetry: Default::default(),
            capabilities: initial_capabilities(&row),
        };
        self.snapshots.send_modify(|snapshots| {
            snapshots.insert(id.clone(), snapshot.clone());
        });
        let service = self.clone();
        let stop = self.stop.child_token();
        let task_stop = stop.clone();
        let task = tokio::spawn(async move {
            let mut delay = 1;
            loop {
                let result = tokio::select! {
                    _ = task_stop.cancelled() => break,
                    result = service.run(&row, &mut snapshot, &mut delay) => result,
                };
                snapshot.stale = true;
                snapshot.connection = match result {
                    Err(PrinterError::Authentication | PrinterError::Vault) => {
                        ConnectionState::AuthenticationRequired
                    }
                    _ => ConnectionState::Disconnected,
                };
                service.publish(&snapshot);
                let jitter = rand::random_range(0..500);
                tokio::select! {
                    _ = task_stop.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_millis(delay * 1000 + jitter)) => {}
                }
                delay = (delay * 2).min(30);
            }
        });
        jobs.insert(id, Job { stop, task });
    }

    async fn run(
        &self,
        row: &Registration,
        snapshot: &mut PrinterSnapshot,
        delay: &mut u64,
    ) -> Result<(), PrinterError> {
        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => self.run_klipper(row, snapshot, delay).await,
            _ => self.run_bambu(row, snapshot, delay).await,
        }
    }

    async fn run_bambu(
        &self,
        row: &Registration,
        snapshot: &mut PrinterSnapshot,
        delay: &mut u64,
    ) -> Result<(), PrinterError> {
        let secret = self
            .secret(row, None)
            .await?
            .ok_or(PrinterError::Authentication)?;
        snapshot.connection = ConnectionState::Connecting;
        self.publish(snapshot);
        let mut next = snapshot.clone();
        let (last_report, mut reports_received) = watch::channel(tokio::time::Instant::now());
        let connection = bambu::reports(row, secret, |report| {
            if bambu::merge(&mut next.telemetry, report) {
                next.connection = ConnectionState::Connected;
                next.received_at = Some(Utc::now());
                next.stale = false;
                next.capabilities = bambu::capabilities(row, &next.telemetry);
                *delay = 1;
                *snapshot = next.clone();
                self.publish(snapshot);
                last_report.send_replace(tokio::time::Instant::now());
            }
            false
        });
        let silence = async {
            loop {
                let deadline = *reports_received.borrow_and_update() + Duration::from_secs(65);
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => return Err(PrinterError::Timeout),
                    changed = reports_received.changed() => {
                        if changed.is_err() { return Err(PrinterError::Network); }
                    }
                }
            }
        };
        tokio::select! { result = connection => result, result = silence => result }
    }

    async fn run_klipper(
        &self,
        row: &Registration,
        snapshot: &mut PrinterSnapshot,
        delay: &mut u64,
    ) -> Result<(), PrinterError> {
        let secret = self.secret(row, None).await?;
        snapshot.connection = ConnectionState::Connecting;
        self.publish(snapshot);
        let profile = klipper::discover(&self.http, row, secret.as_deref()).await?;
        let mut next = snapshot.clone();
        next.capabilities = klipper::capabilities(&profile);
        *snapshot = next.clone();
        let mut failures = 0;
        loop {
            match klipper::query(&self.http, row, secret.as_deref(), &profile).await {
                Ok(telemetry) => {
                    failures = 0;
                    next.telemetry = telemetry;
                    next.connection = ConnectionState::Connected;
                    next.received_at = Some(Utc::now());
                    next.stale = false;
                    *delay = 1;
                    *snapshot = next.clone();
                    self.publish(snapshot);
                }
                Err(error) => {
                    failures += 1;
                    if failures >= 3 {
                        return Err(error);
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    fn publish(&self, snapshot: &PrinterSnapshot) {
        self.snapshots.send_modify(|snapshots| {
            snapshots.insert(snapshot.printer.id.clone(), snapshot.clone());
        });
    }

    async fn secret(
        &self,
        row: &Registration,
        supplied: Option<String>,
    ) -> Result<Option<String>, PrinterError> {
        if let Some(secret) = supplied {
            return Ok(Some(secret));
        }
        match &row.printer.connection {
            PrinterConnection::Local { .. } => match &row.secret_ref {
                Some(key) => Ok(Some(self.vault(key, |entry| entry.get_password()).await?)),
                // Klipper может работать без API key, Bambu LAN — нет.
                None => match row.printer.connection.protocol() {
                    PrinterProtocol::Klipper => Ok(None),
                    PrinterProtocol::Bambu => Err(PrinterError::Authentication),
                },
            },
            PrinterConnection::Cloud { account_id } => Ok(Some(
                self.vault(account_id, |entry| entry.get_password()).await?,
            )),
        }
    }

    pub(crate) async fn put_secret(&self, key: &str, secret: String) -> Result<(), PrinterError> {
        self.vault(key, move |entry| entry.set_password(&secret))
            .await
    }

    async fn erase_secret(&self, key: &str) {
        if self
            .vault(key, |entry| entry.delete_credential())
            .await
            .is_err()
        {
            tracing::warn!("could not remove an obsolete printer credential");
        }
    }

    async fn vault<T: Send + 'static>(
        &self,
        key: &str,
        action: impl FnOnce(keyring::Entry) -> keyring::Result<T> + Send + 'static,
    ) -> Result<T, PrinterError> {
        let service = self.namespace.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || keyring::Entry::new(&service, &key).and_then(action))
            .await
            .map_err(|_| PrinterError::Vault)?
            .map_err(|error| match error {
                keyring::Error::NoEntry => PrinterError::Authentication,
                _ => PrinterError::Vault,
            })
    }
}

async fn stop_job(job: Option<Job>) {
    if let Some(job) = job {
        job.stop.cancel();
        let _ = job.task.await;
    }
}

/// Возможности, известные до первого отчёта.
fn initial_capabilities(_row: &Registration) -> PrinterCapabilities {
    PrinterCapabilities {
        camera: false,
        ams: false,
        controls: true,
        jog: true,
        macros: Vec::new(),
    }
}

/// Нормализует и проверяет серийный номер.
fn validate_serial(serial: &str) -> Result<String, PrinterError> {
    let serial = serial.trim().to_ascii_uppercase();
    if serial.is_empty()
        || serial.len() > 64
        || !serial.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(PrinterError::Invalid);
    }
    Ok(serial)
}

/// Стабильный серийный номер для Klipper: адрес без разделителей.
fn derived_serial(address: IpAddr) -> String {
    let digits: String = address
        .to_string()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|symbol| symbol.to_ascii_uppercase())
        .collect();
    format!("KLIPPER{digits}")
}

fn registration(
    id: String,
    input: PrinterInput,
) -> Result<(Registration, Option<String>), PrinterError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 128 {
        return Err(PrinterError::Invalid);
    }
    if input
        .model
        .as_ref()
        .is_some_and(|model| model.chars().count() > 80)
    {
        return Err(PrinterError::Invalid);
    }
    let secret = input
        .access_code
        .or(input.api_key)
        .filter(|value| !value.is_empty());
    if secret.as_ref().is_some_and(|value| value.len() > 128) {
        return Err(PrinterError::Invalid);
    }

    let tls_pin = match &input.connection {
        PrinterConnection::Local {
            protocol: PrinterProtocol::Bambu,
            ..
        } => {
            let pin = input
                .tls_pin
                .as_deref()
                .unwrap_or_default()
                .replace(':', "")
                .to_ascii_lowercase();
            if pin.len() != 64 || !pin.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(PrinterError::Tls);
            }
            Some(pin)
        }
        _ => None,
    };
    let serial = match &input.connection {
        PrinterConnection::Local {
            address,
            protocol: PrinterProtocol::Klipper,
            port,
        } => {
            if address.is_unspecified() || address.is_multicast() {
                return Err(PrinterError::Invalid);
            }
            if port.is_some_and(|port| port == 0) {
                return Err(PrinterError::Invalid);
            }
            if input.serial.trim().is_empty() {
                derived_serial(*address)
            } else {
                validate_serial(&input.serial)?
            }
        }
        PrinterConnection::Local { address, .. } => {
            if address.is_unspecified() || address.is_multicast() {
                return Err(PrinterError::Invalid);
            }
            validate_serial(&input.serial)?
        }
        PrinterConnection::Cloud { account_id } => {
            if !account_id.split_once(':').is_some_and(|(region, user)| {
                matches!(region, "global" | "china")
                    && !user.is_empty()
                    && user.len() <= 80
                    && user
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            }) {
                return Err(PrinterError::Invalid);
            }
            validate_serial(&input.serial)?
        }
    };
    // Каждая ветка подключения уже проверена выше; здесь остаётся собрать
    // регистрацию и вернуть секрет, если он передан.
    Ok((
        Registration {
            printer: Printer {
                id,
                name,
                serial,
                model: input.model,
                connection: input.connection,
            },
            secret_ref: None,
            tls_pin,
        },
        secret,
    ))
}

impl std::fmt::Debug for PrinterInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PrinterInput")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> IpAddr {
        text.parse().expect("ip address")
    }

    #[test]
    fn klipper_serial_is_derived_from_address_when_missing() {
        let input = PrinterInput {
            name: "Воркшоп".into(),
            serial: String::new(),
            model: None,
            connection: PrinterConnection::Local {
                address: address("192.168.1.30"),
                protocol: PrinterProtocol::Klipper,
                port: None,
            },
            access_code: None,
            tls_pin: None,
            api_key: None,
        };
        let (row, secret) = registration("id".into(), input).expect("registration");
        assert_eq!(row.printer.serial, "KLIPPER192168130");
        assert!(secret.is_none());
    }

    #[test]
    fn klipper_does_not_require_tls_pin_or_access_code() {
        let input = PrinterInput {
            name: "Klipper".into(),
            serial: "MYPRINTER".into(),
            model: Some("Voron 2.4".into()),
            connection: PrinterConnection::Local {
                address: address("10.0.0.5"),
                protocol: PrinterProtocol::Klipper,
                port: Some(7125),
            },
            access_code: None,
            tls_pin: None,
            api_key: Some("secret".into()),
        };
        let (row, secret) = registration("id".into(), input).expect("registration");
        assert!(row.tls_pin.is_none());
        assert_eq!(secret.as_deref(), Some("secret"));
    }

    #[test]
    fn bambu_still_requires_pin_and_serial() {
        let input = PrinterInput {
            name: "Bambu".into(),
            serial: "01P00A000000001".into(),
            model: Some("P1S".into()),
            connection: PrinterConnection::Local {
                address: address("192.168.1.20"),
                protocol: PrinterProtocol::Bambu,
                port: None,
            },
            access_code: Some("12345678".into()),
            tls_pin: None,
            api_key: None,
        };
        assert!(matches!(
            registration("id".into(), input),
            Err(PrinterError::Tls)
        ));

        let input = PrinterInput {
            name: "Bambu".into(),
            serial: "01P00A000000001".into(),
            model: None,
            connection: PrinterConnection::Local {
                address: address("192.168.1.20"),
                protocol: PrinterProtocol::Bambu,
                port: None,
            },
            access_code: None,
            tls_pin: Some("a".repeat(64)),
            api_key: None,
        };
        let (row, secret) = registration("id".into(), input).expect("registration");
        assert_eq!(row.tls_pin.as_deref(), Some("a".repeat(64).as_str()));
        assert!(secret.is_none());
    }

    #[test]
    fn unspecified_and_zero_port_are_rejected() {
        for (address_text, port) in [("0.0.0.0", None), ("192.168.1.10", Some(0))] {
            let input = PrinterInput {
                name: "Klipper".into(),
                serial: "K".into(),
                model: None,
                connection: PrinterConnection::Local {
                    address: address(address_text),
                    protocol: PrinterProtocol::Klipper,
                    port,
                },
                access_code: None,
                tls_pin: None,
                api_key: None,
            };
            assert!(matches!(
                registration("id".into(), input),
                Err(PrinterError::Invalid)
            ));
        }
    }
}
