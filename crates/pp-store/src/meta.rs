//! Служебные метаданные установки.

use sqlx::SqlitePool;

use crate::error::StoreError;

/// Идентификатор установки (генерируется один раз при первом старте).
pub const KEY_INSTALL_ID: &str = "install_id";
/// Версия схемы настроек, записанная ядром.
pub const KEY_SCHEMA_VERSION: &str = "schema_version";
/// Момент первого запуска ядра.
pub const KEY_FIRST_STARTED_AT: &str = "first_started_at";

const UPSERT: &str = "\
INSERT INTO app_meta (key, value, updated_at) \
VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at";

const INSERT_IF_ABSENT: &str = "\
INSERT INTO app_meta (key, value, updated_at) \
VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
ON CONFLICT(key) DO NOTHING";

/// Читает служебное значение.
pub async fn get(pool: &SqlitePool, key: &str) -> Result<Option<String>, StoreError> {
    let value: Option<String> = sqlx::query_scalar("SELECT value FROM app_meta WHERE key = ?1")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(value)
}

/// Записывает (или перезаписывает) служебное значение.
pub async fn put(pool: &SqlitePool, key: &str, value: &str) -> Result<(), StoreError> {
    sqlx::query(UPSERT)
        .bind(key)
        .bind(value)
        .execute(pool)
        .await?;
    Ok(())
}

/// Инициализирует метаданные установки при первом старте.
///
/// `install_id` и `first_started_at` пишутся только если отсутствуют,
/// версия схемы обновляется всегда.
pub async fn ensure_install(
    pool: &SqlitePool,
    install_id: &str,
    schema_version: i64,
) -> Result<(), StoreError> {
    let mut transaction = pool.begin().await?;

    sqlx::query(INSERT_IF_ABSENT)
        .bind(KEY_INSTALL_ID)
        .bind(install_id)
        .execute(&mut *transaction)
        .await?;

    sqlx::query(INSERT_IF_ABSENT)
        .bind(KEY_FIRST_STARTED_AT)
        .bind(chrono::Utc::now().to_rfc3339())
        .execute(&mut *transaction)
        .await?;

    sqlx::query(UPSERT)
        .bind(KEY_SCHEMA_VERSION)
        .bind(schema_version.to_string())
        .execute(&mut *transaction)
        .await?;

    transaction.commit().await?;
    Ok(())
}
