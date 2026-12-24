//! HTTP-обработчики, сгруппированные по назначению.

pub(crate) mod ams;
pub mod app;
pub(crate) mod assistant;
pub mod bridge;
pub mod dashboard;
pub mod history;
pub mod lab;
pub mod meta;
pub mod mobile;
pub(crate) mod printers;
pub mod settings;
pub mod spools;

use axum::http::{HeaderMap, Uri};
use axum::response::IntoResponse;

use crate::error::ApiError;

/// Ответ на неизвестный маршрут в едином формате ошибок.
pub async fn not_found(uri: Uri) -> impl IntoResponse {
    tracing::debug!(path = %uri.path(), "unknown route requested");
    ApiError::NotFound
}

/// Версия записи (`updated_at`), которую открыл клиент перед правкой.
pub(crate) const BASE_HEADER: &str = "x-pp-base";
/// Идентификатор новой записи: повтор после обрыва не создаёт вторую.
pub(crate) const ID_HEADER: &str = "x-pp-id";

pub(crate) fn base(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(BASE_HEADER)
        .and_then(|value| value.to_str().ok())
}

pub(crate) fn new_id(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(value) = headers.get(ID_HEADER) else {
        return Ok(None);
    };
    value
        .to_str()
        .ok()
        .and_then(|text| uuid::Uuid::parse_str(text).ok())
        .map(|id| Some(id.to_string()))
        .ok_or_else(|| ApiError::validation("x-pp-id must be a UUID"))
}
