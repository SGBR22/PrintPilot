//! Доменный слой PrintPilot Studio.
//!
//! Здесь живут только типы предметной области, их валидация и доменные ошибки.
//! Слой не знает про HTTP, файловую систему и SQLite: его можно использовать
//! из десктопной оболочки, headless-сервера и будущего мобильного клиента.

pub mod dashboard;
pub mod error;
pub mod events;
pub mod history;
pub mod lab;
pub mod lab_plan;
pub mod settings;
pub mod spool;
pub mod version;

pub use ams_spool::{
    AMS_DEFAULT_MANUFACTURER, AMS_DEFAULT_NOMINAL_G, AmsImportAction, AmsImportDecision,
    AmsLinkCandidate, AmsSlotState, AmsSpoolLink, AmsTrayImport, AmsTrayImportStatus,
    check_decision, grams_from_percent, linked_weight_updates, normalize_ams_color,
    plan_ams_import, recognize_material, replaced_links,
};
pub use dashboard::{
    DashboardLayout, DashboardProfile, GRID_COLUMNS, GRID_MAX_ROWS, LowStockThreshold,
    ThresholdUnit, WidgetInstance, WidgetKind, WidgetLimits, WidgetSettings, default_widgets,
};
pub use error::DomainError;
pub use events::EventLevel;
pub use settings::{
    ALL_KEYS, EffectQuality, HeatPreset, HeatPresets, Locale, Palette, SeenVersion, Settings,
    SettingsPatch, Theme, ThemeEffects, ThemeEffectsMap,
};
pub use spool::{
    COST_MAX_MINOR, Currency, MaterialType, Money, NOMINAL_MAX_G, NOMINAL_MIN_G, Spool, SpoolInput,
    percent_of,
};
pub use version::{API_VERSION, APP_NAME, APP_VERSION, SETTINGS_SCHEMA_VERSION, build_target};

/// Связка слотов AMS с катушками склада и правила импорта.
mod ams_spool;
/// Модульная компоновка рабочего места принтера.
pub mod printer_workspace;
/// Регистрации и телеметрия оборудования.
pub mod printers;
