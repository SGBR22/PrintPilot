//! Маршруты персонализируемого рабочего пространства.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use pp_domain::DashboardLayout;
use pp_service::DashboardView;

use crate::error::ApiError;
use crate::state::ApiState;

/// Текущая раскладка и метаданные виджетов.
pub async fn read(State(state): State<ApiState>) -> Result<Json<DashboardView>, ApiError> {
    Ok(Json(state.dashboard.read().await?))
}

/// Полное сохранение раскладки.
///
/// Тело разбирается вручную, чтобы ошибки формата возвращались в едином
/// формате `{"error":{"code":"validation_error",...}}`.
pub async fn save(
    State(state): State<ApiState>,
    payload: Result<Json<DashboardLayout>, JsonRejection>,
) -> Result<Json<DashboardView>, ApiError> {
    let Json(layout) = payload.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    Ok(Json(state.dashboard.save(layout).await?))
}

/// Возврат активного профиля к стандартной компоновке.
pub async fn reset(State(state): State<ApiState>) -> Result<Json<DashboardView>, ApiError> {
    Ok(Json(state.dashboard.reset_active().await?))
}
