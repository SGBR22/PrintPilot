//! Журнал событий ядра.

use pp_domain::EventLevel;
use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;

use crate::error::StoreError;

/// Событие ядра, доступное в UI и в диагностике.
#[derive(Debug, Clone, Serialize)]
pub struct AppEvent {
    /// Уникальный идентификатор события.
    pub id: i64,
    /// Уровень значимости.
    pub level: String,
    /// Машинный тип события.
    pub kind: String,
    /// Человекочитаемое описание.
    pub message: String,
    /// Дополнительные данные (JSON), если есть.
    pub payload: Option<Value>,
    /// Момент события (RFC 3339).
    pub created_at: String,
}

const INSERT: &str = "\
INSERT INTO app_events (level, kind, message, payload, created_at) \
VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
RETURNING id";

/// Записывает событие и возвращает его идентификатор.
pub async fn record(
    executor: impl sqlx::SqliteExecutor<'_>,
    level: EventLevel,
    kind: &str,
    message: &str,
    payload: Option<&Value>,
) -> Result<i64, StoreError> {
    let encoded = match payload {
        Some(value) => {
            Some(
                serde_json::to_string(value).map_err(|source| StoreError::InvalidJson {
                    key: kind.to_owned(),
                    source,
                })?,
            )
        }
        None => None,
    };

    let id: i64 = sqlx::query_scalar(INSERT)
        .bind(level.as_str())
        .bind(kind)
        .bind(message)
        .bind(encoded)
        .fetch_one(executor)
        .await?;
    Ok(id)
}

/// Сколько граммов списано с катушки по AMS за период.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpoolUsage {
    /// Катушка склада.
    pub spool_id: String,
    /// Списано, граммы.
    pub spent_g: i64,
}

/// Сумма списаний `ams_usage` по катушкам за последние `days` дней.
///
/// Считается в SQL по журналу, без ограничения на число событий.
pub async fn ams_usage(pool: &SqlitePool, days: i64) -> Result<Vec<SpoolUsage>, StoreError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT json_extract(payload, '$.spool_id') AS spool_id, \
                CAST(SUM(json_extract(payload, '$.spent_g')) AS INTEGER) AS spent \
         FROM app_events \
         WHERE kind = 'ams_usage' \
           AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1) \
           AND json_extract(payload, '$.spool_id') IS NOT NULL \
           AND json_extract(payload, '$.spent_g') > 0 \
         GROUP BY spool_id \
         ORDER BY spent DESC",
    )
    .bind(format!("-{days} days"))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(spool_id, spent_g)| SpoolUsage { spool_id, spent_g })
        .collect())
}

/// Общее число записанных событий.
pub async fn count(pool: &SqlitePool) -> Result<i64, StoreError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_events")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// Последние события в обратном хронологическом порядке.
pub async fn recent(pool: &SqlitePool, limit: i64) -> Result<Vec<AppEvent>, StoreError> {
    let rows: Vec<(i64, String, String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, level, kind, message, payload, created_at \
         FROM app_events ORDER BY id DESC LIMIT ?1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(
            |(id, level, kind, message, payload, created_at)| -> Result<AppEvent, StoreError> {
                let payload = match payload {
                    Some(raw) => Some(serde_json::from_str(&raw).map_err(|source| {
                        StoreError::InvalidJson {
                            key: format!("app_events[{id}].payload"),
                            source,
                        }
                    })?),
                    None => None,
                };
                Ok(AppEvent {
                    id,
                    level,
                    kind,
                    message,
                    payload,
                    created_at,
                })
            },
        )
        .collect()
}
