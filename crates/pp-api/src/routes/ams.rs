//! Маршруты импорта катушек из AMS в склад.
//!
//! Снимок AMS берётся из живой подписки принтеров: он не хранится в базе,
//! поэтому каждый запрос работает с актуальным состоянием. Принтер без AMS —
//! явная ошибка `ams_unavailable`, интерфейс показывает состояние, а не
//! правдоподобные заглушки.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use pp_domain::printers::AmsState;
use pp_domain::{AmsImportAction, AmsImportDecision};
use pp_service::printers::PrinterError;
use pp_service::{AmsImportResultView, AmsImportView, AmsSlotChange};
use serde::Deserialize;

use crate::error::ApiError;
use crate::state::ApiState;

/// Тело запроса подтверждения импорта.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRequest {
    /// Решения по треям из плана импорта.
    pub decisions: Vec<AmsImportDecision>,
}

/// Актуальный снимок AMS принтера.
fn ams_snapshot(state: &ApiState, printer_id: &str) -> Result<AmsState, ApiError> {
    let printers = state.printers.as_ref().ok_or(ApiError::Internal)?;
    let snapshot = printers.snapshot(printer_id).map_err(|error| match error {
        PrinterError::NotFound => ApiError::NotFoundItem(error.to_string()),
        other => ApiError::internal(&other),
    })?;
    snapshot.telemetry.ams.ok_or(ApiError::Printer {
        code: "ams_unavailable",
        message: "принтер не сообщает состояние AMS".to_owned(),
    })
}

/// Слоты всех принтеров с новой катушкой, ждущие ответа.
pub(crate) async fn changes(
    State(state): State<ApiState>,
) -> Result<Json<Vec<AmsSlotChange>>, ApiError> {
    Ok(Json(state.ams_sync.changes().await?))
}

/// План импорта: предложения по треям с дедупликацией по складу.
pub(crate) async fn import_plan(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<AmsImportView>, ApiError> {
    let ams = ams_snapshot(&state, &id)?;
    Ok(Json(state.ams_sync.plan(&id, &ams).await?))
}

/// Подтверждение импорта: применение решений пользователя.
pub(crate) async fn import_confirm(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    payload: Result<Json<ImportRequest>, JsonRejection>,
) -> Result<Json<AmsImportResultView>, ApiError> {
    let Json(request) = payload.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    let ams = match ams_snapshot(&state, &id) {
        // Чтобы отказаться от предложения, живой принтер не нужен.
        Err(ApiError::Printer { .. })
            if request
                .decisions
                .iter()
                .all(|decision| decision.action == AmsImportAction::Skip) =>
        {
            AmsState::default()
        }
        snapshot => snapshot?,
    };
    Ok(Json(
        state.ams_sync.confirm(&id, &ams, request.decisions).await?,
    ))
}

/// Снятие привязки слота AMS к катушке; сама катушка остаётся на складе.
pub(crate) async fn unlink(
    State(state): State<ApiState>,
    Path((id, unit, slot)): Path<(String, u8, u8)>,
) -> Result<StatusCode, ApiError> {
    if state.ams_sync.unlink(&id, unit, slot).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFoundItem(format!(
            "slot {slot} of AMS unit {unit} is not linked"
        )))
    }
}
