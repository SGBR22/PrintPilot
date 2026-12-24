//! Приём печати из Bambu Studio.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use pp_service::{BridgeService, BridgeView};
use serde::Deserialize;

use crate::error::ApiError;
use crate::state::ApiState;

fn service(state: &ApiState) -> Result<&BridgeService, ApiError> {
    state.bridge.as_ref().ok_or(ApiError::Internal)
}

/// Принтер, для которого принимать печать; `null` — выключить.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectInput {
    printer_id: Option<String>,
}

/// Состояние приёма.
pub async fn read(State(state): State<ApiState>) -> Result<Json<BridgeView>, ApiError> {
    Ok(Json(service(&state)?.view().await))
}

/// Включает или выключает приём.
pub async fn select(
    State(state): State<ApiState>,
    input: Result<Json<SelectInput>, JsonRejection>,
) -> Result<Json<BridgeView>, ApiError> {
    let Json(input) = input.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    service(&state)?
        .select(input.printer_id)
        .await
        .map(Json)
        .map_err(super::printers::error)
}
