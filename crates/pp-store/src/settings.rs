//! Чтение и запись пользовательских настроек.

use std::collections::BTreeMap;

use pp_domain::Settings;
use serde_json::Value;
use sqlx::SqlitePool;

use crate::error::StoreError;

const UPSERT: &str = "\
INSERT INTO app_settings (key, value, updated_at) \
VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at";

const INSERT_DEFAULT: &str = "\
INSERT INTO app_settings (key, value, updated_at) \
VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
ON CONFLICT(key) DO NOTHING";

/// Загружает настройки целиком, подставляя значения по умолчанию
/// для отсутствующих ключей.
pub async fn load(pool: &SqlitePool) -> Result<Settings, StoreError> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value FROM app_settings ORDER BY key")
            .fetch_all(pool)
            .await?;

    let mut entries = BTreeMap::new();
    for (key, raw) in rows {
        let value: Value =
            serde_json::from_str(&raw).map_err(|source| StoreError::InvalidJson {
                key: key.clone(),
                source,
            })?;
        entries.insert(key, value);
    }

    Ok(Settings::from_entries(&entries)?)
}

/// Записывает полный набор настроек в одной транзакции.
pub async fn save(pool: &SqlitePool, settings: &Settings) -> Result<(), StoreError> {
    let mut transaction = pool.begin().await?;
    for (key, value) in settings.entries() {
        let encoded = serde_json::to_string(&value).map_err(|source| StoreError::InvalidJson {
            key: key.clone(),
            source,
        })?;
        sqlx::query(UPSERT)
            .bind(&key)
            .bind(encoded)
            .execute(&mut *transaction)
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}

/// Добавляет отсутствующие ключи со значениями по умолчанию.
/// Возвращает число реально вставленных строк, поэтому повторный вызов
/// на неизменной базе возвращает `0`.
pub async fn seed_defaults(pool: &SqlitePool, defaults: &Settings) -> Result<u64, StoreError> {
    let mut inserted = 0_u64;
    let mut transaction = pool.begin().await?;
    for (key, value) in defaults.entries() {
        let encoded = serde_json::to_string(&value).map_err(|source| StoreError::InvalidJson {
            key: key.clone(),
            source,
        })?;
        let result = sqlx::query(INSERT_DEFAULT)
            .bind(&key)
            .bind(encoded)
            .execute(&mut *transaction)
            .await?;
        inserted += result.rows_affected();
    }
    transaction.commit().await?;
    Ok(inserted)
}

/// Время последнего изменения настроек (RFC 3339), если записи есть.
pub async fn last_updated_at(pool: &SqlitePool) -> Result<Option<String>, StoreError> {
    let value: Option<String> = sqlx::query_scalar("SELECT MAX(updated_at) FROM app_settings")
        .fetch_one(pool)
        .await?;
    Ok(value)
}
