//! HTTP API PrintPilot Studio.
//!
//! Крейт отвечает только за транспорт: маршруты, аутентификацию локальной
//! сессии, DTO и преобразование ошибок в стабильные коды. Бизнес-логика живёт
//! в `pp-service`, доступ к данным — в `pp-store`.

pub mod auth;
pub mod error;
pub mod lan;
pub mod router;
pub mod routes;
pub mod state;

pub use error::ApiError;
pub use router::{API_PREFIX, phone_router, router};
pub use state::ApiState;
