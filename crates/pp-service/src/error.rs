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
}
