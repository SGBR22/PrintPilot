//! Конфигурация запуска ядра.
//!
//! Все параметры имеют безопасные значения по умолчанию: ядро слушает только
//! loopback на эфемерном порту.

use std::path::PathBuf;

/// Параметры запуска ядра.
#[derive(Debug, Clone)]
pub struct CoreConfig {
    /// Порт HTTP API на `127.0.0.1` (`0` — выбрать свободный).
    pub bind_port: u16,
    /// Запущено ли ядро внутри десктопной оболочки.
    pub desktop: bool,
    /// Фильтр уровней логирования (`RUST_LOG`-совместимый).
    pub log_filter: String,
    /// Явный каталог данных (тесты, встраиваемые сценарии).
    pub data_dir_override: Option<PathBuf>,
    /// Файл, в который ядро записывает адрес API и токен сессии.
    ///
    /// Предназначен только для разработки и e2e-проверок: обычный запуск
    /// обходится без него, а токен живёт в памяти процесса.
    pub bootstrap_file: Option<PathBuf>,
}

impl Default for CoreConfig {
    fn default() -> Self {
        Self {
            bind_port: 0,
            desktop: false,
            log_filter: "info,pp_api=debug,pp_store=info".to_owned(),
            data_dir_override: None,
            bootstrap_file: None,
        }
    }
}

impl CoreConfig {
    /// Переменная окружения с портом API.
    pub const ENV_PORT: &'static str = "PRINTPILOT_PORT";
    /// Переменная окружения с фильтром логирования.
    pub const ENV_LOG: &'static str = "PRINTPILOT_LOG";
    /// Переменная окружения с путём к файлу параметров запуска (dev/e2e).
    pub const ENV_BOOTSTRAP_FILE: &'static str = "PRINTPILOT_BOOTSTRAP_FILE";

    /// Читает конфигурацию из окружения, игнорируя некорректные значения
    /// (порт вне диапазона или мусор → значение по умолчанию).
    #[must_use]
    pub fn from_env() -> Self {
        let mut config = Self::default();

        if let Ok(raw) = std::env::var(Self::ENV_PORT) {
            if let Ok(port) = raw.trim().parse::<u16>() {
                config.bind_port = port;
            }
        }

        if let Ok(raw) = std::env::var(Self::ENV_LOG) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                config.log_filter = trimmed.to_owned();
            }
        }

        if let Ok(raw) = std::env::var(Self::ENV_BOOTSTRAP_FILE) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                config.bootstrap_file = Some(PathBuf::from(trimmed));
            }
        }

        config
    }

    /// Помечает конфигурацию как десктопную.
    #[must_use]
    pub fn desktop(mut self, desktop: bool) -> Self {
        self.desktop = desktop;
        self
    }

    /// Задаёт порт.
    #[must_use]
    pub fn port(mut self, port: u16) -> Self {
        self.bind_port = port;
        self
    }

    /// Задаёт каталог данных вместо платформенного.
    #[must_use]
    pub fn data_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.data_dir_override = Some(dir.into());
        self
    }

    /// Задаёт фильтр логирования.
    #[must_use]
    pub fn log_filter(mut self, filter: impl Into<String>) -> Self {
        self.log_filter = filter.into();
        self
    }

    /// Задаёт файл с параметрами запуска (dev/e2e).
    #[must_use]
    pub fn bootstrap_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.bootstrap_file = Some(path.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_local_and_quiet_by_default() {
        let config = CoreConfig::default();
        assert_eq!(config.bind_port, 0);
        assert!(!config.desktop);
        assert!(config.log_filter.contains("info"));
        assert!(config.data_dir_override.is_none());
    }

    #[test]
    fn builder_overrides_values() {
        let config = CoreConfig::default()
            .desktop(true)
            .port(4242)
            .log_filter("warn")
            .data_dir("C:/tmp/pp");
        assert!(config.desktop);
        assert_eq!(config.bind_port, 4242);
        assert_eq!(config.log_filter, "warn");
        assert_eq!(config.data_dir_override, Some(PathBuf::from("C:/tmp/pp")));
    }
}
