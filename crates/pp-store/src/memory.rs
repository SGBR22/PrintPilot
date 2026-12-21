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
    /// Помощник вывел его сам, а не записал пользователь.
    pub learned: bool,
    /// Насколько факт помогал: растёт от 👍, падает от 👎.
    pub score: i64,
}

/// Все факты, сначала новые.
pub async fn list(pool: &SqlitePool) -> Result<Vec<Fact>, StoreError> {
    let rows: Vec<(i64, String, String, bool, i64)> = sqlx::query_as(
        "SELECT id, text, created_at, learned, score FROM assistant_memory ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, text, created_at, learned, score)| Fact {
            id,
            text,
            created_at,
            learned,
            score,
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

/// Забывает всё: факты и опыт.
pub async fn clear(pool: &SqlitePool) -> Result<(), StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM assistant_memory")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM assistant_episodes")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Записывает вывод, который помощник сделал сам; `false`, если он уже известен.
pub async fn learn(pool: &SqlitePool, text: &str) -> Result<bool, StoreError> {
    let known: Option<i64> = sqlx::query_scalar("SELECT id FROM assistant_memory WHERE text = ?1")
        .bind(text)
        .fetch_optional(pool)
        .await?;
    if known.is_some() {
        return Ok(false);
    }
    add(pool, text).await?;
    sqlx::query("UPDATE assistant_memory SET learned = 1 WHERE text = ?1")
        .bind(text)
        .execute(pool)
        .await?;
    Ok(true)
}

/// Сколько разговоров хранится; первыми уходят старые без оценки.
pub const MAX_EPISODES: i64 = 1_000;

/// Опыт: один вопрос и как на него ответили.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Episode {
    /// Идентификатор.
    pub id: i64,
    /// Вопрос пользователя.
    pub question: String,
    /// Инструменты, которые вызвал помощник.
    pub tools: Vec<String>,
    /// Ответ помощника.
    pub answer: String,
    /// Как было правильно, словами пользователя.
    pub correction: Option<String>,
    /// Оценка: больше нуля — удачно, меньше — неудачно.
    pub score: i64,
}

/// Записывает разговор и возвращает его идентификатор.
pub async fn record(
    pool: &SqlitePool,
    question: &str,
    tools: &[String],
    answer: &str,
    facts: &[i64],
) -> Result<i64, StoreError> {
    let mut tx = pool.begin().await?;
    let id = sqlx::query(
        "INSERT INTO assistant_episodes (question, tools, answer, facts, created_at) \
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
    )
    .bind(question)
    .bind(serde_json::json!(tools).to_string())
    .bind(answer)
    .bind(serde_json::json!(facts).to_string())
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    sqlx::query(
        "DELETE FROM assistant_episodes WHERE id NOT IN \
         (SELECT id FROM assistant_episodes ORDER BY score <> 0 DESC, id DESC LIMIT ?1)",
    )
    .bind(MAX_EPISODES)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Оценённый опыт, сначала новый.
pub async fn experience(pool: &SqlitePool) -> Result<Vec<Episode>, StoreError> {
    let rows: Vec<(i64, String, String, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT id, question, tools, answer, correction, score \
         FROM assistant_episodes WHERE score <> 0 ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, question, tools, answer, correction, score)| Episode {
            id,
            question,
            tools: serde_json::from_str(&tools).unwrap_or_default(),
            answer,
            correction,
            score,
        })
        .collect())
}

/// Оценка вывода, при которой он забывается.
const FORGET_SCORE: i64 = -2;

/// Учитывает оценку: сам разговор и факты, на которые помощник опирался.
///
/// Свои неудачные выводы забываются, записанное пользователем остаётся.
/// Повторная оценка заменяет прежнюю. `false`, если разговора нет.
pub async fn rate(
    pool: &SqlitePool,
    id: i64,
    good: bool,
    correction: Option<&str>,
) -> Result<bool, StoreError> {
    let mut tx = pool.begin().await?;
    let row: Option<(i64, String)> =
        sqlx::query_as("SELECT score, facts FROM assistant_episodes WHERE id = ?1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((old, facts)) = row else {
        return Ok(false);
    };
    let score = if good { 1 } else { -1 };
    // Второе 👎 без пояснения не стирает уже данное пояснение.
    sqlx::query(
        "UPDATE assistant_episodes SET score = ?2, \
         correction = CASE WHEN ?2 > 0 THEN NULL ELSE COALESCE(?3, correction) END WHERE id = ?1",
    )
    .bind(id)
    .bind(score)
    .bind(correction)
    .execute(&mut *tx)
    .await?;
    let facts: Vec<i64> = serde_json::from_str(&facts).unwrap_or_default();
    for fact in facts {
        sqlx::query("UPDATE assistant_memory SET score = score + ?2 WHERE id = ?1")
            .bind(fact)
            .bind(score - old)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM assistant_memory WHERE learned = 1 AND score <= ?1")
        .bind(FORGET_SCORE)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// Забывает один разговор.
pub async fn forget_episode(pool: &SqlitePool, id: i64) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM assistant_episodes WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}
