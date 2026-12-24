//! Телефоны, подключённые к программе.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::error::StoreError;

/// Подключённый телефон.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct Device {
    /// Идентификатор (UUID v4).
    pub id: String,
    /// Имя, которое телефон назвал при подключении.
    pub name: String,
    /// Когда подключён (RFC 3339).
    pub created_at: String,
    /// Когда был на связи (RFC 3339).
    pub last_seen_at: String,
}

/// Все телефоны, недавние сверху.
pub async fn list(pool: &SqlitePool) -> Result<Vec<Device>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT id, name, created_at, last_seen_at FROM mobile_devices \
         ORDER BY last_seen_at DESC, id",
    )
    .fetch_all(pool)
    .await?)
}

/// Добавляет телефон.
pub async fn insert(
    pool: &SqlitePool,
    device: &Device,
    token_hash: &str,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO mobile_devices (id, name, token_hash, created_at, last_seen_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(&device.id)
    .bind(&device.name)
    .bind(token_hash)
    .bind(&device.created_at)
    .bind(&device.last_seen_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Телефон с таким хешем токена.
pub async fn by_token(pool: &SqlitePool, token_hash: &str) -> Result<Option<Device>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT id, name, created_at, last_seen_at FROM mobile_devices WHERE token_hash = ?1",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?)
}

/// Отмечает, что телефон на связи.
pub async fn seen(pool: &SqlitePool, id: &str, at: &str) -> Result<(), StoreError> {
    sqlx::query("UPDATE mobile_devices SET last_seen_at = ?2 WHERE id = ?1")
        .bind(id)
        .bind(at)
        .execute(pool)
        .await?;
    Ok(())
}

/// Отзывает доступ. Возвращает `false`, если телефона уже нет.
pub async fn remove(pool: &SqlitePool, id: &str) -> Result<bool, StoreError> {
    let result = sqlx::query("DELETE FROM mobile_devices WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}
