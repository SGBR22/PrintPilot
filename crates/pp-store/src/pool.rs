//! Подключение к SQLite, PRAGMA-настройки и миграции.

use std::path::Path;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Executor, SqlitePool};
use tracing::info;

use crate::error::StoreError;

/// Встроенные миграции. Путь считается от каталога крейта `pp-store`.
pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

/// Таймаут ожидания блокировки записи SQLite.
pub const BUSY_TIMEOUT: Duration = Duration::from_millis(5_000);

/// Результат применения миграций при старте.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MigrationReport {
    /// Всего миграций, известных бинарю.
    pub total: i64,
    /// Сколько миграций применилось в этот запуск.
    pub applied_now: i64,
}

/// Открывает пул соединений, при необходимости создавая каталог и файл БД.
///
/// Режим WAL и `busy_timeout` включены по умолчанию: это снимает класс ошибок
/// `database is locked`, который проявлялся в предыдущей реализации.
pub async fn connect(db_path: &Path) -> Result<SqlitePool, StoreError> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(BUSY_TIMEOUT)
        .foreign_keys(true)
        .pragma("temp_store", "memory");

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await?;

    info!(path = %db_path.display(), "sqlite pool ready");
    Ok(pool)
}

/// Применяет миграции. Функция идемпотентна.
pub async fn migrate(pool: &SqlitePool) -> Result<MigrationReport, StoreError> {
    let before = applied_migrations(pool).await?;
    MIGRATIONS.run(pool).await?;
    let total = applied_migrations(pool).await?;
    let report = MigrationReport {
        total,
        applied_now: total - before,
    };
    info!(
        total = report.total,
        applied_now = report.applied_now,
        "migrations applied"
    );
    Ok(report)
}

/// Сколько миграций уже применено к базе.
pub async fn applied_migrations(pool: &SqlitePool) -> Result<i64, StoreError> {
    let exists: Option<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_optional(pool)
    .await?;

    if exists.is_none() {
        return Ok(0);
    }

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// Текущий режим журнала SQLite (`wal`, `delete`, …).
pub async fn journal_mode(pool: &SqlitePool) -> Result<String, StoreError> {
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(pool)
        .await?;
    Ok(mode.to_lowercase())
}

/// Текущий `busy_timeout` в миллисекундах.
pub async fn busy_timeout_ms(pool: &SqlitePool) -> Result<i64, StoreError> {
    let value: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
        .fetch_one(pool)
        .await?;
    Ok(value)
}

/// Проверка жизнеспособности соединения.
pub async fn ping(pool: &SqlitePool) -> Result<(), StoreError> {
    pool.execute("SELECT 1").await?;
    Ok(())
}
