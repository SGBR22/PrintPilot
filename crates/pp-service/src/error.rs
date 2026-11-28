//! Ошибки прикладного слоя.

use pp_domain::DomainError;
use pp_store::StoreError;
use thiserror::Error;

/// Ошибка выполнения сценария.
#[derive(Debug, Error)]
pub enum ServiceError {
    /// Ошибка хранилища.
    #[error(transparent)]
    Store(#[from] StoreError),

    /// Нарушение доменного правила.
    #[error(transparent)]
    Domain(#[from] DomainError),
}

impl ServiceError {
    /// Машинный код для API: ошибки валидации отделяются от внутренних сбоев.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Domain(error) => error.code(),
            Self::Store(StoreError::Domain(error)) => error.code(),
            Self::Store(_) => "internal",
        }
    }

    /// Является ли ошибка следствием неверных входных данных.
    #[must_use]
    pub fn is_validation(&self) -> bool {
        self.code() == "validation_error"
    }

    /// Можно ли восстановить состояние значением по умолчанию.
    ///
    /// Так помечаются только повреждённые сохранённые данные: сбой базы или
    /// ошибка ввода сюда не попадают, иначе приложение маскировало бы реальную
    /// проблему «сбросом настроек».
    #[must_use]
    pub fn is_recoverable(&self) -> bool {
        match self {
            // Ошибка ввода приходит от клиента и означает неверный запрос,
            // а не испорченную базу: восстановление здесь недопустимо.
            Self::Domain(_) => false,
            Self::Store(error) => error.is_corrupt(),
        }
    }
}
