//! Слой хранения PrintPilot Studio.
//!
//! Единственное место в рабочем пространстве, где есть SQL. Верхние слои
//! работают с типизированными операциями, а не с запросами.

pub mod dashboard;
pub mod devices;
pub mod error;
pub mod events;
pub mod history;
pub mod lab;
pub mod lab_prints;
pub mod memory;
pub mod meta;
pub mod pool;
pub mod settings;
pub mod spools;

/// Привязки слотов AMS к катушкам склада.
pub mod ams_links;
/// Последнее известное состояние слотов AMS.
pub mod ams_slots;

pub use error::StoreError;
pub use events::{AppEvent, SpoolUsage};
pub use pool::{
    MigrationReport, applied_migrations, backup_before_migrate, connect, connect_watched,
    journal_mode, migrate,
};
pub use spools::SpoolTotals;

/// Репозиторий принтеров.
pub mod printers;
/// Репозиторий компоновки рабочего места принтера.
pub mod printers_workspace;
