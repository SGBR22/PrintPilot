//! Долговременная память помощника: короткие факты и предпочтения пользователя.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::error::StoreError;

/// Сколько фактов хранится; при переполнении вытесняются самые старые.
pub const MAX_FACTS: i64 = 500;

/// Факт, который помощник запомнил.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fact {
    /// Идентификатор.
    pub id: i64,
    /// Текст факта.
    pub text: String,
    /// Когда запомнен (RFC 3339).
    pub created_at: String,
}

/// Все факты, сначала новые.
pub async fn list(pool: &SqlitePool) -> Result<Vec<Fact>, StoreError> {
    let rows: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, text, created_at FROM assistant_memory ORDER BY id DESC")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, text, created_at)| Fact {
            id,
            text,
            created_at,
        })
        .collect())
}

/// Запоминает факт (повтор не дублируется) и вытесняет самые старые сверх предела.
pub async fn add(pool: &SqlitePool, text: &str) -> Result<(), StoreError> {
    let mut tx = pool.begin().await?;
    // Повтор того же факта поднимает его наверх, а не создаёт копию.
    sqlx::query("DELETE FROM assistant_memory WHERE text = ?1")
        .bind(text)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO assistant_memory (text, created_at) \
         VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
    )
    .bind(text)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM assistant_memory WHERE id NOT IN \
         (SELECT id FROM assistant_memory ORDER BY id DESC LIMIT ?1)",
    )
    .bind(MAX_FACTS)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Меняет текст факта; `false`, если факта нет.
pub async fn update(pool: &SqlitePool, id: i64, text: &str) -> Result<bool, StoreError> {
    let done = sqlx::query("UPDATE assistant_memory SET text = ?2 WHERE id = ?1")
        .bind(id)
        .bind(text)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

/// Удаляет факт; `false`, если факта нет.
pub async fn delete(pool: &SqlitePool, id: i64) -> Result<bool, StoreError> {
    let done = sqlx::query("DELETE FROM assistant_memory WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

/// Забывает всё.
pub async fn clear(pool: &SqlitePool) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM assistant_memory")
        .execute(pool)
        .await?;
    Ok(())
}
