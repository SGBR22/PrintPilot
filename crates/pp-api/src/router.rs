//! Сборка маршрутов, middleware и CORS-политики.

use std::time::Duration;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware;
use axum::routing::{get, patch, post, put};
use tower_http::cors::CorsLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::auth;
use crate::lan;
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
const MAX_BODY_BYTES: usize = 512 * 1024;
/// То же до сопряжения телефона.
const MAX_OPEN_BODY_BYTES: usize = 64 * 1024;

/// Таймаут обработки запроса.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Предел тела запроса помощника: переписка и запись голоса.
const ASSISTANT_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Таймаут ответа помощника: первая загрузка модели в память занимает минуты.
const ASSISTANT_TIMEOUT: Duration = Duration::from_secs(360);

/// Собирает маршрутизатор API для окна программы.
pub fn router(state: ApiState) -> Router {
    let guard = middleware::from_fn_with_state(state.clone(), auth::require_session);
    let api = limited(
        fast_routes().route_layer(guard.clone()),
        slow_routes().route_layer(guard),
    );
    common(Router::new().nest(API_PREFIX, api))
        .layer(cors_layer())
        .with_state(state)
}

/// Собирает маршрутизатор для телефона: свой вход и явный список маршрутов.
/// CORS не нужен: запросы шлёт приложение, а не страница в браузере.
pub fn phone_router(state: ApiState) -> Router {
    let guard = middleware::from_fn_with_state(state.clone(), lan::require_device);
    let api = limited(
        fast_routes().route_layer(guard.clone()),
        slow_routes().route_layer(guard.clone()),
    );
    // Файл задания весит десятки мегабайт, а подтверждения на компьютере ждут
    // до двух минут: общий таймаут им не подходит.
    let patient = Router::new()
        .route("/history/{id}/file", get(routes::history::file))
        .route_layer(guard)
        .merge(lan::open_routes().layer(RequestBodyLimitLayer::new(MAX_OPEN_BODY_BYTES)));
    common(Router::new().nest(API_PREFIX, api.merge(patient)))
        .layer(middleware::from_fn(lan::require_home))
        .with_state(state)
}

fn common(router: Router<ApiState>) -> Router<ApiState> {
    router
        .fallback(routes::not_found)
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        .layer(TraceLayer::new_for_http())
}

/// Пределы размера и времени: общие и отдельные для помощника.
fn limited(fast: Router<ApiState>, slow: Router<ApiState>) -> Router<ApiState> {
    let fast = fast
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            REQUEST_TIMEOUT,
        ))
        .layer(RequestBodyLimitLayer::new(MAX_BODY_BYTES));
    let slow = slow
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            ASSISTANT_TIMEOUT,
        ))
        // История переписки и минута звука не помещаются в общий предел.
        .layer(axum::extract::DefaultBodyLimit::max(ASSISTANT_BODY_BYTES))
        .layer(RequestBodyLimitLayer::new(ASSISTANT_BODY_BYTES));
    fast.merge(slow)
}

fn slow_routes() -> Router<ApiState> {
    Router::new()
        .route("/assistant/chat", post(routes::assistant::chat))
        .route("/assistant/transcribe", post(routes::assistant::transcribe))
}

fn fast_routes() -> Router<ApiState> {
    Router::new()
        .route("/changes", get(routes::meta::changes))
        .route(
            "/mobile",
            get(routes::mobile::read).put(routes::mobile::configure),
        )
        .route("/mobile/invite", post(routes::mobile::invite))
        .route("/mobile/pending/{id}", post(routes::mobile::answer))
        .route(
            "/mobile/devices/{id}",
            axum::routing::delete(routes::mobile::revoke),
        )
        .route("/meta/health", get(routes::meta::health))
        .route("/meta/system", get(routes::meta::system))
        .route("/meta/load", get(routes::meta::load))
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
        .route("/lab/projects/{id}/mesh", get(routes::lab::mesh))
        .route("/lab/projects/{id}/open", post(routes::lab::open))
        .route("/lab/projects/{id}/plates", get(routes::lab::plates))
        .route(
            "/lab/projects/{id}/prints",
            get(routes::lab::project_prints),
        )
        .route("/lab/projects/{id}/copy", post(routes::lab::copy_project))
        .route("/lab/prints", get(routes::lab::prints))
        .route("/lab/prints/{job_id}", put(routes::lab::set_print))
        .route("/lab/shopping", get(routes::lab::shopping))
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
            HeaderName::from_static(routes::BASE_HEADER),
            HeaderName::from_static(routes::ID_HEADER),
        ])
        .max_age(Duration::from_secs(600))
}
