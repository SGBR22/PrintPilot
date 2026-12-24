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

    /// Поле катушки не прошло валидацию.
    #[error("invalid spool field `{field}`: {reason}")]
    InvalidSpool {
        /// Имя поля в терминах API.
        field: &'static str,
        /// Причина отказа в человекочитаемом виде.
        reason: String,
    },

    /// Запрошенная катушка отсутствует на складе.
    #[error("spool not found: {id}")]
    SpoolNotFound {
        /// Идентификатор, по которому искали катушку.
        id: String,
    },

    /// Запись изменили на другом устройстве, пока её правили здесь.
    #[error("запись уже изменена на другом устройстве")]
    Conflict,

    /// Раскладка рабочего пространства нарушает инварианты сетки.
    ///
    /// Такое значение не должно попасть ни в базу, ни на экран: раскладка
    /// пришла бы с наложением виджетов или с размерами вне допустимых границ.
    #[error("invalid dashboard field `{field}`: {reason}")]
    InvalidDashboard {
        /// Имя поля в терминах API.
        field: &'static str,
        /// Причина отказа в человекочитаемом виде.
        reason: String,
    },

    /// Поле принтера или команды не прошло валидацию.
    #[error("invalid printer field `{field}`: {reason}")]
    InvalidPrinter {
        /// Имя поля в терминах API.
        field: &'static str,
        /// Причина отказа в человекочитаемом виде.
        reason: String,
    },

    /// Раскладка рабочего места принтера нарушает инварианты сетки.
    #[error("invalid printer workspace field `{field}`: {reason}")]
    InvalidPrinterWorkspace {
        /// Имя поля в терминах API.
        field: &'static str,
        /// Причина отказа в человекочитаемом виде.
        reason: String,
    },

    /// Запись лаборатории (проект, заметка, эксперимент) не прошла проверку.
    #[error("{field}: {reason}")]
    InvalidLab {
        /// Имя поля в терминах API.
        field: &'static str,
        /// Причина отказа в человекочитаемом виде.
        reason: String,
    },

    /// Запись лаборатории не найдена.
    #[error("запись лаборатории не найдена: {id}")]
    LabNotFound {
        /// Идентификатор.
        id: String,
    },

    /// Действие импорта из AMS противоречит текущим привязкам или складу.
    #[error("invalid AMS link field `{field}`: {reason}")]
    InvalidAmsLink {
        /// Имя поля в терминах API.
        field: &'static str,
        /// Причина отказа в человекочитаемом виде.
        reason: String,
    },
}

impl DomainError {
    /// Стабильный машинный код ошибки для API и логов.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownSetting { .. }
            | Self::InvalidSettingValue { .. }
            | Self::InvalidSpool { .. }
            | Self::InvalidDashboard { .. }
            | Self::InvalidPrinter { .. }
            | Self::InvalidPrinterWorkspace { .. }
            | Self::InvalidAmsLink { .. }
            | Self::InvalidLab { .. } => "validation_error",
            Self::Conflict => "conflict",
            Self::SpoolNotFound { .. } | Self::LabNotFound { .. } => "not_found",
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
    fn spool_errors_map_to_stable_codes() {
        let invalid = DomainError::InvalidSpool {
            field: "nominal_weight_g",
            reason: "must be between 50 and 20000 grams".to_owned(),
        };
        assert_eq!(invalid.code(), "validation_error");

        let missing = DomainError::SpoolNotFound {
            id: "abc".to_owned(),
        };
        assert_eq!(missing.code(), "not_found");
        assert!(missing.to_string().contains("abc"));
    }

    #[test]
    fn invalid_dashboard_maps_to_validation_code() {
        let error = DomainError::InvalidDashboard {
            field: "widgets",
            reason: "виджеты пересекаются".to_owned(),
        };
        assert_eq!(error.code(), "validation_error");
        assert!(error.to_string().contains("widgets"));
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
