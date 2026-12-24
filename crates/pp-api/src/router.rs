//! Сборка маршрутов, middleware и CORS-политики.

use std::time::Duration;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware;
use axum::routing::{get, patch, post};
use tower_http::cors::CorsLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::auth;
use crate::routes;
use crate::state::ApiState;

/// Префикс версионированного API.
pub const API_PREFIX: &str = "/api/v1";

/// Источники, которым разрешены запросы к API.
///
/// Это вебвью Tauri (`tauri://localhost` и его Windows-вариант) и dev-сервер
/// Vite. Список намеренно закрытый.
const ALLOWED_ORIGINS: [&str; 5] = [
    "http://tauri.localhost",
    "https://tauri.localhost",
    "tauri://localhost",
    "http://localhost:1420",
    "http://127.0.0.1:1420",
];

/// Максимальный размер тела запроса.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// Таймаут обработки запроса.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Предел тела запроса помощника: переписка и запись голоса.
const ASSISTANT_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Таймаут ответа помощника: первая загрузка модели в память занимает минуты.
const ASSISTANT_TIMEOUT: Duration = Duration::from_secs(360);

/// Собирает маршрутизатор API.
pub fn router(state: ApiState) -> Router {
    let protected = Router::new()
        .route("/meta/health", get(routes::meta::health))
        .route("/meta/system", get(routes::meta::system))
        .route("/meta/events", get(routes::meta::events))
        .route("/meta/ams-usage", get(routes::meta::ams_usage))
        .route(
            "/settings",
            get(routes::settings::read).patch(routes::settings::update),
        )
        .route(
            "/spools",
            get(routes::spools::list).post(routes::spools::create),
        )
        .route(
            "/spools/{id}",
            get(routes::spools::read)
                .patch(routes::spools::update)
                .delete(routes::spools::delete),
        )
        .route(
            "/dashboard/layout",
            get(routes::dashboard::read).put(routes::dashboard::save),
        )
        .route("/dashboard/layout/reset", post(routes::dashboard::reset))
        .route(
            "/printers",
            get(routes::printers::list).post(routes::printers::create),
        )
        .route(
            "/printers/{id}",
            get(routes::printers::read)
                .patch(routes::printers::update)
                .delete(routes::printers::remove),
        )
        .route("/printers/{id}/command", post(routes::printers::command))
        .route(
            "/printers/{id}/reconnect",
            post(routes::printers::reconnect),
        )
        .route("/printers/ams/changes", get(routes::ams::changes))
        .route(
            "/printers/{id}/ams/import",
            get(routes::ams::import_plan).post(routes::ams::import_confirm),
        )
        .route(
            "/printers/{id}/ams/links/{unit}/{slot}",
            axum::routing::delete(routes::ams::unlink),
        )
        .route("/printers/{id}/camera/frame", get(routes::printers::camera))
        .route(
            "/printers/{id}/camera/certificate",
            get(routes::printers::camera_certificate),
        )
        .route(
            "/printers/{id}/camera/trust",
            post(routes::printers::camera_trust),
        )
        .route(
            "/printers/workspace",
            get(routes::printers::workspace).put(routes::printers::save_workspace),
        )
        .route(
            "/printers/workspace/reset",
            post(routes::printers::reset_workspace),
        )
        .route("/assistant", get(routes::assistant::status))
        .route("/assistant/install", post(routes::assistant::install))
        .route("/assistant/stop", post(routes::assistant::stop))
        .route("/assistant/select", post(routes::assistant::select))
        .route("/assistant/search", post(routes::assistant::search))
        .route(
            "/assistant/models/{id}",
            axum::routing::delete(routes::assistant::remove_model),
        )
        .route("/assistant/experience", get(routes::assistant::experience))
        .route(
            "/assistant/experience/{id}",
            post(routes::assistant::feedback).delete(routes::assistant::forget_episode),
        )
        .route("/assistant/actions/{id}", post(routes::assistant::confirm))
        .route("/history", get(routes::history::list))
        .route("/history/{id}/preview", get(routes::history::preview))
        .route("/history/{id}/export", post(routes::history::export))
        .route(
            "/bridge",
            get(routes::bridge::read).put(routes::bridge::select),
        )
        .route(
            "/lab/projects",
            get(routes::lab::projects).post(routes::lab::create_project),
        )
        .route(
            "/lab/projects/{id}",
            patch(routes::lab::update_project).delete(routes::lab::remove_project),
        )
        .route("/lab/projects/{id}/files", get(routes::lab::files))
        .route("/lab/projects/{id}/image", get(routes::lab::image))
        .route("/lab/projects/{id}/open", post(routes::lab::open))
        .route(
            "/lab/notes",
            get(routes::lab::notes).post(routes::lab::create_note),
        )
        .route(
            "/lab/notes/{id}",
            patch(routes::lab::update_note).delete(routes::lab::remove_note),
        )
        .route(
            "/assistant/memory",
            get(routes::assistant::memory)
                .post(routes::assistant::remember)
                .delete(routes::assistant::forget_all),
        )
        .route(
            "/assistant/memory/{id}",
            patch(routes::assistant::edit_fact).delete(routes::assistant::forget),
        )
        .route("/printers/events", get(routes::printers::events))
        .route("/printers/check", post(routes::printers::check))
        .route(
            "/printers/certificate/{address}",
            get(routes::printers::certificate),
        )
        .route("/printers/discover", get(routes::printers::discover))
        .route("/printers/cloud/login", post(routes::printers::cloud))
        .route("/app/shutdown", post(routes::app::shutdown))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_session,
        ))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            REQUEST_TIMEOUT,
        ))
        .layer(RequestBodyLimitLayer::new(MAX_BODY_BYTES));
    let slow = Router::new()
        .route("/assistant/chat", post(routes::assistant::chat))
        .route("/assistant/transcribe", post(routes::assistant::transcribe))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_session,
        ))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            ASSISTANT_TIMEOUT,
        ))
        // История переписки и минута звука не помещаются в общий предел.
        .layer(axum::extract::DefaultBodyLimit::max(ASSISTANT_BODY_BYTES))
        .layer(RequestBodyLimitLayer::new(ASSISTANT_BODY_BYTES));

    Router::new()
        .nest(API_PREFIX, protected.merge(slow))
        .fallback(routes::not_found)
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        .layer(TraceLayer::new_for_http())
        .layer(cors_layer())
        .with_state(state)
}

fn cors_layer() -> CorsLayer {
    let origins: Vec<HeaderValue> = ALLOWED_ORIGINS
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();

    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static(auth::SESSION_HEADER),
        ])
        .max_age(Duration::from_secs(600))
}
