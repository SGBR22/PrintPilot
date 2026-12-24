//! HTTP-обработчики, сгруппированные по назначению.

pub(crate) mod ams;
pub mod app;
pub(crate) mod assistant;
pub mod bridge;
pub mod dashboard;
pub mod history;
pub mod lab;
pub mod meta;
pub(crate) mod printers;
pub mod settings;
pub mod spools;

use axum::http::Uri;
use axum::response::IntoResponse;

use crate::error::ApiError;

/// Ответ на неизвестный маршрут в едином формате ошибок.
pub async fn not_found(uri: Uri) -> impl IntoResponse {
    tracing::debug!(path = %uri.path(), "unknown route requested");
    ApiError::NotFound
}
