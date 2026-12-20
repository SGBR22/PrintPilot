//! Маршруты лаборатории: проекты, заметки и эксперименты.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use pp_domain::lab::{Note, NoteInput, ProjectInput};
use pp_service::{NoteFilter, ProjectView};

use crate::error::ApiError;
use crate::state::ApiState;

fn body<T>(input: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    input
        .map(|Json(value)| value)
        .map_err(|rejection| ApiError::validation(rejection.body_text()))
}

/// Все проекты с итогами.
pub async fn projects(State(state): State<ApiState>) -> Result<Json<Vec<ProjectView>>, ApiError> {
    Ok(Json(state.lab.projects().await?))
}

/// Новый проект.
pub async fn create_project(
    State(state): State<ApiState>,
    input: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let view = state.lab.create_project(body(input)?).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Изменение проекта.
pub async fn update_project(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    input: Result<Json<ProjectInput>, JsonRejection>,
) -> Result<Json<ProjectView>, ApiError> {
    Ok(Json(state.lab.update_project(&id, body(input)?).await?))
}

/// Удаление проекта (заметки остаются).
pub async fn remove_project(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.lab.remove_project(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Заметки и эксперименты по отбору.
pub async fn notes(
    State(state): State<ApiState>,
    Query(filter): Query<NoteFilter>,
) -> Result<Json<Vec<Note>>, ApiError> {
    Ok(Json(state.lab.notes(&filter).await?))
}

/// Новая заметка или эксперимент.
pub async fn create_note(
    State(state): State<ApiState>,
    input: Result<Json<NoteInput>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let note = state.lab.create_note(body(input)?).await?;
    Ok((StatusCode::CREATED, Json(note)))
}

/// Изменение заметки.
pub async fn update_note(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    input: Result<Json<NoteInput>, JsonRejection>,
) -> Result<Json<Note>, ApiError> {
    Ok(Json(state.lab.update_note(&id, body(input)?).await?))
}

/// Удаление заметки.
pub async fn remove_note(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.lab.remove_note(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}
