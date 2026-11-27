//! Аутентификация локальной сессии.
//!
//! Ядро слушает только `127.0.0.1`, но на машине могут работать другие
//! процессы. Поэтому каждый запуск генерирует случайный токен сессии, который
//! получает только фронтенд приложения.

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

use crate::error::ApiError;
use crate::state::ApiState;

/// Заголовок с токеном сессии.
pub const SESSION_HEADER: &str = "x-pp-session";

/// Пропускает запрос только при совпадении токена сессии.
pub async fn require_session(
    State(state): State<ApiState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let provided = request
        .headers()
        .get(SESSION_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();

    if provided.is_empty() || !constant_time_eq(provided.as_bytes(), state.session_token.as_bytes())
    {
        tracing::warn!(
            path = %request.uri().path(),
            "request rejected: invalid session token"
        );
        return Err(ApiError::Unauthorized);
    }

    Ok(next.run(request).await)
}

/// Сравнение без раннего выхода, чтобы не давать тайминговую подсказку.
#[must_use]
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (left_byte, right_byte) in left.iter().zip(right.iter()) {
        difference |= left_byte ^ right_byte;
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_identical_values() {
        assert!(constant_time_eq(b"token", b"token"));
    }

    #[test]
    fn rejects_different_values_and_lengths() {
        assert!(!constant_time_eq(b"token", b"tokeN"));
        assert!(!constant_time_eq(b"token", b"token "));
        assert!(!constant_time_eq(b"", b"token"));
    }
}
