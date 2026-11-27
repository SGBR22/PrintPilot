//! Логирование: консоль плюс ежедневный файл в каталоге журналов.
//!
//! Уровень управляется `PRINTPILOT_LOG`. Если подписчик уже инициализирован
//! (повторный `bootstrap` в тестах), повторная инициализация не считается
//! ошибкой — в этом процессе просто продолжает работать прежний слой.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::error::InitError;

/// Держит фоновый writer файла журнала живым, пока живёт ядро.
#[derive(Debug)]
pub struct LogGuard {
    _file_guard: WorkerGuard,
}

/// Инициализирует журналирование в консоль и файл `studio.log.<дата>`.
pub fn init(log_dir: &Path, filter: &str) -> Result<LogGuard, InitError> {
    std::fs::create_dir_all(log_dir)?;

    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("studio")
        .filename_suffix("log")
        .build(log_dir)
        .map_err(|error| InitError::Io(std::io::Error::other(error)))?;

    let (file_writer, file_guard) = tracing_appender::non_blocking(appender);

    let env_filter = EnvFilter::try_new(filter).unwrap_or_else(|_| EnvFilter::new("info"));

    let console_layer = tracing_subscriber::fmt::layer().with_target(true).compact();

    let file_layer = tracing_subscriber::fmt::layer()
        .with_target(true)
        .with_ansi(false)
        .with_writer(file_writer);

    let initialized = tracing_subscriber::registry()
        .with(env_filter)
        .with(console_layer)
        .with(file_layer)
        .try_init();

    if initialized.is_ok() {
        tracing::info!(dir = %log_dir.display(), "logging initialised");
    }

    Ok(LogGuard {
        _file_guard: file_guard,
    })
}
