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

    /// Не удалась копия базы перед обновлением: миграции не запускались.
    #[error(
        "не удалось сделать резервную копию базы в {path}: {reason}. \
         База не изменена. Освободите место на диске и запустите программу снова"
    )]
    Backup {
        /// Куда писалась копия.
        path: String,
        /// Причина отказа.
        reason: String,
    },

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

impl StoreError {
    /// Означает ли ошибка повреждённые или устаревшие данные, а не сбой базы.
    ///
    /// Такие записи можно заменить значением по умолчанию, предварительно
    /// зафиксировав событие: молча терять данные нельзя, но и отказывать
    /// пользователю в рабочем пространстве из-за одной испорченной строки — тоже.
    #[must_use]
    pub fn is_corrupt(&self) -> bool {
        matches!(
            self,
            Self::InvalidJson { .. } | Self::InvalidColumn { .. } | Self::Domain(_)
        )
    }
}
