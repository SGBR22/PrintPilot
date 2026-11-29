//! Доменный слой PrintPilot Studio.
//!
//! Здесь живут только типы предметной области, их валидация и доменные ошибки.
//! Слой не знает про HTTP, файловую систему и SQLite: его можно использовать
//! из десктопной оболочки, headless-сервера и будущего мобильного клиента.

pub mod dashboard;
pub mod error;
pub mod events;
pub mod settings;
pub mod spool;
pub mod version;

pub use dashboard::{
    DashboardLayout, DashboardProfile, GRID_COLUMNS, GRID_MAX_ROWS, LowStockThreshold,
    ThresholdUnit, WidgetInstance, WidgetKind, WidgetLimits, WidgetSettings, default_widgets,
};
pub use error::DomainError;
pub use events::EventLevel;
pub use settings::{ALL_KEYS, Locale, Settings, SettingsPatch, Theme};
pub use spool::{
    COST_MAX_MINOR, Currency, MaterialType, Money, NOMINAL_MAX_G, NOMINAL_MIN_G, Spool, SpoolInput,
    percent_of,
};
pub use version::{API_VERSION, APP_NAME, APP_VERSION, SETTINGS_SCHEMA_VERSION, build_target};

/// Модульная компоновка рабочего места принтера.
pub mod printer_workspace;
/// Регистрации и телеметрия оборудования.
pub mod printers;
