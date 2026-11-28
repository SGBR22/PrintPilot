//! Прикладные сервисы PrintPilot Studio.
//!
//! Сервисы описывают пользовательские сценарии поверх хранилища: настройки,
//! состояние ядра, журнал событий. Они не знают про HTTP и не форматируют
//! ответы — этим занимается `pp-api`.

pub mod error;
pub mod settings_service;
pub mod spool_service;
pub mod system_service;

pub use error::ServiceError;
pub use pp_store::AppEvent;
pub use settings_service::{SettingsService, SettingsView};
pub use spool_service::{SpoolListView, SpoolService, SpoolSummary, SpoolView};
pub use system_service::{DbHealth, HealthReport, SystemDescriptor, SystemReport, SystemService};
