//! Подключение к SQLite, PRAGMA-настройки и миграции.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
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
    connect_watched(db_path, |_| {}).await
}

/// То же, но `on_write` получает имя таблицы при каждой записи.
///
/// Ловит запись из любого места программы, поэтому новый сценарий не может
/// забыть сообщить об изменении. Вызывается до фиксации транзакции и из потока
/// SQLite: обработчик обязан быть мгновенным, а перечитывать данные — позже.
pub async fn connect_watched(
    db_path: &Path,
    on_write: impl Fn(&str) + Clone + Send + Sync + 'static,
) -> Result<SqlitePool, StoreError> {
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
        .after_connect(move |connection, _| {
            let on_write = on_write.clone();
            Box::pin(async move {
                connection
                    .lock_handle()
                    .await?
                    .set_update_hook(move |change| on_write(change.table));
                Ok(())
            })
        })
        .connect_with(options)
        .await?;

    info!(path = %db_path.display(), "sqlite pool ready");
    Ok(pool)
}

/// Копирует базу, если к ней сейчас применятся новые миграции.
///
/// Возвращает путь копии; `None` — база новая или уже обновлена. Хранится одна
/// копия, `backups/studio-before-update.sqlite3` рядом с базой: прежнюю она
/// заменяет, только когда записана целиком.
pub async fn backup_before_migrate(
    pool: &SqlitePool,
    db_path: &Path,
) -> Result<Option<PathBuf>, StoreError> {
    if applied_migrations(pool).await? == 0 {
        return Ok(None);
    }
    let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_all(pool)
        .await?;
    if MIGRATIONS
        .iter()
        .all(|migration| applied.contains(&migration.version))
    {
        return Ok(None);
    }

    let dir = db_path.with_file_name("backups");
    let target = dir.join("studio-before-update.sqlite3");
    let partial = target.with_extension("partial");
    let written = write_copy(pool, &dir, &partial, &target).await;
    if let Err(error) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(StoreError::Backup {
            path: target.display().to_string(),
            reason: error.to_string(),
        });
    }
    info!(path = %target.display(), "database backed up before migration");
    Ok(Some(target))
}

async fn write_copy(
    pool: &SqlitePool,
    dir: &Path,
    partial: &Path,
    target: &Path,
) -> Result<(), StoreError> {
    std::fs::create_dir_all(dir)?;
    // Остаток прерванной попытки: в непустой файл VACUUM INTO не пишет.
    match std::fs::remove_file(partial) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let path = partial
        .to_str()
        .ok_or_else(|| std::io::Error::other("path is not valid UTF-8"))?;
    // В отличие от копирования файла, захватывает и данные из WAL.
    sqlx::query("VACUUM INTO ?1")
        .bind(path)
        .execute(pool)
        .await?;
    std::fs::OpenOptions::new()
        .write(true)
        .open(partial)?
        .sync_all()?;
    std::fs::rename(partial, target)?;
    Ok(())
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
