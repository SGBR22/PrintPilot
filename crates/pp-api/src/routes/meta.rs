//! Диагностические маршруты: здоровье ядра, конфигурация, журнал событий.

use axum::Json;
use axum::extract::{Query, State};
use pp_service::{AppEvent, HealthReport, SystemReport};
use serde::{Deserialize, Serialize};

use crate::error::ApiError;
use crate::state::ApiState;

/// Состояние ядра.
pub async fn health(State(state): State<ApiState>) -> Result<Json<HealthReport>, ApiError> {
    Ok(Json(state.system.health().await?))
}

/// Статическое описание запущенного ядра.
pub async fn system(State(state): State<ApiState>) -> Json<SystemReport> {
    Json(state.system.report())
}

/// Параметры выборки журнала событий.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct EventsQuery {
    /// Сколько последних событий вернуть (1..=200).
    pub limit: Option<i64>,
}

/// Журнал событий ядра.
#[derive(Debug, Clone, Serialize)]
pub struct EventsResponse {
    /// Всего событий в базе.
    pub total: i64,
    /// Последние события, сначала новые.
    pub items: Vec<AppEvent>,
}

/// Последние события ядра.
pub async fn events(
    State(state): State<ApiState>,
    Query(query): Query<EventsQuery>,
) -> Result<Json<EventsResponse>, ApiError> {
    let limit = query.limit.unwrap_or(20);
    let items = state.system.recent_events(limit).await?;
    let total = state.system.event_count().await?;
    Ok(Json(EventsResponse { total, items }))
}
