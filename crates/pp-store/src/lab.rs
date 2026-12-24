//! Репозиторий лаборатории: проекты, заметки и эксперименты.
//!
//! Списки (теги, файлы, параметры) хранятся JSON-текстом. Ссылка на
//! несуществующую катушку, принтер или проект отклоняется внешним ключом
//! и превращается в ошибку проверки, а не во внутренний сбой.

use std::collections::BTreeMap;

use pp_domain::DomainError;
use pp_domain::lab::{Note, NoteKind, Project, ProjectDetails, ProjectStatus};
use pp_domain::lab_plan::PrintPlan;
use sqlx::SqlitePool;

use crate::error::StoreError;

type ProjectRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    String,
);

type NoteRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<i64>,
    String,
    String,
);

const PROJECT_COLUMNS: &str = "id, name, status, description, due_date, tags, files, created_at, \
     updated_at, details, plan";
const NOTE_COLUMNS: &str = "id, kind, title, body, tags, project_id, printer_id, spool_id, \
     params, result, rating, created_at, updated_at";

pub(crate) fn column(name: &'static str) -> impl Fn(serde_json::Error) -> StoreError {
    move |source| StoreError::InvalidJson {
        key: name.to_owned(),
        source,
    }
}

pub(crate) fn encode<T: serde::Serialize>(
    name: &'static str,
    value: &T,
) -> Result<String, StoreError> {
    serde_json::to_string(value).map_err(column(name))
}

/// Ошибка внешнего ключа — ссылка на запись, которой нет.
pub(crate) fn missing_reference(error: sqlx::Error, field: &'static str) -> StoreError {
    match &error {
        sqlx::Error::Database(db) if db.kind() == sqlx::error::ErrorKind::ForeignKeyViolation => {
            StoreError::Domain(DomainError::InvalidLab {
                field,
                reason: "ссылка на несуществующую запись".into(),
            })
        }
        _ => error.into(),
    }
}

fn to_project(row: ProjectRow, spool_ids: Vec<String>) -> Result<Project, StoreError> {
    let (
        id,
        name,
        status,
        description,
        due_date,
        tags,
        files,
        created_at,
        updated_at,
        details,
        plan,
    ) = row;
    let plan: PrintPlan = serde_json::from_str(&plan).map_err(column("lab_projects.plan"))?;
    let mut details: ProjectDetails =
        serde_json::from_str(&details).map_err(column("lab_projects.details"))?;
    details.count_owned(plan.sets);
    Ok(Project {
        details,
        plan,
        status: ProjectStatus::parse(&status).ok_or_else(|| StoreError::InvalidColumn {
            column: "lab_projects.status",
            value: status.clone(),
        })?,
        tags: serde_json::from_str(&tags).map_err(column("lab_projects.tags"))?,
        files: serde_json::from_str(&files).map_err(column("lab_projects.files"))?,
        id,
        name,
        description,
        due_date,
        spool_ids,
        created_at,
        updated_at,
    })
}

/// Все проекты, сначала недавно изменённые.
pub async fn projects(pool: &SqlitePool) -> Result<Vec<Project>, StoreError> {
    let rows: Vec<ProjectRow> = sqlx::query_as(&format!(
        "SELECT {PROJECT_COLUMNS} FROM lab_projects ORDER BY updated_at DESC, id"
    ))
    .fetch_all(pool)
    .await?;
    let links: Vec<(String, String)> =
        sqlx::query_as("SELECT project_id, spool_id FROM lab_project_spools ORDER BY spool_id")
            .fetch_all(pool)
            .await?;
    let mut by_project: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (project, spool) in links {
        by_project.entry(project).or_default().push(spool);
    }
    rows.into_iter()
        .map(|row| {
            let spools = by_project.remove(&row.0).unwrap_or_default();
            to_project(row, spools)
        })
        .collect()
}

/// Один проект.
pub async fn project(pool: &SqlitePool, id: &str) -> Result<Option<Project>, StoreError> {
    Ok(projects(pool)
        .await?
        .into_iter()
        .find(|project| project.id == id))
}

/// Сохраняет проект целиком вместе со списком катушек.
pub async fn save_project(pool: &SqlitePool, project: &Project) -> Result<(), StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query(&format!(
        "INSERT INTO lab_projects ({PROJECT_COLUMNS}) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
         ON CONFLICT (id) DO UPDATE SET name = ?2, status = ?3, description = ?4, \
         due_date = ?5, tags = ?6, files = ?7, updated_at = ?9, details = ?10, plan = ?11"
    ))
    .bind(&project.id)
    .bind(&project.name)
    .bind(project.status.as_str())
    .bind(&project.description)
    .bind(&project.due_date)
    .bind(encode("tags", &project.tags)?)
    .bind(encode("files", &project.files)?)
    .bind(&project.created_at)
    .bind(&project.updated_at)
    .bind(encode("details", &project.details)?)
    .bind(encode("plan", &project.plan)?)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM lab_project_spools WHERE project_id = ?1")
        .bind(&project.id)
        .execute(&mut *tx)
        .await?;
    for spool in &project.spool_ids {
        sqlx::query("INSERT INTO lab_project_spools (project_id, spool_id) VALUES (?1, ?2)")
            .bind(&project.id)
            .bind(spool)
            .execute(&mut *tx)
            .await
            .map_err(|error| missing_reference(error, "spool_ids"))?;
    }
    tx.commit().await?;
    Ok(())
}

/// Удаляет проект; заметки остаются без проекта. `false`, если его не было.
pub async fn remove_project(pool: &SqlitePool, id: &str) -> Result<bool, StoreError> {
    let done = sqlx::query("DELETE FROM lab_projects WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

fn to_note(row: NoteRow) -> Result<Note, StoreError> {
    let (
        id,
        kind,
        title,
        body,
        tags,
        project_id,
        printer_id,
        spool_id,
        params,
        result,
        rating,
        created_at,
        updated_at,
    ) = row;
    Ok(Note {
        kind: NoteKind::parse(&kind).ok_or_else(|| StoreError::InvalidColumn {
            column: "lab_notes.kind",
            value: kind.clone(),
        })?,
        tags: serde_json::from_str(&tags).map_err(column("lab_notes.tags"))?,
        params: serde_json::from_str(&params).map_err(column("lab_notes.params"))?,
        rating: rating.and_then(|value| u8::try_from(value).ok()),
        id,
        title,
        body,
        project_id,
        printer_id,
        spool_id,
        result,
        created_at,
        updated_at,
    })
}

/// Все заметки и эксперименты, сначала недавно изменённые.
pub async fn notes(pool: &SqlitePool) -> Result<Vec<Note>, StoreError> {
    let rows: Vec<NoteRow> = sqlx::query_as(&format!(
        "SELECT {NOTE_COLUMNS} FROM lab_notes ORDER BY updated_at DESC, id"
    ))
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(to_note).collect()
}

/// Одна заметка.
pub async fn note(pool: &SqlitePool, id: &str) -> Result<Option<Note>, StoreError> {
    let row: Option<NoteRow> = sqlx::query_as(&format!(
        "SELECT {NOTE_COLUMNS} FROM lab_notes WHERE id = ?1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    row.map(to_note).transpose()
}

/// Сохраняет заметку целиком.
pub async fn save_note(pool: &SqlitePool, note: &Note) -> Result<(), StoreError> {
    sqlx::query(&format!(
        "INSERT INTO lab_notes ({NOTE_COLUMNS}) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) \
         ON CONFLICT (id) DO UPDATE SET kind = ?2, title = ?3, body = ?4, tags = ?5, \
         project_id = ?6, printer_id = ?7, spool_id = ?8, params = ?9, result = ?10, \
         rating = ?11, updated_at = ?13"
    ))
    .bind(&note.id)
    .bind(note.kind.as_str())
    .bind(&note.title)
    .bind(&note.body)
    .bind(encode("tags", &note.tags)?)
    .bind(&note.project_id)
    .bind(&note.printer_id)
    .bind(&note.spool_id)
    .bind(encode("params", &note.params)?)
    .bind(&note.result)
    .bind(note.rating.map(i64::from))
    .bind(&note.created_at)
    .bind(&note.updated_at)
    .execute(pool)
    .await
    .map_err(|error| missing_reference(error, "project_id/printer_id/spool_id"))?;
    Ok(())
}

/// Удаляет заметку; `false`, если её не было.
pub async fn remove_note(pool: &SqlitePool, id: &str) -> Result<bool, StoreError> {
    let done = sqlx::query("DELETE FROM lab_notes WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}
