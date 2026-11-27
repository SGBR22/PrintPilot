//! Интеграционные тесты жизненного цикла: реальный HTTP, реальная база,
//! перезапуск и корректная остановка.

use std::time::Duration;

use pp_app::{CoreConfig, bootstrap};
use serde_json::Value;

const SESSION_HEADER: &str = "x-pp-session";

async fn get(client: &reqwest::Client, url: &str, token: Option<&str>) -> reqwest::Response {
    let mut request = client.get(url);
    if let Some(token) = token {
        request = request.header(SESSION_HEADER, token);
    }
    request.send().await.expect("GET request")
}

fn config(dir: &std::path::Path) -> CoreConfig {
    CoreConfig::default()
        .desktop(true)
        .log_filter("error")
        .data_dir(dir)
}

#[tokio::test]
async fn core_serves_api_persists_settings_and_stops_cleanly() {
    let dir = tempfile::tempdir().expect("temp dir");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("client");

    let core = bootstrap(config(dir.path())).await.expect("bootstrap");
    let base_url = core.base_url().to_owned();
    let token = core.session_token().to_owned();
    let db_path = core.info().paths.db_path.clone();

    // 1. Ядро отвечает по реальному TCP.
    let health = get(
        &client,
        &format!("{base_url}/api/v1/meta/health"),
        Some(&token),
    )
    .await
    .json::<Value>()
    .await
    .expect("health json");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["db"]["journal_mode"], "wal");
    assert!(health["db"]["migrations_applied"].as_i64().unwrap_or(0) >= 1);

    // 2. Токен обязателен.
    let unauthorized = get(&client, &format!("{base_url}/api/v1/meta/health"), None).await;
    assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 3. Настройки меняются и попадают в БД.
    let patched = client
        .patch(format!("{base_url}/api/v1/settings"))
        .header(SESSION_HEADER, &token)
        .json(&serde_json::json!({ "theme": "dark", "locale": "en" }))
        .send()
        .await
        .expect("patch");
    assert_eq!(patched.status(), reqwest::StatusCode::OK);
    let body = patched.json::<Value>().await.expect("patch json");
    assert_eq!(body["values"]["theme"], "dark");

    // 4. Завершение через API поднимает сигнал и ядро останавливается.
    let shutdown = client
        .post(format!("{base_url}/api/v1/app/shutdown"))
        .header(SESSION_HEADER, &token)
        .send()
        .await
        .expect("shutdown");
    assert_eq!(shutdown.status(), reqwest::StatusCode::OK);
    tokio::time::timeout(Duration::from_secs(5), core.wait_for_shutdown())
        .await
        .expect("shutdown signal within timeout");
    core.shutdown().await.expect("clean shutdown");

    assert!(db_path.is_file(), "файл БД создан");

    // 5. Перезапуск на том же каталоге: значения сохранились, миграции не применяются заново.
    let core = bootstrap(config(dir.path())).await.expect("rebootstrap");
    let base_url = core.base_url().to_owned();
    let token = core.session_token().to_owned();

    let settings = get(
        &client,
        &format!("{base_url}/api/v1/settings"),
        Some(&token),
    )
    .await
    .json::<Value>()
    .await
    .expect("settings json");
    assert_eq!(
        settings["values"]["theme"], "dark",
        "значение пережило перезапуск"
    );
    assert_eq!(settings["values"]["locale"], "en");

    let health = get(
        &client,
        &format!("{base_url}/api/v1/meta/health"),
        Some(&token),
    )
    .await
    .json::<Value>()
    .await
    .expect("health json");
    assert!(
        health["db"]["events"].as_i64().unwrap_or(0) >= 3,
        "в журнале есть события старта, настроек и остановки: {health}"
    );

    core.shutdown().await.expect("second shutdown");
}

#[tokio::test]
async fn bootstrap_file_exposes_endpoint_for_automation() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("runtime").join("bootstrap.json");

    let core = bootstrap(config(dir.path()).bootstrap_file(&file))
        .await
        .expect("bootstrap");

    let raw = std::fs::read_to_string(&file).expect("bootstrap file exists");
    let parsed: Value = serde_json::from_str(&raw).expect("valid json");

    assert_eq!(parsed["base_url"], core.base_url());
    assert_eq!(parsed["session_token"], core.session_token());
    assert_eq!(parsed["is_desktop"], true);
    assert!(parsed["pid"].as_u64().unwrap_or_default() > 0);

    core.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn core_exposes_desktop_mode_and_diagnostics() {
    let dir = tempfile::tempdir().expect("temp dir");
    let core = bootstrap(config(dir.path())).await.expect("bootstrap");
    let info = core.info().clone();

    assert!(info.is_desktop);
    assert_eq!(info.base_url, format!("http://{}", info.addr));
    assert_eq!(info.session_token.len(), 64);
    assert!(info.paths.db_path.starts_with(dir.path()));
    assert_eq!(info.paths.db_path.file_name().unwrap(), "studio.sqlite3");
    assert_ne!(
        info.paths.db_path,
        dir.path().join("print_pilot.db"),
        "старая база не используется"
    );

    let client = reqwest::Client::new();
    let system = get(
        &client,
        &format!("{}/api/v1/meta/system", info.base_url),
        Some(&info.session_token),
    )
    .await
    .json::<Value>()
    .await
    .expect("system json");

    assert_eq!(system["is_desktop"], true);
    assert_eq!(system["db_path"], info.paths.db_path_display());

    core.shutdown().await.expect("shutdown");
}
