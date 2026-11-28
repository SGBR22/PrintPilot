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
