//! Интеграционные тесты HTTP API: аутентификация, настройки, диагностика, завершение.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use chrono::Utc;
use http_body_util::BodyExt;
use pp_api::{ApiState, router};
use pp_domain::Settings;
use pp_service::{SettingsService, SystemDescriptor, SystemService};
use pp_store::{connect, migrate, settings};
use serde_json::Value;
use sqlx::SqlitePool;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const TOKEN: &str = "test-session-token";

struct Harness {
    _dir: tempfile::TempDir,
    app: Router,
    shutdown: CancellationToken,
    pool: SqlitePool,
}

async fn harness() -> Harness {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("studio.sqlite3");
    let pool = connect(&db_path).await.expect("connect");
    migrate(&pool).await.expect("migrate");
    settings::seed_defaults(&pool, &Settings::default())
        .await
        .expect("seed");

    let descriptor = SystemDescriptor {
        data_dir: dir.path().display().to_string(),
        log_dir: dir.path().join("logs").display().to_string(),
        db_path: db_path.display().to_string(),
        is_desktop: true,
        started_at: Utc::now(),
        app_version: pp_domain::APP_VERSION.to_owned(),
        build_target: pp_domain::build_target(),
    };

    let shutdown = CancellationToken::new();
    let state = ApiState::new(
        SettingsService::new(pool.clone()),
        SystemService::new(pool.clone(), descriptor),
        TOKEN,
        shutdown.clone(),
    );

    Harness {
        _dir: dir,
        app: router(state),
        shutdown,
        pool,
    }
}

fn request(method: Method, path: &str, body: Option<&str>, token: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        builder = builder.header("x-pp-session", token);
    }
    builder
        .body(body.map_or_else(Body::empty, |payload| Body::from(payload.to_owned())))
        .expect("request")
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

#[tokio::test]
async fn rejects_requests_without_token() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/meta/health", None, None),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "unauthorized");
}

#[tokio::test]
async fn rejects_requests_with_foreign_token() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/settings", None, Some("wrong")),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "unauthorized");
}

#[tokio::test]
async fn health_reports_database_state() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/meta/health", None, Some(TOKEN)),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["db"]["journal_mode"], "wal");
    assert!(
        body["db"]["migrations_applied"]
            .as_i64()
            .unwrap_or_default()
            >= 1
    );
    assert_eq!(body["version"], pp_domain::APP_VERSION);
}

#[tokio::test]
async fn system_info_marks_desktop_origin() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/meta/system", None, Some(TOKEN)),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["is_desktop"], true);
    assert_eq!(body["api_version"], "v1");
    assert_eq!(body["app_name"], pp_domain::APP_NAME);
}

#[tokio::test]
async fn settings_start_with_defaults() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/settings", None, Some(TOKEN)),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["values"]["theme"], "system");
    assert_eq!(body["values"]["locale"], "ru");
    assert_eq!(body["values"]["telemetry_enabled"], false);
    assert_eq!(body["schema_version"], pp_domain::SETTINGS_SCHEMA_VERSION);
}

#[tokio::test]
async fn patch_updates_settings_and_persists_them() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(
            Method::PATCH,
            "/api/v1/settings",
            Some(r#"{"theme":"dark","locale":"en","sidebar_collapsed":true}"#),
            Some(TOKEN),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["values"]["theme"], "dark");
    assert_eq!(body["values"]["locale"], "en");
    assert_eq!(body["values"]["sidebar_collapsed"], true);

    let stored = settings::load(&harness.pool).await.expect("reload");
    assert_eq!(stored.theme, pp_domain::Theme::Dark);
    assert_eq!(stored.locale, pp_domain::Locale::En);

    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/settings", None, Some(TOKEN)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["values"]["theme"], "dark");
}

#[tokio::test]
async fn patch_rejects_invalid_enum_in_standard_error_format() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(
            Method::PATCH,
            "/api/v1/settings",
            Some(r#"{"theme":"neon"}"#),
            Some(TOKEN),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("theme"),
        "сообщение должно указывать на поле: {body}"
    );
}

#[tokio::test]
async fn patch_rejects_unknown_field() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(
            Method::PATCH,
            "/api/v1/settings",
            Some(r#"{"them":"dark"}"#),
            Some(TOKEN),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
}

#[tokio::test]
async fn unknown_route_returns_not_found() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/nope", None, Some(TOKEN)),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
}

#[tokio::test]
async fn events_endpoint_reflects_settings_changes() {
    let harness = harness().await;
    let _ = send(
        &harness.app,
        request(
            Method::PATCH,
            "/api/v1/settings",
            Some(r#"{"reduce_motion":true}"#),
            Some(TOKEN),
        ),
    )
    .await;

    let (status, body) = send(
        &harness.app,
        request(
            Method::GET,
            "/api/v1/meta/events?limit=5",
            None,
            Some(TOKEN),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["kind"], "settings_updated");
}

#[tokio::test]
async fn shutdown_endpoint_raises_signal() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::POST, "/api/v1/app/shutdown", None, Some(TOKEN)),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "shutting_down");
    assert!(harness.shutdown.is_cancelled());
}

#[tokio::test]
async fn state_token_is_not_logged_or_echoed() {
    // Токен не должен попадать в тело ответа ни на одном маршруте.
    let harness = harness().await;
    let token = Arc::<str>::from(TOKEN);
    let (_, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/meta/system", None, Some(&token)),
    )
    .await;
    assert!(!body.to_string().contains(TOKEN));
}
