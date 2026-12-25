//! API для телефона: тот же набор обработчиков, но другой вход и явный список
//! разрешённых маршрутов.
//!
//! Маршрут, которого нет в [`ALLOWED`], телефону недоступен. Тест сверяет
//! список с `router.rs`, поэтому новый маршрут требует осознанного решения.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt as _;
use pp_service::MobileService;
use pp_service::mobile::{Grant, PROTOCOL, is_home};
use serde::{Deserialize, Serialize};

use crate::auth::SESSION_HEADER;
use crate::error::ApiError;
use crate::state::ApiState;

/// Маршруты, доступные телефону.
pub const ALLOWED: &[&str] = &[
    "/changes",
    "/meta/health",
    "/meta/system",
    "/meta/events",
    "/meta/ams-usage",
    "/settings",
    "/spools",
    "/spools/{id}",
    "/dashboard/layout",
    "/printers",
    "/printers/{id}",
    "/printers/{id}/command",
    "/printers/{id}/reconnect",
    "/printers/ams/changes",
    "/printers/{id}/ams/import",
    "/printers/{id}/ams/links/{unit}/{slot}",
    "/printers/{id}/camera/frame",
    "/printers/{id}/camera/certificate",
    "/printers/{id}/camera/trust",
    "/printers/events",
    "/printers/check",
    "/printers/certificate/{address}",
    "/printers/discover",
    "/printers/cloud/login",
    "/assistant",
    "/assistant/install",
    "/assistant/stop",
    "/assistant/select",
    "/assistant/models/{id}",
    "/assistant/experience",
    "/assistant/experience/{id}",
    "/assistant/actions/{id}",
    "/assistant/memory",
    "/assistant/memory/{id}",
    "/assistant/chat",
    "/assistant/transcribe",
    "/history",
    "/history/{id}/preview",
    "/history/{id}/file",
    "/bridge",
    "/lab/projects",
    "/lab/projects/{id}",
    "/lab/projects/{id}/files",
    "/lab/projects/{id}/image",
    "/lab/projects/{id}/mesh",
    "/lab/projects/{id}/plates",
    "/lab/projects/{id}/prints",
    "/lab/projects/{id}/copy",
    "/lab/prints",
    "/lab/prints/{job_id}",
    "/lab/shopping",
    "/lab/notes",
    "/lab/notes/{id}",
];

/// Маршруты, которые намеренно остаются на компьютере.
pub const DESKTOP_ONLY: &[&str] = &[
    // Доски компьютера телефон не перезаписывает.
    "/dashboard/layout/reset",
    "/printers/workspace",
    "/printers/workspace/reset",
    // Действие происходит на экране или диске компьютера.
    "/history/{id}/export",
    "/lab/projects/{id}/open",
    // Принимает путь к любой папке диска.
    "/assistant/search",
    "/app/shutdown",
    // Телефон показывает собственную нагрузку.
    "/meta/load",
    // Телефон не выдаёт доступ другим телефонам.
    "/mobile",
    "/mobile/invite",
    "/mobile/pending/{id}",
    "/mobile/devices/{id}",
];

/// Настройки, общие для телефона и компьютера; остальные у каждого свои.
pub const SHARED_SETTINGS: &[&str] = &["heat_presets"];

/// Отметка запроса, пришедшего с телефона.
#[derive(Debug, Clone, Copy)]
pub struct FromPhone;

/// Маршруты до входа: приветствие и подключение.
pub(crate) fn open_routes() -> Router<ApiState> {
    Router::new()
        .route("/hello", get(hello))
        .route("/pair", post(pair))
}

/// Что ядро говорит о себе до входа.
#[derive(Debug, Serialize)]
struct Hello {
    app: &'static str,
    version: &'static str,
    protocol: u32,
}

async fn hello() -> Json<Hello> {
    Json(Hello {
        app: "printpilot",
        version: pp_domain::APP_VERSION,
        protocol: PROTOCOL,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PairInput {
    code: String,
    name: String,
}

async fn pair(
    State(state): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(input): Json<PairInput>,
) -> Result<Json<Grant>, ApiError> {
    Ok(Json(
        service(&state)?
            .pair(&input.code, &input.name, peer.ip())
            .await?,
    ))
}

fn service(state: &ApiState) -> Result<&MobileService, ApiError> {
    state.mobile.as_ref().ok_or(ApiError::Internal)
}

/// Отсекает запросы не из домашней сети.
pub(crate) async fn require_home(request: Request, next: Next) -> Result<Response, ApiError> {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
    if !peer.is_some_and(|ConnectInfo(peer)| is_home(peer.ip())) {
        return Err(ApiError::NotFound);
    }
    Ok(next.run(request).await)
}

/// Пропускает телефон с действующим токеном к разрешённому маршруту.
pub(crate) async fn require_device(
    State(state): State<ApiState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let token = request
        .headers()
        .get(SESSION_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let session = service(&state)?
        .authorize(token)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let path = request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
        .and_then(|path| path.strip_prefix(crate::API_PREFIX))
        .unwrap_or_default();
    let writes_board = path == "/dashboard/layout" && request.method() != axum::http::Method::GET;
    if !ALLOWED.contains(&path) || writes_board {
        return Err(ApiError::NotFound);
    }
    request.extensions_mut().insert(FromPhone);
    let response = tokio::select! {
        () = session.cancelled() => return Err(ApiError::Unauthorized),
        response = next.run(request) => response,
    };
    // Отзыв доступа обрывает и уже открытый поток событий.
    let (parts, body) = response.into_parts();
    let body = Body::from_stream(
        body.into_data_stream()
            .take_until(session.cancelled_owned()),
    );
    Ok(Response::from_parts(parts, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пути из `router.rs`: по одной строке в кавычках после `.route(`.
    fn declared() -> Vec<&'static str> {
        include_str!("router.rs")
            .split(".route(")
            .skip(1)
            .filter_map(|call| call.split('"').nth(1))
            .collect()
    }

    #[test]
    fn every_route_is_deliberately_open_or_closed_to_the_phone() {
        let declared = declared();
        assert!(declared.len() > 40, "список маршрутов не разобран");
        for path in &declared {
            assert!(
                ALLOWED.contains(path) != DESKTOP_ONLY.contains(path),
                "{path}: решите, можно ли это телефону"
            );
        }
        for path in ALLOWED.iter().chain(DESKTOP_ONLY) {
            assert!(declared.contains(path), "{path}: такого маршрута нет");
        }
    }
}
