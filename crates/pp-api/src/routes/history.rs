//! Маршрут истории печати.

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use pp_service::{HistoryFilter, HistoryView};

use crate::error::ApiError;
use crate::state::ApiState;

/// Задания и итоги по отбору.
pub async fn list(
    State(state): State<ApiState>,
    filter: Result<Query<HistoryFilter>, QueryRejection>,
) -> Result<Json<HistoryView>, ApiError> {
    let Query(filter) = filter.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    Ok(Json(state.history.list(&filter).await?))
}

/// Картинка модели.
pub async fn preview(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let image = state.history.preview(&id, state.printers.as_ref()).await?;
    let image = image.ok_or_else(|| ApiError::NotFoundItem("Картинки нет".to_owned()))?;
    let headers = [
        (header::CONTENT_TYPE, "image/png"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((headers, image).into_response())
}

/// Файл задания, который прислала Bambu Studio.
pub async fn file(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let bytes = state
        .history
        .archive(&id)
        .await
        .ok_or_else(|| ApiError::NotFoundItem("Файл задания не сохранён".to_owned()))?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
}
