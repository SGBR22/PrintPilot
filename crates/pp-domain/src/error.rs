//! Доменные ошибки, не зависящие от транспорта и хранилища.

use thiserror::Error;

/// Ошибка нарушения доменных правил.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    /// Передан ключ настройки, которого нет в текущей версии схемы.
    #[error("unknown setting key: {key}")]
    UnknownSetting {
        /// Ключ настройки.
        key: String,
    },

    /// Значение настройки не прошло валидацию.
    #[error("invalid value for setting `{key}`: {reason}")]
    InvalidSettingValue {
        /// Ключ настройки.
        key: String,
        /// Причина отказа в человекочитаемом виде.
        reason: String,
    },
}

impl DomainError {
    /// Стабильный машинный код ошибки для API и логов.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownSetting { .. } | Self::InvalidSettingValue { .. } => "validation_error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_setting_maps_to_validation_code() {
        let error = DomainError::UnknownSetting {
            key: "nope".to_owned(),
        };
        assert_eq!(error.code(), "validation_error");
        assert!(error.to_string().contains("nope"));
    }

    #[test]
    fn invalid_value_mentions_key_and_reason() {
        let error = DomainError::InvalidSettingValue {
            key: "theme".to_owned(),
            reason: "expected one of: system, light, dark".to_owned(),
        };
        let message = error.to_string();
        assert!(message.contains("theme"));
        assert!(message.contains("expected one of"));
    }
}
