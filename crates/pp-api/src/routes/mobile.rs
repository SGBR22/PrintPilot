//! Вкладка «Телефон»: сервер, приглашение, подключённые устройства.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use pp_service::MobileService;
use pp_service::mobile::{InviteView, MobileView};
use serde::{Deserialize, Serialize};

use crate::error::ApiError;
use crate::state::ApiState;

fn service(state: &ApiState) -> Result<&MobileService, ApiError> {
    state.mobile.as_ref().ok_or(ApiError::Internal)
}

fn body<T>(input: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    input
        .map(|Json(value)| value)
        .map_err(|rejection| ApiError::validation(rejection.body_text()))
}

/// Настройка сервера.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigInput {
    enabled: bool,
    port: u16,
}

/// Ответ на запрос телефона.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerInput {
    accept: bool,
}

/// Приглашение вместе с готовым рисунком QR-кода.
#[derive(Debug, Serialize)]
pub struct InviteResponse {
    #[serde(flatten)]
    invite: InviteView,
    /// Сторона кода в модулях, без полей.
    qr_size: usize,
    /// Контур тёмных модулей для `<path d>`.
    qr_path: String,
}

/// Состояние.
pub async fn read(State(state): State<ApiState>) -> Result<Json<MobileView>, ApiError> {
    Ok(Json(service(&state)?.view().await?))
}

/// Включает или выключает доступ.
pub async fn configure(
    State(state): State<ApiState>,
    input: Result<Json<ConfigInput>, JsonRejection>,
) -> Result<Json<MobileView>, ApiError> {
    let input = body(input)?;
    let service = service(&state)?;
    service.configure(input.enabled, input.port).await?;
    Ok(Json(service.view().await?))
}

/// Новый код подключения.
pub async fn invite(State(state): State<ApiState>) -> Result<Json<InviteResponse>, ApiError> {
    let invite = service(&state)?.invite()?;
    let code = qrcode::QrCode::new(&invite.link).map_err(|error| ApiError::internal(&error))?;
    let size = code.width();
    let qr_path = code
        .to_colors()
        .iter()
        .enumerate()
        .filter(|(_, color)| **color == qrcode::Color::Dark)
        .map(|(index, _)| format!("M{} {}h1v1h-1z", index % size, index / size))
        .collect();
    Ok(Json(InviteResponse {
        invite,
        qr_size: size,
        qr_path,
    }))
}

/// Подтверждает или отклоняет телефон.
pub async fn answer(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    input: Result<Json<AnswerInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.answer(&id, body(input)?.accept)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Отключает телефон.
pub async fn revoke(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.revoke(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}
