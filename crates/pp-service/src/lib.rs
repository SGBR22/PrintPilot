//! Прикладные сервисы PrintPilot Studio.
//!
//! Сервисы описывают пользовательские сценарии поверх хранилища: настройки,
//! состояние ядра, журнал событий. Они не знают про HTTP и не форматируют
//! ответы — этим занимается `pp-api`.

pub mod assistant;
pub mod bridge;
pub mod changes;
pub mod dashboard_service;
pub mod error;
pub mod history;
pub mod lab;
pub mod lab_files;
mod lab_mesh;
pub mod lab_prints;
pub mod load;
pub mod mobile;
pub mod settings_service;
pub mod spool_service;
pub mod system_service;

/// Пишет событие журнала, не прерывая сценарий: журнал — диагностика, и его
/// сбой не должен отменять уже сохранённые данные (иначе повтор запроса
/// создаст дубликат).
pub(crate) async fn record_soft(
    pool: &sqlx::SqlitePool,
    kind: &str,
    message: &str,
    payload: &serde_json::Value,
) {
    if let Err(error) = pp_store::events::record(
        pool,
        pp_domain::EventLevel::Info,
        kind,
        message,
        Some(payload),
    )
    .await
    {
        tracing::warn!(%error, kind, "event was not recorded");
    }
}

/// Синхронизация AMS со складом катушек.
pub mod ams_sync;

pub use ams_sync::{AmsImportResultView, AmsImportView, AmsSlotChange, AmsSyncService};
pub use bridge::{BridgeService, BridgeView};
pub use changes::{ChangeFeed, Revisions};
pub use dashboard_service::{DashboardService, DashboardView, WidgetKindInfo};
pub use error::ServiceError;
pub use history::{HistoryFilter, HistoryService, HistoryTotals, HistoryView};
pub use lab::{LabFound, LabService, NoteFilter, ProjectView};
pub use load::{LoadMeter, LoadReport};
pub use mobile::{MobileError, MobileService};
pub use pp_store::{AppEvent, SpoolUsage};
pub use settings_service::{SettingsService, SettingsView};
pub use spool_service::{SpoolListView, SpoolService, SpoolSummary, SpoolView};
pub use system_service::{DbHealth, HealthReport, SystemDescriptor, SystemReport, SystemService};

/// Транспорт Bambu Lab: MQTT, команды и камера.
mod printer_bambu;
/// Авторизация Bambu Cloud.
pub mod printer_cloud;
/// План слайсера из файла задания на карте принтера.
mod printer_files;
/// Транспорт Klipper через HTTP API Moonraker.
mod printer_klipper;
/// Подключения и регистрации оборудования.
pub mod printers;
