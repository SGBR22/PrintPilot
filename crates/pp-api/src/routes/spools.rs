//! Маршруты склада физических катушек.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use pp_domain::SpoolInput;
use pp_service::{SpoolListView, SpoolView};

use crate::error::ApiError;
use crate::state::ApiState;

/// Все катушки и сводка по складу.
pub async fn list(State(state): State<ApiState>) -> Result<Json<SpoolListView>, ApiError> {
    Ok(Json(state.spools.list().await?))
}

/// Одна катушка по идентификатору.
pub async fn read(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<SpoolView>, ApiError> {
    Ok(Json(state.spools.get(&id).await?))
}

/// Добавление катушки.
pub async fn create(
    State(state): State<ApiState>,
    headers: HeaderMap,
    payload: Result<Json<SpoolInput>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(input) = payload.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    let view = state
        .spools
        .create_as(super::new_id(&headers)?, input)
        .await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Полная замена содержимого катушки (id и дата добавления сохраняются).
pub async fn update(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<SpoolInput>, JsonRejection>,
) -> Result<Json<SpoolView>, ApiError> {
    let Json(input) = payload.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    Ok(Json(
        state
            .spools
            .replace(&id, input, super::base(&headers))
            .await?,
    ))
}

/// Удаление катушки.
pub async fn delete(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.spools.delete(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}
