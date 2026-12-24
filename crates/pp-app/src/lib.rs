//! Композиционный корень PrintPilot Studio.
//!
//! Крейт собирает ядро из слоёв (`pp-store` → `pp-service` → `pp-api`),
//! определяет пути, конфигурацию, логирование и владеет жизненным циклом:
//! `bootstrap()` поднимает ядро, `Core::shutdown()` корректно его останавливает.
//! Один и тот же код используют десктопная оболочка Tauri и headless-бинарь
//! `pp-serve`.

pub mod bootstrap;
pub mod config;
pub mod error;
pub mod logging;
mod mobile_server;
pub mod paths;

pub use bootstrap::{Core, CoreInfo, bootstrap};
pub use config::CoreConfig;
pub use error::InitError;
pub use paths::{AppPaths, PathSource};
