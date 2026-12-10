//! Прикладные сервисы PrintPilot Studio.
//!
//! Сервисы описывают пользовательские сценарии поверх хранилища: настройки,
//! состояние ядра, журнал событий. Они не знают про HTTP и не форматируют
//! ответы — этим занимается `pp-api`.

pub mod dashboard_service;
pub mod error;
pub mod settings_service;
pub mod spool_service;
pub mod system_service;

/// Синхронизация AMS со складом катушек.
pub mod ams_sync;

pub use ams_sync::{AmsImportResultView, AmsImportView, AmsSyncService};
pub use dashboard_service::{DashboardService, DashboardView, WidgetKindInfo};
pub use error::ServiceError;
pub use pp_store::{AppEvent, SpoolUsage};
pub use settings_service::{SettingsService, SettingsView};
pub use spool_service::{SpoolListView, SpoolService, SpoolSummary, SpoolView};
pub use system_service::{DbHealth, HealthReport, SystemDescriptor, SystemReport, SystemService};

/// Транспорт Bambu Lab: MQTT, команды и камера.
mod printer_bambu;
/// Авторизация Bambu Cloud.
pub mod printer_cloud;
/// Транспорт Klipper через HTTP API Moonraker.
mod printer_klipper;
/// Подключения и регистрации оборудования.
pub mod printers;
