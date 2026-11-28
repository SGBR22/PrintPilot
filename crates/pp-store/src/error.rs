//! Ошибки слоя хранения.

use thiserror::Error;

/// Ошибка работы с базой данных.
#[derive(Debug, Error)]
pub enum StoreError {
    /// Ошибка драйвера SQLite.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    /// Ошибка применения миграций.
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),

    /// Ошибка подготовки каталога или файла БД.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// Значение в БД не является корректным JSON.
    #[error("stored value for `{key}` is not valid JSON: {source}")]
    InvalidJson {
        /// Ключ записи.
        key: String,
        /// Причина, по которой JSON не разобрался.
        source: serde_json::Error,
    },

    /// Нарушено доменное правило (например, повреждённый набор настроек).
    #[error(transparent)]
    Domain(#[from] pp_domain::DomainError),

    /// Значение в столбце не удалось привести к доменному типу.
    ///
    /// Такое состояние означает повреждённые данные или запись в обход ядра:
    /// молча подставлять значение по умолчанию здесь нельзя.
    #[error("unexpected value in `{column}`: {value}")]
    InvalidColumn {
        /// Имя столбца.
        column: &'static str,
        /// Значение, которое не удалось разобрать.
        value: String,
    },
}
