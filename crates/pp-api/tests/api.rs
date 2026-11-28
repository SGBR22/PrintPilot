//! Интеграционные тесты HTTP API: аутентификация, настройки, диагностика, завершение.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use chrono::Utc;
use http_body_util::BodyExt;
use pp_api::{ApiState, router};
use pp_domain::Settings;
use pp_service::{SettingsService, SpoolService, SystemDescriptor, SystemService};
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
        SpoolService::new(pool.clone()),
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

const SPOOL_BODY: &str = r##"{
    "manufacturer": "Bambu Lab",
    "name": "PLA Basic",
    "material": "pla",
    "color_hex": "#FF8A00",
    "color_name": "Orange",
    "nominal_weight_g": 1000,
    "remaining_weight_g": 400,
    "purchase_cost": {"amount_minor": 2490, "currency": "rub"},
    "note": "полка A"
}"##;

async fn create_spool(app: &Router, body: &str) -> (StatusCode, Value) {
    send(
        app,
        request(Method::POST, "/api/v1/spools", Some(body), Some(TOKEN)),
    )
    .await
}

#[tokio::test]
async fn spools_require_session_token() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/spools", None, None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "unauthorized");
}

#[tokio::test]
async fn spool_list_starts_empty_with_zero_summary() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/spools", None, Some(TOKEN)),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().map(Vec::len), Some(0));
    assert_eq!(body["summary"]["count"], 0);
    assert_eq!(body["summary"]["remaining_total_g"], 0);
    assert_eq!(body["summary"]["remaining_percent"], 0.0);
}

#[tokio::test]
async fn spool_lifecycle_works_through_api() {
    let harness = harness().await;
    let (status, created) = create_spool(&harness.app, SPOOL_BODY).await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["manufacturer"], "Bambu Lab");
    assert_eq!(created["color_hex"], "#ff8a00", "цвет нормализуется");
    assert_eq!(created["remaining_percent"], 40.0);
    assert_eq!(created["purchase_cost"]["amount_minor"], 2490);
    assert_eq!(created["purchase_cost"]["currency"], "rub");
    let id = created["id"].as_str().expect("id").to_owned();

    let (status, single) = send(
        &harness.app,
        request(
            Method::GET,
            &format!("/api/v1/spools/{id}"),
            None,
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(single["id"], created["id"]);

    let (status, updated) = send(
        &harness.app,
        request(
            Method::PATCH,
            &format!("/api/v1/spools/{id}"),
            Some(&SPOOL_BODY.replace("\"remaining_weight_g\": 400", "\"remaining_weight_g\": 50")),
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["remaining_weight_g"], 50);
    assert_eq!(updated["remaining_percent"], 5.0);
    assert_eq!(updated["added_at"], created["added_at"]);

    let (_, list) = send(
        &harness.app,
        request(Method::GET, "/api/v1/spools", None, Some(TOKEN)),
    )
    .await;
    assert_eq!(list["summary"]["count"], 1);
    assert_eq!(list["summary"]["remaining_total_g"], 50);
    assert_eq!(list["summary"]["nominal_total_g"], 1000);
    assert_eq!(list["summary"]["remaining_percent"], 5.0);

    let (status, body) = send(
        &harness.app,
        request(
            Method::DELETE,
            &format!("/api/v1/spools/{id}"),
            None,
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(body, Value::Null);

    let (status, body) = send(
        &harness.app,
        request(
            Method::GET,
            &format!("/api/v1/spools/{id}"),
            None,
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");

    let (_, list) = send(
        &harness.app,
        request(Method::GET, "/api/v1/spools", None, Some(TOKEN)),
    )
    .await;
    assert_eq!(list["summary"]["count"], 0);
}

#[tokio::test]
async fn identical_spools_stay_separate_through_api() {
    let harness = harness().await;
    let (_, first) = create_spool(&harness.app, SPOOL_BODY).await;
    let (_, second) = create_spool(&harness.app, SPOOL_BODY).await;
    assert_ne!(first["id"], second["id"]);

    let (_, list) = send(
        &harness.app,
        request(Method::GET, "/api/v1/spools", None, Some(TOKEN)),
    )
    .await;
    assert_eq!(list["items"].as_array().map(Vec::len), Some(2));
    assert_eq!(list["summary"]["count"], 2);
}

#[tokio::test]
async fn spool_validation_errors_use_standard_format() {
    let harness = harness().await;

    // Остаток больше номинала.
    let (status, body) = create_spool(
        &harness.app,
        &SPOOL_BODY.replace(
            "\"remaining_weight_g\": 400",
            "\"remaining_weight_g\": 5000",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("remaining_weight_g"),
        "сообщение должно указывать на поле: {body}"
    );

    // Неизвестный тип материала отвергается разбором тела.
    let (status, body) = create_spool(
        &harness.app,
        &SPOOL_BODY.replace("\"material\": \"pla\"", "\"material\": \"pla+\""),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");

    // Неизвестное поле — ошибка, а не тихий no-op.
    let (status, body) = create_spool(
        &harness.app,
        &SPOOL_BODY.replace("\"note\"", "\"weight\": 10, \"note\""),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");

    // Ничего из отклонённого не сохранилось.
    let (_, list) = send(
        &harness.app,
        request(Method::GET, "/api/v1/spools", None, Some(TOKEN)),
    )
    .await;
    assert_eq!(list["summary"]["count"], 0);
}

#[tokio::test]
async fn missing_spool_reports_not_found_on_every_route() {
    let harness = harness().await;

    for (method, body) in [
        (Method::GET, None),
        (Method::PATCH, Some(SPOOL_BODY)),
        (Method::DELETE, None),
    ] {
        let (status, payload) = send(
            &harness.app,
            request(
                method.clone(),
                "/api/v1/spools/unknown-id",
                body,
                Some(TOKEN),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "метод {method}");
        assert_eq!(payload["error"]["code"], "not_found");
    }
}

#[tokio::test]
async fn spool_changes_are_recorded_in_the_event_log() {
    let harness = harness().await;
    let (_, created) = create_spool(&harness.app, SPOOL_BODY).await;
    let id = created["id"].as_str().expect("id").to_owned();
    let _ = send(
        &harness.app,
        request(
            Method::DELETE,
            &format!("/api/v1/spools/{id}"),
            None,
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
    assert_eq!(body["total"], 2);
    assert_eq!(body["items"][0]["kind"], "spool_deleted");
    assert_eq!(body["items"][1]["kind"], "spool_added");
}
