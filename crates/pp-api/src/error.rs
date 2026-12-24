//! Ошибки HTTP-слоя и их стабильное JSON-представление.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use pp_service::{MobileError, ServiceError};
use serde::Serialize;
use thiserror::Error;

/// Ошибка обработки запроса.
#[derive(Debug, Error)]
pub enum ApiError {
    /// Запись изменили на другом устройстве.
    #[error("{0}")]
    Conflict(String),

    /// Запрос не содержит валидного токена сессии.
    #[error("missing or invalid session token")]
    Unauthorized,

    /// Маршрут не найден.
    #[error("route not found")]
    NotFound,

    /// Запрошенный объект не найден.
    #[error("{0}")]
    NotFoundItem(String),

    /// Входные данные не прошли валидацию.
    #[error("{0}")]
    Validation(String),
    /// Диагностика принтера с кодом для локализации.
    #[error("{message}")]
    Printer { code: &'static str, message: String },

    /// Внутренний сбой; детали пишутся в журнал, но не возвращаются клиенту.
    #[error("internal server error")]
    Internal,
}

/// Тело ошибки в ответе.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    /// Полезная нагрузка ошибки.
    pub error: ErrorPayload,
}

/// Стабильный машинный код и сообщение для пользователя.
#[derive(Debug, Serialize)]
pub struct ErrorPayload {
    /// Машинный код: `unauthorized`, `validation_error`, `not_found`, `internal`.
    pub code: &'static str,
    /// Человекочитаемое описание.
    pub message: String,
}

impl ApiError {
    /// Ошибка валидации с произвольным сообщением.
    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation(message.into())
    }

    /// Внутренняя ошибка: причина логируется, наружу уходит обезличенное сообщение.
    pub fn internal(cause: &(dyn std::error::Error + 'static)) -> Self {
        tracing::error!(error = %cause, "request failed");
        Self::Internal
    }

    fn status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            Self::NotFound | Self::NotFoundItem(_) => (StatusCode::NOT_FOUND, "not_found"),
            Self::Printer { code, .. } => (StatusCode::UNPROCESSABLE_ENTITY, code),
            Self::Validation(_) => (StatusCode::UNPROCESSABLE_ENTITY, "validation_error"),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
}

impl From<ServiceError> for ApiError {
    fn from(error: ServiceError) -> Self {
        match error.code() {
            "validation_error" => Self::Validation(error.to_string()),
            "not_found" => Self::NotFoundItem(error.to_string()),
            "conflict" => Self::Conflict(error.to_string()),
            _ => Self::internal(&error),
        }
    }
}

impl From<MobileError> for ApiError {
    fn from(error: MobileError) -> Self {
        let code = match &error {
            MobileError::Disabled => "mobile_disabled",
            MobileError::Code => "mobile_code",
            MobileError::Declined => "mobile_declined",
            MobileError::Name | MobileError::Port => "validation_error",
            MobileError::NotFound => return Self::NotFoundItem(error.to_string()),
            MobileError::Vault(_) | MobileError::Store(_) | MobileError::Certificate => {
                return Self::internal(&error);
            }
        };
        Self::Printer {
            code,
            message: error.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = self.status_and_code();
        let message = self.to_string();
        let body = ErrorBody {
            error: ErrorPayload { code, message },
        };
        (status, Json(body)).into_response()
    }
}
