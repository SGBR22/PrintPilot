//! Сценарии диагностики ядра: здоровье, конфигурация запуска, журнал событий.

use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, Utc};
use pp_store::{AppEvent, events, pool};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::error::ServiceError;

/// Неизменяемые сведения о запущенном ядре, собранные при старте.
#[derive(Debug, Clone, Serialize)]
pub struct SystemDescriptor {
    /// Каталог данных приложения.
    pub data_dir: String,
    /// Каталог журналов.
    pub log_dir: String,
    /// Полный путь к файлу БД.
    pub db_path: String,
    /// Запущено ли ядро внутри десктопной оболочки.
    pub is_desktop: bool,
    /// Момент запуска ядра.
    pub started_at: DateTime<Utc>,
    /// Версия ядра.
    pub app_version: String,
    /// Целевая платформа сборки.
    pub build_target: String,
}

/// Состояние базы данных для экрана диагностики.
#[derive(Debug, Clone, Serialize)]
pub struct DbHealth {
    /// Путь к файлу БД.
    pub path: String,
    /// Режим журнала SQLite.
    pub journal_mode: String,
    /// Число применённых миграций.
    pub migrations_applied: i64,
    /// Число записанных событий ядра.
    pub events: i64,
}

/// Ответ проверки здоровья ядра.
#[derive(Debug, Clone, Serialize)]
pub struct HealthReport {
    /// Всегда `ok`: эндпоинт отвечает только когда ядро живо.
    pub status: &'static str,
    /// Версия ядра.
    pub version: String,
    /// Время работы с момента старта, мс.
    pub uptime_ms: u64,
    /// Момент старта.
    pub started_at: DateTime<Utc>,
    /// Состояние базы данных.
    pub db: DbHealth,
}

/// Описание запущенного ядра для UI и поддержки.
#[derive(Debug, Clone, Serialize)]
pub struct SystemReport {
    /// Имя продукта.
    pub app_name: String,
    /// Версия ядра.
    pub app_version: String,
    /// Версия HTTP API.
    pub api_version: String,
    /// Целевая платформа сборки.
    pub build_target: String,
    /// Операционная система.
    pub os: String,
    /// Архитектура.
    pub arch: String,
    /// Запущено ли внутри десктопной оболочки.
    pub is_desktop: bool,
    /// Каталог данных.
    pub data_dir: String,
    /// Каталог журналов.
    pub log_dir: String,
    /// Путь к файлу БД.
    pub db_path: String,
    /// Момент старта.
    pub started_at: DateTime<Utc>,
    /// Время работы, мс.
    pub uptime_ms: u64,
}

/// Сервис диагностики ядра.
#[derive(Debug, Clone)]
pub struct SystemService {
    pool: SqlitePool,
    descriptor: Arc<SystemDescriptor>,
    started: Instant,
}

impl SystemService {
    /// Создаёт сервис; `started` фиксирует точку отсчёта uptime.
    #[must_use]
    pub fn new(pool: SqlitePool, descriptor: SystemDescriptor) -> Self {
        Self {
            pool,
            descriptor: Arc::new(descriptor),
            started: Instant::now(),
        }
    }

    /// Проверка живости вместе с фактическим состоянием БД.
    pub async fn health(&self) -> Result<HealthReport, ServiceError> {
        let journal_mode = pool::journal_mode(&self.pool).await?;
        let migrations_applied = pool::applied_migrations(&self.pool).await?;
        let events = events::count(&self.pool).await?;

        Ok(HealthReport {
            status: "ok",
            version: pp_domain::APP_VERSION.to_owned(),
            uptime_ms: self.uptime_ms(),
            started_at: self.descriptor.started_at,
            db: DbHealth {
                path: self.descriptor.db_path.clone(),
                journal_mode,
                migrations_applied,
                events,
            },
        })
    }

    /// Статическое описание запущенного ядра.
    #[must_use]
    pub fn report(&self) -> SystemReport {
        SystemReport {
            app_name: pp_domain::APP_NAME.to_owned(),
            app_version: self.descriptor.app_version.clone(),
            api_version: pp_domain::API_VERSION.to_owned(),
            build_target: self.descriptor.build_target.clone(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            is_desktop: self.descriptor.is_desktop,
            data_dir: self.descriptor.data_dir.clone(),
            log_dir: self.descriptor.log_dir.clone(),
            db_path: self.descriptor.db_path.clone(),
            started_at: self.descriptor.started_at,
            uptime_ms: self.uptime_ms(),
        }
    }

    /// Число миллисекунд с момента старта ядра.
    #[must_use]
    pub fn uptime_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Записывает событие жизненного цикла в журнал.
    pub async fn record_event(
        &self,
        level: pp_domain::EventLevel,
        kind: &str,
        message: &str,
        payload: Option<&serde_json::Value>,
    ) -> Result<i64, ServiceError> {
        Ok(events::record(&self.pool, level, kind, message, payload).await?)
    }

    /// Последние события для экрана диагностики.
    pub async fn recent_events(&self, limit: i64) -> Result<Vec<AppEvent>, ServiceError> {
        let limit = limit.clamp(1, 200);
        Ok(events::recent(&self.pool, limit).await?)
    }

    /// Расход филамента по AMS за последние `days` дней (1..=365).
    pub async fn ams_usage(&self, days: i64) -> Result<Vec<pp_store::SpoolUsage>, ServiceError> {
        Ok(events::ams_usage(&self.pool, days.clamp(1, 365)).await?)
    }

    /// Общее число событий в журнале.
    pub async fn event_count(&self) -> Result<i64, ServiceError> {
        Ok(events::count(&self.pool).await?)
    }
}
