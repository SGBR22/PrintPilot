//! Уровни журнала событий ядра.

use std::fmt;

/// Уровень значимости события, записываемого в журнал `app_events`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventLevel {
    /// Информационное событие (запуск, применение миграций).
    Info,
    /// Предупреждение (деградация, повторная попытка).
    Warn,
    /// Ошибка, после которой приложение продолжает работу.
    Error,
}

impl EventLevel {
    /// Строковое представление для хранения в БД.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }

    /// Разбор значения из БД.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "info" => Some(Self::Info),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

impl fmt::Display for EventLevel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_string() {
        for level in [EventLevel::Info, EventLevel::Warn, EventLevel::Error] {
            assert_eq!(EventLevel::parse(level.as_str()), Some(level));
        }
        assert_eq!(EventLevel::parse("trace"), None);
    }
}
