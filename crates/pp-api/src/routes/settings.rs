//! Маршруты пользовательских настроек.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, JsonRejection};
use axum::extract::{Extension, State};
use pp_domain::SettingsPatch;
use pp_service::SettingsView;

use crate::error::ApiError;
use crate::lan::{FromPhone, SHARED_SETTINGS};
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
    phone: Option<Extension<FromPhone>>,
    payload: Result<Bytes, BytesRejection>,
) -> Result<Json<SettingsView>, ApiError> {
    let bytes = payload.map_err(|rejection| ApiError::validation(rejection.body_text()))?;
    let invalid = |rejection: JsonRejection| ApiError::validation(rejection.body_text());
    let Json(patch) = Json::<SettingsPatch>::from_bytes(&bytes).map_err(invalid)?;
    // Тема, язык и прочий вид у телефона свои: он не меняет их на компьютере.
    if phone.is_some() {
        let Json(fields) = Json::<serde_json::Map<String, serde_json::Value>>::from_bytes(&bytes)
            .map_err(invalid)?;
        if let Some(own) = fields
            .keys()
            .find(|key| !SHARED_SETTINGS.contains(&key.as_str()))
        {
            return Err(ApiError::validation(format!(
                "настройка `{own}` меняется только на компьютере"
            )));
        }
    }
    Ok(Json(state.settings.update(patch).await?))
}
