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

/// Кладёт файл задания, который прислала Bambu Studio, в «Загрузки».
pub async fn export(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let path = state.history.export(&id).await?;
    let path = path.ok_or_else(|| ApiError::NotFoundItem("Файл задания не сохранён".to_owned()))?;
    Ok(Json(serde_json::json!({ "path": path })))
}

/// Файл задания для телефона.
pub async fn file(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let (name, file) = state
        .history
        .job_file(&id)
        .await?
        .ok_or_else(|| ApiError::NotFoundItem("Файл задания не сохранён".to_owned()))?;
    let encoded: String = name.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let headers = [
        (header::CONTENT_TYPE, "model/3mf".to_owned()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename*=UTF-8''{encoded}"),
        ),
    ];
    let body = axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(file));
    Ok((headers, body).into_response())
}
