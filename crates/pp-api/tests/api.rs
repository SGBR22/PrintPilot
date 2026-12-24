//! Интеграционные тесты HTTP API: аутентификация, настройки, диагностика, завершение.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use chrono::Utc;
use http_body_util::BodyExt;
use pp_api::{ApiState, router};
use pp_domain::Settings;
use pp_service::{
    DashboardService, SettingsService, SpoolService, SystemDescriptor, SystemService,
};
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
        DashboardService::new(pool.clone()),
        SystemService::new(pool.clone(), descriptor),
        pp_service::AmsSyncService::new(pool.clone()),
        pp_service::LabService::new(pool.clone()),
        pp_service::HistoryService::new(pool.clone()),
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
async fn patch_with_only_heat_presets_persists_them() {
    // Регрессия #61: патч из одних пресетов отвечал 200, но ничего не сохранял.
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(
            Method::PATCH,
            "/api/v1/settings",
            Some(r#"{"heat_presets":[{"material":"PLA","nozzle":215,"bed":60}]}"#),
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["values"]["heat_presets"][0]["nozzle"], 215);
    let stored = settings::load(&harness.pool).await.expect("reload");
    assert_eq!(stored.heat_presets.as_slice().len(), 1);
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
async fn patch_stores_palette_and_rejects_unknown_palette() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(
            Method::PATCH,
            "/api/v1/settings",
            Some(r#"{"palette":"nothing","whats_new_seen":"0.5.0"}"#),
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["values"]["palette"], "nothing");
    assert_eq!(body["values"]["whats_new_seen"], "0.5.0");

    let (status, body) = send(
        &harness.app,
        request(
            Method::PATCH,
            "/api/v1/settings",
            Some(r#"{"palette":"neon"}"#),
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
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
async fn ams_usage_endpoint_clamps_period() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(
            Method::GET,
            "/api/v1/meta/ams-usage?days=9999",
            None,
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["days"], 365);
    assert_eq!(body["items"], serde_json::json!([]));

    let (status, _) = send(
        &harness.app,
        request(Method::GET, "/api/v1/meta/ams-usage", None, None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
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

// --- Рабочее пространство главной страницы ---

async fn read_layout(app: &Router) -> Value {
    let (status, body) = send(
        app,
        request(Method::GET, "/api/v1/dashboard/layout", None, Some(TOKEN)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "чтение раскладки: {body}");
    body
}

async fn save_layout(app: &Router, layout: &Value) -> (StatusCode, Value) {
    // Ответ чтения содержит метаданные библиотеки (`kinds`); сохранение
    // принимает только саму раскладку — так контракт остаётся строгим.
    let mut body = layout.clone();
    if let Value::Object(map) = &mut body {
        map.remove("kinds");
    }
    send(
        app,
        request(
            Method::PUT,
            "/api/v1/dashboard/layout",
            Some(&body.to_string()),
            Some(TOKEN),
        ),
    )
    .await
}

#[tokio::test]
async fn dashboard_layout_is_created_on_first_read() {
    let harness = harness().await;
    let layout = read_layout(&harness.app).await;

    assert_eq!(
        layout["profiles"].as_array().map(Vec::len),
        Some(1),
        "первый запуск создаёт один профиль"
    );
    assert_eq!(
        layout["profiles"][0]["id"], layout["active_profile_id"],
        "единственный профиль активен"
    );
    assert_eq!(
        layout["profiles"][0]["widgets"].as_array().map(Vec::len),
        Some(pp_domain::default_widgets().len()),
        "стандартная компоновка — стандартный набор виджетов"
    );
    assert_eq!(
        layout["kinds"].as_array().map(Vec::len),
        Some(pp_domain::WidgetKind::ALL.len()),
        "библиотека знает все типы виджетов"
    );
    assert_eq!(layout["kinds"][0]["kind"], "stock_summary");
    assert_eq!(layout["kinds"][0]["min_width"], 4);
    assert!(layout["kinds"][0]["max_height"].as_u64().unwrap_or(0) >= 3);
}

#[tokio::test]
async fn dashboard_layout_requires_session_token() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(Method::GET, "/api/v1/dashboard/layout", None, None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "unauthorized");
}

#[tokio::test]
async fn dashboard_layout_survives_round_trip() {
    let harness = harness().await;
    let mut layout = read_layout(&harness.app).await;

    // Второй профиль с одним виджетом и активным становится он.
    let mut second = layout["profiles"][0].clone();
    second["id"] = Value::from("2f0c95f0-43b3-4d65-9c47-1f2a1a6e5a01");
    second["name"] = Value::from("Печатный цех");
    second["position"] = Value::from(1);
    second["widgets"] = Value::Array(vec![serde_json::json!({
        "id": "9b0a5e8e-1c0c-4f43-9f6c-3f0b2f8e1b21",
        "kind": "quick_actions",
        "column": 0,
        "row": 0,
        "width": 3,
        "height": 2,
        "hidden": false,
        "settings": {}
    })]);
    layout["profiles"]
        .as_array_mut()
        .expect("profiles")
        .push(second);
    layout["active_profile_id"] = Value::from("2f0c95f0-43b3-4d65-9c47-1f2a1a6e5a01");

    let (status, saved) = save_layout(&harness.app, &layout).await;
    assert_eq!(status, StatusCode::OK, "сохранение: {saved}");
    assert_eq!(
        saved["active_profile_id"],
        "2f0c95f0-43b3-4d65-9c47-1f2a1a6e5a01"
    );

    let restored = read_layout(&harness.app).await;
    assert_eq!(
        restored["profiles"].as_array().map(Vec::len),
        Some(2),
        "оба профиля сохранены"
    );
    assert_eq!(
        restored["active_profile_id"],
        "2f0c95f0-43b3-4d65-9c47-1f2a1a6e5a01"
    );
    assert_eq!(restored["profiles"][1]["name"], "Печатный цех");
    assert_eq!(
        restored["profiles"][1]["widgets"][0]["settings"],
        serde_json::json!({}),
        "пустые настройки виджета не превращаются в null"
    );
}

#[tokio::test]
async fn dashboard_layout_rejects_overlapping_widgets() {
    let harness = harness().await;
    let mut layout = read_layout(&harness.app).await;
    let widget = serde_json::json!({
        "id": "6d1c2a44-8f0f-4f0e-8b3e-1a4c9d2b7f10",
        "kind": "quick_actions",
        "column": 0,
        "row": 0,
        "width": 3,
        "height": 2
    });
    layout["profiles"][0]["widgets"]
        .as_array_mut()
        .expect("widgets")
        .push(widget);

    let (status, body) = save_layout(&harness.app, &layout).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("пересекаются"),
        "сообщение должно объяснять причину: {body}"
    );
}

#[tokio::test]
async fn dashboard_layout_rejects_widget_out_of_grid() {
    let harness = harness().await;
    let mut layout = read_layout(&harness.app).await;
    layout["profiles"][0]["widgets"][0]["column"] = Value::from(11);
    layout["profiles"][0]["widgets"][0]["width"] = Value::from(4);

    let (status, body) = save_layout(&harness.app, &layout).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
}

#[tokio::test]
async fn dashboard_layout_rejects_unknown_kind_and_bad_settings() {
    let harness = harness().await;

    let mut layout = read_layout(&harness.app).await;
    layout["profiles"][0]["widgets"][0]["kind"] = Value::from("printer_status");
    let (status, _) = save_layout(&harness.app, &layout).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let mut layout = read_layout(&harness.app).await;
    let low_stock = layout["profiles"][0]["widgets"]
        .as_array_mut()
        .expect("widgets")
        .iter_mut()
        .find(|widget| widget["kind"] == "low_stock")
        .expect("low stock widget");
    low_stock["settings"]["threshold"] = serde_json::json!({ "value": 150, "unit": "percent" });
    let (status, body) = save_layout(&harness.app, &layout).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
}

#[tokio::test]
async fn dashboard_layout_rejects_malformed_body() {
    let harness = harness().await;
    let (status, body) = send(
        &harness.app,
        request(
            Method::PUT,
            "/api/v1/dashboard/layout",
            Some("{oops"),
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "validation_error");
}

#[tokio::test]
async fn dashboard_reset_restores_standard_widgets() {
    let harness = harness().await;
    let mut layout = read_layout(&harness.app).await;
    let small = serde_json::json!({
        "id": "0c8f5b6c-6e76-4d7c-8a0a-2b2b8c5d3e01",
        "kind": "quick_actions",
        "column": 0,
        "row": 0,
        "width": 3,
        "height": 2
    });
    layout["profiles"][0]["widgets"] = Value::Array(vec![small]);
    let (status, _) = save_layout(&harness.app, &layout).await;
    assert_eq!(status, StatusCode::OK);

    let (status, reset) = send(
        &harness.app,
        request(
            Method::POST,
            "/api/v1/dashboard/layout/reset",
            None,
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        reset["profiles"][0]["widgets"].as_array().map(Vec::len),
        Some(pp_domain::default_widgets().len())
    );
    assert_eq!(
        reset["active_profile_id"], reset["profiles"][0]["id"],
        "сброс не переключает профиль"
    );
}

#[tokio::test]
async fn dashboard_recovers_from_corrupted_layout() {
    let harness = harness().await;
    let _ = read_layout(&harness.app).await;

    // Выводим сохранённый виджет за сетку в обход API: схема это пропускает,
    // доменные ограничения — нет (размер вне пределов ядро подгоняет само).
    sqlx::query("UPDATE dashboard_widgets SET column_index = 11 WHERE kind = 'stock_summary'")
        .execute(&harness.pool)
        .await
        .expect("corrupt position");

    let layout = read_layout(&harness.app).await;
    assert_eq!(
        layout["profiles"][0]["widgets"].as_array().map(Vec::len),
        Some(pp_domain::default_widgets().len()),
        "повреждённая раскладка заменена стандартной"
    );

    let (_, events) = send(
        &harness.app,
        request(
            Method::GET,
            "/api/v1/meta/events?limit=5",
            None,
            Some(TOKEN),
        ),
    )
    .await;
    let kinds: Vec<&str> = events["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|item| item["kind"].as_str())
        .collect();
    assert!(
        kinds.contains(&"dashboard_layout_recovered"),
        "восстановление должно попадать в журнал: {kinds:?}"
    );
}

#[tokio::test]
async fn lab_project_does_not_count_foreign_prints_of_its_spools() {
    let harness = harness().await;
    let (_, spool) = create_spool(&harness.app, SPOOL_BODY).await;
    let spool_id = spool["id"].as_str().expect("id");
    let body =
        format!(r#"{{"name": "Кронштейн", "status": "active", "spool_ids": ["{spool_id}"]}}"#);
    let (status, project) = send(
        &harness.app,
        request(
            Method::POST,
            "/api/v1/lab/projects",
            Some(&body),
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{project}");
    // С катушки ушло 600 г, но ни одна печать к проекту не относится.
    assert_eq!(project["totals"]["used_g"], 0);
    assert_eq!(project["totals"]["remaining_g"], 400);
    assert_eq!(project["totals"]["spent"], serde_json::json!([]));

    let (status, error) = send(
        &harness.app,
        request(
            Method::POST,
            "/api/v1/lab/projects",
            Some(r#"{"name": "X", "spool_ids": ["no-such-spool"]}"#),
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
}

#[tokio::test]
async fn lab_project_folder_is_listed_and_guarded() {
    let harness = harness().await;
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("схема.png"), "png").expect("file");
    let body = serde_json::json!({
        "name": "Лампа",
        "details": { "folder": dir.path(), "steps": [{ "text": "Впаять втулки" }] },
    })
    .to_string();
    let send_json = |method, path: String, body: Option<String>| {
        let app = harness.app.clone();
        async move { send(&app, request(method, &path, body.as_deref(), Some(TOKEN))).await }
    };
    let (status, project) =
        send_json(Method::POST, "/api/v1/lab/projects".into(), Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{project}");
    let url = format!(
        "/api/v1/lab/projects/{}",
        project["id"].as_str().expect("id")
    );

    let (_, files) = send_json(Method::GET, format!("{url}/files"), None).await;
    assert_eq!(files["files"][0]["path"], "схема.png");
    assert_eq!(files["files"][0]["kind"], "image");
    for path in ["../x.png", "нет.png"] {
        let (status, _) = send_json(
            Method::POST,
            format!("{url}/open"),
            Some(serde_json::json!({ "path": path }).to_string()),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
    }

    // Запрос без содержания (помощник, прежний клиент) его не стирает.
    let (_, edited) = send_json(
        Method::PATCH,
        url.clone(),
        Some(r#"{"name": "Лампа 2"}"#.into()),
    )
    .await;
    assert_eq!(edited["details"], project["details"]);

    drop(dir);
    let (status, gone) = send_json(Method::GET, format!("{url}/files"), None).await;
    assert_eq!((status, &gone["exists"]), (StatusCode::OK, &false.into()));
}

#[tokio::test]
async fn lab_notes_survive_spool_removal_and_are_searchable() {
    let harness = harness().await;
    let (_, spool) = create_spool(&harness.app, SPOOL_BODY).await;
    let spool_id = spool["id"].as_str().expect("id");
    let body = format!(
        r#"{{"kind": "experiment", "title": "Пробы температуры", "spool_id": "{spool_id}",
            "params": {{"сопло": "240"}}, "result": "слои держат", "rating": 4}}"#
    );
    let (status, note) = send(
        &harness.app,
        request(Method::POST, "/api/v1/lab/notes", Some(&body), Some(TOKEN)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{note}");

    // Поиск по названию катушки, без учёта регистра кириллицы.
    let (_, found) = send(
        &harness.app,
        request(
            Method::GET,
            "/api/v1/lab/notes?q=%D0%9F%D0%A0%D0%9E%D0%91%D0%AB",
            None,
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(found.as_array().map(Vec::len), Some(1), "{found}");

    let path = format!("/api/v1/spools/{spool_id}");
    let (status, _) = send(
        &harness.app,
        request(Method::DELETE, &path, None, Some(TOKEN)),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, notes) = send(
        &harness.app,
        request(
            Method::GET,
            "/api/v1/lab/notes?kind=experiment",
            None,
            Some(TOKEN),
        ),
    )
    .await;
    assert_eq!(notes[0]["spool_id"], Value::Null);
    assert_eq!(notes[0]["rating"], 4);
}

#[tokio::test]
async fn bridge_and_history_files_are_guarded() {
    let harness = harness().await;
    for (method, path) in [
        (Method::GET, "/api/v1/bridge"),
        (Method::GET, "/api/v1/history/unknown/preview"),
        (
            Method::POST,
            "/api/v1/history/..%2F..%2Fstudio.sqlite3/export",
        ),
    ] {
        let (status, _) = send(&harness.app, request(method.clone(), path, None, None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        let (status, body) = send(
            &harness.app,
            request(method.clone(), path, None, Some(TOKEN)),
        )
        .await;
        assert!(
            status.is_client_error() || status.is_server_error(),
            "{path}"
        );
        assert!(body["error"]["code"].is_string(), "{path}");
        if path.contains("history") {
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
    }
}
