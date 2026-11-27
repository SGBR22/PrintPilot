//! Доменный слой PrintPilot Studio.
//!
//! Здесь живут только типы предметной области, их валидация и доменные ошибки.
//! Слой не знает про HTTP, файловую систему и SQLite: его можно использовать
//! из десктопной оболочки, headless-сервера и будущего мобильного клиента.

pub mod error;
pub mod events;
pub mod settings;
pub mod version;

pub use error::DomainError;
pub use events::EventLevel;
pub use settings::{ALL_KEYS, Locale, Settings, SettingsPatch, Theme};
pub use version::{API_VERSION, APP_NAME, APP_VERSION, SETTINGS_SCHEMA_VERSION, build_target};
