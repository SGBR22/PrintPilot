//! Репозиторий связей печатей с проектами лаборатории.

use pp_domain::lab_plan::{LinkState, PrintLink};
use sqlx::{Row, SqlitePool, sqlite::SqliteRow};

use crate::error::StoreError;
use crate::lab::{column, encode, missing_reference};

const COLUMNS: &str = "job_id, project_id, plate_id, state, auto, contents, good, updated_at";

fn to_link(row: &SqliteRow) -> Result<PrintLink, StoreError> {
    let state: String = row.try_get("state")?;
    let contents: String = row.try_get("contents")?;
    let good: Option<String> = row.try_get("good")?;
    Ok(PrintLink {
        job_id: row.try_get("job_id")?,
        project_id: row.try_get("project_id")?,
        plate_id: row.try_get("plate_id")?,
        state: LinkState::parse(&state).ok_or(StoreError::InvalidColumn {
            column: "lab_project_jobs.state",
            value: state,
        })?,
        auto: row.try_get("auto")?,
        contents: serde_json::from_str(&contents).map_err(column("lab_project_jobs.contents"))?,
        good: good
            .map(|good| serde_json::from_str(&good))
            .transpose()
            .map_err(column("lab_project_jobs.good"))?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// Все связи, включая «ничьи» и спорные.
pub async fn all(pool: &SqlitePool) -> Result<Vec<PrintLink>, StoreError> {
    sqlx::query(&format!("SELECT {COLUMNS} FROM lab_project_jobs"))
        .fetch_all(pool)
        .await?
        .iter()
        .map(to_link)
        .collect()
}

/// Записывает решение программы; прежнее решение не трогает.
pub async fn suggest(pool: &SqlitePool, link: &PrintLink) -> Result<bool, StoreError> {
    write(pool, link, "DO NOTHING").await
}

/// Записывает решение пользователя.
pub async fn save(pool: &SqlitePool, link: &PrintLink) -> Result<(), StoreError> {
    write(
        pool,
        link,
        "DO UPDATE SET project_id = ?2, plate_id = ?3, state = ?4, auto = ?5, contents = ?6, \
         good = ?7, updated_at = ?8",
    )
    .await
    .map(|_| ())
}

async fn write(pool: &SqlitePool, link: &PrintLink, on_conflict: &str) -> Result<bool, StoreError> {
    let good = link
        .good
        .as_ref()
        .map(|good| encode("good", good))
        .transpose()?;
    let done = sqlx::query(&format!(
        "INSERT INTO lab_project_jobs ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT (job_id) {on_conflict}"
    ))
    .bind(&link.job_id)
    .bind(&link.project_id)
    .bind(&link.plate_id)
    .bind(link.state.as_str())
    .bind(link.auto)
    .bind(encode("contents", &link.contents)?)
    .bind(good)
    .bind(&link.updated_at)
    .execute(pool)
    .await
    .map_err(|error| missing_reference(error, "print"))?;
    Ok(done.rows_affected() > 0)
}
