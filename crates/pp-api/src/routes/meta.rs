//! Диагностические маршруты: здоровье ядра, конфигурация, журнал событий.

use axum::Json;
use axum::extract::{Query, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use pp_service::{AppEvent, HealthReport, LoadReport, SpoolUsage, SystemReport};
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

/// Нагрузка программы на компьютер.
pub async fn load(State(state): State<ApiState>) -> Result<Json<LoadReport>, ApiError> {
    let meter = state.load;
    let report = tokio::task::spawn_blocking(move || meter.measure()).await;
    Ok(Json(report.map_err(|error| ApiError::internal(&error))?))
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

/// Параметры расхода филамента.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct UsageQuery {
    /// Период в днях (1..=365), по умолчанию 30.
    pub days: Option<i64>,
}

/// Расход филамента по AMS за период.
#[derive(Debug, Clone, Serialize)]
pub struct UsageResponse {
    /// Период, по которому посчитано, дни.
    pub days: i64,
    /// Списано по катушкам, сначала самые большие.
    pub items: Vec<SpoolUsage>,
}

/// Сколько филамента списано по AMS за последние дни.
pub async fn ams_usage(
    State(state): State<ApiState>,
    Query(query): Query<UsageQuery>,
) -> Result<Json<UsageResponse>, ApiError> {
    let days = query.days.unwrap_or(30).clamp(1, 365);
    let items = state.system.ams_usage(days).await?;
    Ok(Json(UsageResponse { days, items }))
}

/// Номера версий разделов: первое событие — текущее состояние, дальше — после
/// каждой записи в базу.
pub async fn changes(
    State(state): State<ApiState>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    let stream = futures_util::stream::unfold(
        (state.changes.subscribe(), state.shutdown, true),
        |(mut changes, stop, first)| async move {
            if !first {
                tokio::select! {
                    () = stop.cancelled() => return None,
                    changed = changes.changed() => changed.ok()?,
                }
                // Запись отмечается до фиксации транзакции: пауза даёт ей
                // завершиться и склеивает пачку изменений в одно событие.
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            }
            let revisions = changes.borrow_and_update().clone();
            let event = Event::default().json_data(revisions).ok()?;
            Some((Ok(event), (changes, stop, false)))
        },
    );
    Sse::new(stream).keep_alive(KeepAlive::default())
}
