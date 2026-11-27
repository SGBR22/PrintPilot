//! Управление жизненным циклом ядра по HTTP.

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use crate::state::ApiState;

/// Подтверждение запроса на завершение.
#[derive(Debug, Clone, Serialize)]
pub struct ShutdownResponse {
    /// Текущее состояние: ядро начинает корректное завершение.
    pub status: &'static str,
}

/// Инициирует корректное завершение ядра.
///
/// Обработчик только поднимает сигнал: остановкой сервера, закрытием пула и
/// записью финального события занимается владелец ядра (`pp-app`).
pub async fn shutdown(State(state): State<ApiState>) -> Json<ShutdownResponse> {
    tracing::info!("shutdown requested via api");
    state.shutdown.cancel();
    Json(ShutdownResponse {
        status: "shutting_down",
    })
}
