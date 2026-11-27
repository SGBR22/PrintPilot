//! Маршруты пользовательских настроек.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use pp_domain::SettingsPatch;
use pp_service::SettingsView;

use crate::error::ApiError;
use crate::state::ApiState;

/// Полный набор настроек.
pub async fn read(State(state): State<ApiState>) -> Result<Json<SettingsView>, ApiError> {
    Ok(Json(state.settings.read().await?))
}

/// Частичное обновление настроек.
///
/// Тело разбирается вручную, чтобы ошибки формата возвращались в едином
/// формате `{"error":{"code":"validation_error",...}}`, а не текстом Axum.
pub async fn update(
    State(state): State<ApiState>,
    payload: Result<Json<SettingsPatch>, JsonRejection>,
) -> Result<Json<SettingsView>, ApiError> {
    let Json(patch) = payload.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    Ok(Json(state.settings.update(patch).await?))
}
