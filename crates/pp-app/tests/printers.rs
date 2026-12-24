//! Проверка регистраций через TCP API с временной SQLite и хранилищем секретов в памяти.

use std::{
    any::Any,
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi};

use pp_app::{Core, CoreConfig, bootstrap};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};

type Entries = Arc<Mutex<HashMap<(String, String), Vec<u8>>>>;

#[derive(Clone, Default)]
struct MemoryVault(Entries);

struct MemoryEntry {
    entries: Entries,
    key: (String, String),
}

impl CredentialBuilderApi for MemoryVault {
    fn build(
        &self,
        _: Option<&str>,
        service: &str,
        user: &str,
    ) -> keyring::Result<Box<Credential>> {
        Ok(Box::new(MemoryEntry {
            entries: self.0.clone(),
            key: (service.into(), user.into()),
        }))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl CredentialApi for MemoryEntry {
    fn set_secret(&self, password: &[u8]) -> keyring::Result<()> {
        self.entries
            .lock()
            .expect("vault")
            .insert(self.key.clone(), password.to_vec());
        Ok(())
    }

    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        self.entries
            .lock()
            .expect("vault")
            .get(&self.key)
            .cloned()
            .ok_or(keyring::Error::NoEntry)
    }

    fn delete_credential(&self) -> keyring::Result<()> {
        self.entries
            .lock()
            .expect("vault")
            .remove(&self.key)
            .map(|_| ())
            .ok_or(keyring::Error::NoEntry)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

const ACCESS_CODE: &str = "test-access-code-that-must-not-leak";

fn request(client: &Client, core: &Core, method: Method, path: &str) -> RequestBuilder {
    client
        .request(method, format!("{}/api/v1/printers{path}", core.base_url()))
        .header("x-pp-session", core.session_token())
}

#[tokio::test]
async fn printer_registrations_survive_restart_without_disclosing_secrets() {
    let vault = MemoryVault::default();
    keyring::set_default_credential_builder(Box::new(vault.clone()));
    let dir = tempfile::tempdir().expect("isolated profile");
    let config = CoreConfig::default()
        .data_dir(dir.path())
        .log_filter("error");
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("client");
    let core = bootstrap(config.clone()).await.expect("core");
    let input = json!({
        "name": "Workshop", "serial": "01PTEST001", "model": "P1S",
        "connection": { "type": "local", "address": "127.0.0.1" },
        "access_code": ACCESS_CODE, "tls_pin": "a".repeat(64)
    });
    let created = request(&client, &core, Method::POST, "")
        .json(&input)
        .send()
        .await
        .expect("create");
    assert_eq!(created.status(), StatusCode::OK);
    let body = created.text().await.expect("created body");
    assert!(!body.contains(ACCESS_CODE));
    assert!(!body.contains("secret_ref"));
    let value: Value = serde_json::from_str(&body).expect("printer");
    let id = value["id"].as_str().expect("id");
    let duplicate = request(&client, &core, Method::POST, "")
        .json(&input)
        .send()
        .await
        .expect("duplicate");
    assert_eq!(duplicate.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Опечатка в имени поля — ошибка, а не тихо проигнорированное значение.
    let mut unknown = input.as_object().expect("input object").clone();
    unknown.insert("accesscode".into(), json!("typo"));
    let response = request(&client, &core, Method::POST, "")
        .json(&Value::Object(unknown))
        .send()
        .await
        .expect("unknown field");
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let second = json!({
        "name": "Second", "serial": "01PTEST002", "model": "P1S",
        "connection": { "type": "local", "address": "127.0.0.1" },
        "access_code": ACCESS_CODE, "tls_pin": "a".repeat(64)
    });
    assert_eq!(
        request(&client, &core, Method::POST, "")
            .json(&second)
            .send()
            .await
            .expect("second")
            .status(),
        StatusCode::OK
    );

    let mut stream = request(&client, &core, Method::GET, "/events")
        .send()
        .await
        .expect("stream");
    let event = stream.chunk().await.expect("chunk").expect("snapshot");
    let event = std::str::from_utf8(&event).expect("utf8");
    assert!(event.contains(id));
    assert!(!event.contains(ACCESS_CODE));
    drop(stream);
    let db = core.info().paths.db_path.clone();
    let logs = core.info().paths.log_dir.clone();
    core.shutdown().await.expect("shutdown both jobs");
    assert!(
        !std::fs::read(db)
            .expect("db")
            .windows(ACCESS_CODE.len())
            .any(|bytes| bytes == ACCESS_CODE.as_bytes())
    );

    let core = bootstrap(config).await.expect("restart");
    let rows: Vec<Value> = request(&client, &core, Method::GET, "")
        .send()
        .await
        .expect("list")
        .json()
        .await
        .expect("rows");
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .any(|row| row["printer"]["id"] == id && row["stale"] == true)
    );
    assert_eq!(vault.0.lock().expect("vault").len(), 2);

    let mut edited = input;
    edited["name"] = json!("Renamed");
    edited.as_object_mut().expect("input").remove("tls_pin");
    edited.as_object_mut().expect("input").remove("access_code");
    let path = format!("/{id}");
    let response = request(&client, &core, Method::PATCH, &path)
        .json(&edited)
        .send()
        .await
        .expect("patch");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.expect("edited")["name"],
        "Renamed"
    );

    let response = request(&client, &core, Method::DELETE, &path)
        .send()
        .await
        .expect("delete");
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let rows: Vec<Value> = request(&client, &core, Method::GET, "")
        .send()
        .await
        .expect("list")
        .json()
        .await
        .expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["printer"]["serial"], "01PTEST002");
    assert_eq!(vault.0.lock().expect("vault").len(), 1);
    core.shutdown().await.expect("shutdown");
    for file in std::fs::read_dir(logs).expect("logs") {
        let data = std::fs::read_to_string(file.expect("log entry").path()).expect("log data");
        assert!(!data.contains(ACCESS_CODE));
    }
}

#[tokio::test]
async fn workspace_and_commands_are_validated_at_the_boundary() {
    // Хранилище секретов здесь не нужно: Klipper-принтер создаётся без API key.
    // Глобальный keyring-билдер не трогаем, чтобы не мешать соседнему тесту.
    let dir = tempfile::tempdir().expect("isolated profile");
    let config = CoreConfig::default()
        .data_dir(dir.path())
        .log_filter("error");
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("client");
    let core = bootstrap(config).await.expect("core");

    // Пустой профиль получает раскладку по умолчанию, а не ошибку.
    let default: Value = request(&client, &core, Method::GET, "/workspace")
        .send()
        .await
        .expect("workspace")
        .json()
        .await
        .expect("default workspace");
    let widgets = default["widgets"].as_array().expect("widgets");
    assert_eq!(
        widgets.len(),
        pp_domain::printer_workspace::PrinterWidgetKind::ALL.len()
    );
    assert_eq!(
        default["version"],
        pp_domain::printer_workspace::PRINTER_WORKSPACE_VERSION
    );
    assert!(widgets.iter().any(|widget| widget["kind"] == "fans"));
    assert!(widgets.iter().any(|widget| widget["kind"] == "lights"));

    // Пересечение виджетов не проходит валидацию на границе API.
    let invalid = json!({"widgets": [
        {"id": "a", "kind": "job", "column": 0, "row": 0, "width": 6, "height": 3},
        {"id": "b", "kind": "chart", "column": 2, "row": 1, "width": 6, "height": 3}
    ]});
    assert_eq!(
        request(&client, &core, Method::PUT, "/workspace")
            .json(&invalid)
            .send()
            .await
            .expect("invalid workspace")
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let custom = json!({"version": pp_domain::printer_workspace::PRINTER_WORKSPACE_VERSION, "widgets": [
        {"id": "a", "kind": "job", "column": 0, "row": 0, "width": 6, "height": 3},
        {"id": "b", "kind": "camera", "column": 6, "row": 0, "width": 6, "height": 4}
    ]});
    assert_eq!(
        request(&client, &core, Method::PUT, "/workspace")
            .json(&custom)
            .send()
            .await
            .expect("save workspace")
            .status(),
        StatusCode::OK
    );
    let stored: Value = request(&client, &core, Method::GET, "/workspace")
        .send()
        .await
        .expect("read workspace")
        .json()
        .await
        .expect("stored workspace");
    let stored_widgets = stored["widgets"].as_array().expect("widgets");
    assert_eq!(stored_widgets.len(), 2);
    assert_eq!(stored_widgets[1]["kind"], "camera");
    assert_eq!(stored_widgets[1]["column"], 6);
    let reset: Value = request(&client, &core, Method::POST, "/workspace/reset")
        .send()
        .await
        .expect("reset workspace")
        .json()
        .await
        .expect("reset body");
    assert_eq!(
        reset["widgets"].as_array().expect("widgets").len(),
        pp_domain::printer_workspace::PrinterWidgetKind::ALL.len()
    );

    // Компоновка прошлой версии дополняется вентиляторами и подсветкой.
    let legacy = json!({"version": 1, "widgets": [
        {"id": "a", "kind": "job", "column": 0, "row": 0, "width": 7, "height": 3},
        {"id": "b", "kind": "controls", "column": 7, "row": 0, "width": 5, "height": 6}
    ]});
    assert_eq!(
        request(&client, &core, Method::PUT, "/workspace")
            .json(&legacy)
            .send()
            .await
            .expect("save legacy")
            .status(),
        StatusCode::OK
    );
    let upgraded: Value = request(&client, &core, Method::GET, "/workspace")
        .send()
        .await
        .expect("upgraded workspace")
        .json()
        .await
        .expect("upgraded body");
    assert_eq!(
        upgraded["version"],
        pp_domain::printer_workspace::PRINTER_WORKSPACE_VERSION
    );
    let kinds: Vec<_> = upgraded["widgets"]
        .as_array()
        .expect("widgets")
        .iter()
        .filter_map(|widget| widget["kind"].as_str())
        .collect();
    assert_eq!(kinds.len(), 5);
    assert!(kinds.contains(&"presets"));
    assert!(kinds.contains(&"fans"));
    assert!(kinds.contains(&"lights"));

    // Klipper-принтер без учётных данных: только IP и порт.
    let klipper = json!({
        "name": "Voron", "serial": "", "model": "Klipper",
        "connection": { "type": "local", "address": "127.0.0.1", "protocol": "klipper", "port": 7125 }
    });
    let created = request(&client, &core, Method::POST, "")
        .json(&klipper)
        .send()
        .await
        .expect("create klipper");
    assert_eq!(created.status(), StatusCode::OK);
    let printer: Value = created.json().await.expect("printer");
    let id = printer["id"].as_str().expect("id").to_owned();
    let serial = printer["serial"].as_str().expect("serial");
    assert!(serial.starts_with("KLIPPER"));

    let command = format!("/{id}/command");
    assert_eq!(
        request(&client, &core, Method::POST, &command)
            .json(&json!({"command": "set_speed", "percent": 0}))
            .send()
            .await
            .expect("bad command")
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        request(&client, &core, Method::POST, "/missing/command")
            .json(&json!({"command": "pause"}))
            .send()
            .await
            .expect("unknown printer")
            .status(),
        StatusCode::NOT_FOUND
    );

    // Неизвестный вентилятор или узел подсветки не должны дойти до принтера.
    for payload in [
        json!({"command": "set_fan_speed", "fan": "invented", "percent": 10}),
        json!({"command": "set_light", "node": "invented", "on": true}),
    ] {
        assert_eq!(
            request(&client, &core, Method::POST, &command)
                .json(&payload)
                .send()
                .await
                .expect("unknown target")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    // Сертификат камеры Klipper не поддерживает, отпечаток проверяется.
    assert_eq!(
        request(
            &client,
            &core,
            Method::GET,
            &format!("/{id}/camera/certificate")
        )
        .send()
        .await
        .expect("camera certificate")
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        request(&client, &core, Method::POST, &format!("/{id}/camera/trust"))
            .json(&json!({"fingerprint": "bad"}))
            .send()
            .await
            .expect("bad fingerprint")
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    core.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn klipper_is_identified_by_address_and_port() {
    let dir = tempfile::tempdir().expect("isolated profile");
    let config = CoreConfig::default()
        .data_dir(dir.path())
        .log_filter("error");
    let core = bootstrap(config).await.expect("core");
    let client = Client::new();
    let input = |port: Value, serial: &str| {
        json!({
            "name": "Klipper", "serial": serial,
            "connection": {
                "type": "local", "address": "127.0.0.1", "protocol": "klipper", "port": port
            }
        })
    };
    let send = async |method: Method, path: &str, body: Value| {
        request(&client, &core, method, path)
            .json(&body)
            .send()
            .await
            .expect("response")
    };
    // Номер, который старая версия составила из адреса.
    let old = send(Method::POST, "", input(Value::Null, "KLIPPER127001")).await;
    assert_eq!(old.status(), StatusCode::OK);
    let same = send(Method::POST, "", input(json!(7125), "")).await;
    assert_eq!(same.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let second = send(Method::POST, "", input(json!(7126), "")).await;
    assert_eq!(second.status(), StatusCode::OK);
    let second: Value = second.json().await.expect("printer");
    // Правка без номера сохраняет выданный.
    let path = format!("/{}", second["id"].as_str().expect("id"));
    let moved = send(Method::PATCH, &path, input(json!(7127), "")).await;
    assert_eq!(moved.status(), StatusCode::OK);
    let moved: Value = moved.json().await.expect("printer");
    assert_eq!(moved["serial"], second["serial"]);
    core.shutdown().await.expect("shutdown");
}
