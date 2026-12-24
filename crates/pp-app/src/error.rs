//! Ошибки инициализации и остановки ядра.

use thiserror::Error;

/// Ошибка запуска или остановки ядра.
#[derive(Debug, Error)]
pub enum InitError {
    /// Не удалось определить каталог данных платформы.
    #[error("cannot determine application data directory; set PRINTPILOT_DATA_DIR")]
    NoDataDirectory,

    /// Ошибка файловой системы.
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),

    /// Ошибка хранилища.
    #[error(transparent)]
    Store(#[from] pp_store::StoreError),

    /// Ошибка прикладного сервиса.
    #[error(transparent)]
    Service(#[from] pp_service::ServiceError),
    /// Ошибка запуска подключений принтеров.
    #[error(transparent)]
    Printers(#[from] pp_service::printers::PrinterError),

    /// Ошибка подготовки доступа с телефона.
    #[error(transparent)]
    Mobile(#[from] pp_service::MobileError),

    /// Ошибка сериализации служебных данных.
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    /// Не удалось занять порт.
    #[error("failed to bind core listener on 127.0.0.1:{port}: {source}")]
    Bind {
        /// Запрошенный порт (`0` — эфемерный).
        port: u16,
        /// Причина отказа.
        source: std::io::Error,
    },
}
