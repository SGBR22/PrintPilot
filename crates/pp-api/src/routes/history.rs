//! Маршрут истории печати.

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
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
