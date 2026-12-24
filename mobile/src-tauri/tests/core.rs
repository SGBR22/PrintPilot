//! Телефон против настоящего ядра: сопряжение, запросы, потоки, отзыв доступа.
//! Сеть — петля этого компьютера, база и хранилище ключей — временные.

use std::any::Any;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi};
use pp_app::{bootstrap, Core, CoreConfig};
use printpilot_mobile_lib::link::{self, Host, Invite, Link, LinkError};
use serde_json::{json, Value};

const HOME: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

type Entries = Arc<Mutex<HashMap<(String, String), Vec<u8>>>>;

/// Хранилище в памяти: тест не трогает учётные данные Windows.
#[derive(Clone, Default)]
struct MemoryVault(Entries);

struct MemoryEntry(Entries, (String, String));

impl CredentialBuilderApi for MemoryVault {
    fn build(
        &self,
        _: Option<&str>,
        service: &str,
        user: &str,
    ) -> keyring::Result<Box<Credential>> {
        Ok(Box::new(MemoryEntry(
            self.0.clone(),
            (service.into(), user.into()),
        )))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl CredentialApi for MemoryEntry {
    fn set_secret(&self, secret: &[u8]) -> keyring::Result<()> {
        self.0
            .lock()
            .expect("vault")
            .insert(self.1.clone(), secret.to_vec());
        Ok(())
    }

    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        let entries = self.0.lock().expect("vault");
        entries.get(&self.1).cloned().ok_or(keyring::Error::NoEntry)
    }

    fn delete_credential(&self) -> keyring::Result<()> {
        let removed = self.0.lock().expect("vault").remove(&self.1);
        removed.map(|_| ()).ok_or(keyring::Error::NoEntry)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Запрос окна программы к своему внутреннему API.
async fn desktop(core: &Core, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let mut request = reqwest::Client::new()
        .request(
            method.parse().expect("method"),
            format!("{}/api/v1{path}", core.base_url()),
        )
        .header("x-pp-session", core.session_token());
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.expect("desktop request");
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

async fn eventually(core: &Core, mut ready: impl FnMut(&Value) -> bool) -> Value {
    for _ in 0..100 {
        let (_, view) = desktop(core, "GET", "/mobile", None).await;
        if ready(&view) {
            return view;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("состояние не наступило");
}

async fn send(link: &Link, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let bytes = body.map(|body| ("application/json", body.to_string().into_bytes()));
    let reply = link.send(method, path, bytes).await.expect("phone request");
    (
        reply.status,
        serde_json::from_slice(&reply.body).unwrap_or(Value::Null),
    )
}

async fn invite(core: &Core) -> Invite {
    let (status, view) = desktop(core, "POST", "/mobile/invite", None).await;
    assert_eq!(status, 200);
    assert!(view["qr_path"].as_str().expect("qr").starts_with('M'));
    let mut invite = Invite::parse(view["link"].as_str().expect("link")).expect("invite");
    invite.addresses = vec![HOME];
    invite
}

async fn pair(core: &Core, name: &str, accept: bool) -> Result<(Host, String), LinkError> {
    let invite = invite(core).await;
    let phone = link::pair(&invite, name);
    let owner = async {
        let view = eventually(core, |view| {
            view["pending"]
                .as_array()
                .is_some_and(|list| !list.is_empty())
        })
        .await;
        let id = view["pending"][0]["id"].as_str().expect("id").to_owned();
        desktop(
            core,
            "POST",
            &format!("/mobile/pending/{id}"),
            Some(json!({ "accept": accept })),
        )
        .await;
    };
    tokio::join!(phone, owner).0
}

fn spool(name: &str) -> Value {
    json!({
        "manufacturer": "Bambu Lab", "name": name, "material": "pla", "color_hex": "#ff8a00",
        "nominal_weight_g": 1000, "remaining_weight_g": 900
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_works_with_a_real_core() {
    keyring::set_default_credential_builder(Box::new(MemoryVault::default()));
    let dir = tempfile::tempdir().expect("profile");
    let config = CoreConfig::default()
        .data_dir(dir.path())
        .log_filter("error");
    let core = bootstrap(config.clone()).await.expect("core");
    let port = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|socket| socket.local_addr())
        .expect("free port")
        .port();

    // По умолчанию доступ закрыт и порт не открыт.
    let (_, view) = desktop(&core, "GET", "/mobile", None).await;
    assert_eq!(view["enabled"], false);
    assert_eq!(view["status"], "off");
    assert!(std::net::TcpStream::connect((HOME, port)).is_err());

    desktop(
        &core,
        "PUT",
        "/mobile",
        Some(json!({ "enabled": true, "port": port })),
    )
    .await;
    let view = eventually(&core, |view| view["status"] == "running").await;
    let pin = view["fingerprint"]
        .as_str()
        .expect("fingerprint")
        .to_owned();

    // Отпечаток для сверки на двух экранах тот же, что у программы.
    assert_eq!(link::peek(HOME, port).await.expect("peek"), pin);
    // Поиск в сети отвечает только на свой отпечаток.
    assert_eq!(
        link::discover(&pin, port, Ipv4Addr::LOCALHOST).await,
        vec![HOME]
    );
    assert!(link::discover(&"0".repeat(64), port, Ipv4Addr::LOCALHOST)
        .await
        .is_empty());

    // Чужой сертификат отклоняется до отправки кода.
    let mut forged = invite(&core).await;
    forged.fingerprint = "0".repeat(64);
    assert!(matches!(
        link::pair(&forged, "Телефон").await,
        Err(LinkError::Certificate)
    ));
    // Неверный код и отказ пользователя доступа не дают.
    let mut wrong = invite(&core).await;
    wrong.code = "WRONG234".into();
    let refused = link::pair(&wrong, "Телефон").await.expect_err("wrong code");
    assert_eq!(refused.code(), "mobile_code");
    let refused = pair(&core, "Чужой", false).await.expect_err("declined");
    assert_eq!(refused.code(), "mobile_declined");

    let (host, token) = pair(&core, "Pixel 8", true).await.expect("paired");
    assert_eq!(host.fingerprint, pin);
    let phone = Link::new(host.clone(), token.clone()).expect("link");
    phone.connect().await.expect("connect");

    // Токен телефона не подходит окну программы, и наоборот.
    let stranger = Link::new(host.clone(), core.session_token().to_owned()).expect("link");
    assert_eq!(send(&stranger, "GET", "/spools", None).await.0, 401);

    // Повтор создания с тем же номером не заводит вторую катушку.
    let id = "6f0d2c5e-8a51-4c0b-9d0e-2f1f0c6b7a11";
    for _ in 0..2 {
        let headers = [("x-pp-id", id)];
        let reply = phone
            .send_with(
                "POST",
                "/spools",
                Some(("application/json", spool("PLA").to_string().into_bytes())),
                &headers,
            )
            .await
            .expect("create");
        assert_eq!(reply.status, 201);
    }
    let (_, list) = desktop(&core, "GET", "/spools", None).await;
    assert_eq!(list["items"].as_array().expect("items").len(), 1);
    let opened = list["items"][0]["updated_at"]
        .as_str()
        .expect("version")
        .to_owned();

    // Компьютер изменил катушку — правка телефона по старой версии отклонена.
    tokio::time::sleep(Duration::from_millis(5)).await;
    let path = format!("/spools/{id}");
    assert_eq!(
        desktop(&core, "PATCH", &path, Some(spool("С компьютера")))
            .await
            .0,
        200
    );
    let stale = phone
        .send_with(
            "PATCH",
            &path,
            Some((
                "application/json",
                spool("С телефона").to_string().into_bytes(),
            )),
            &[("x-pp-base", opened.as_str())],
        )
        .await
        .expect("patch");
    assert_eq!(stale.status, 409);
    assert_eq!(
        desktop(&core, "GET", &path, None).await.1["name"],
        "С компьютера"
    );

    // Общие настройки доступны, вид компьютера — нет.
    let presets = json!({ "heat_presets": [{ "material": "PLA", "nozzle": 210, "bed": 60 }] });
    assert_eq!(
        send(&phone, "PATCH", "/settings", Some(presets)).await.0,
        200
    );
    let theme = json!({ "theme": "dark" });
    assert_eq!(send(&phone, "PATCH", "/settings", Some(theme)).await.0, 422);

    // Действия на экране и диске компьютера закрыты.
    for (method, path) in [
        ("POST", "/app/shutdown"),
        ("GET", "/mobile"),
        ("POST", "/mobile/invite"),
        ("PUT", "/printers/workspace"),
        ("PUT", "/dashboard/layout"),
        ("POST", "/history/any/export"),
        ("POST", "/lab/projects/any/open"),
        ("POST", "/assistant/search"),
    ] {
        assert_eq!(
            send(&phone, method, path, Some(json!({}))).await.0,
            404,
            "{path}"
        );
    }
    let project = |folder: &str| {
        json!({
            "name": "Лампа", "status": "idea", "description": "",
            "details": { "folder": folder }
        })
    };
    let (status, _) = send(&phone, "POST", "/lab/projects", Some(project("C:\\"))).await;
    assert_eq!(status, 422, "телефон не выбирает папку");
    let (status, created) =
        desktop(&core, "POST", "/lab/projects", Some(project("C:\\Lamp"))).await;
    assert_eq!(status, 201, "{created}");
    let path = format!("/lab/projects/{}", created["id"].as_str().expect("id"));
    assert_eq!(
        send(&phone, "PATCH", &path, Some(project("C:\\"))).await.0,
        422
    );
    assert_eq!(
        send(&phone, "PATCH", &path, Some(project("C:\\Lamp")))
            .await
            .0,
        200
    );

    // Поток: сначала текущее состояние, затем правка компьютера.
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let watcher = {
        let phone = phone.clone();
        tokio::spawn(async move {
            phone
                .stream("/changes", |text| events.send(text).is_ok())
                .await
        })
    };
    let within = Duration::from_secs(3);
    let first = tokio::time::timeout(within, received.recv())
        .await
        .expect("first")
        .expect("text");
    assert!(first.contains("epoch"));
    let started = std::time::Instant::now();
    desktop(&core, "POST", "/spools", Some(spool("Вторая"))).await;
    let next = tokio::time::timeout(within, received.recv())
        .await
        .expect("next")
        .expect("text");
    assert!(next.contains("spools"));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "изменение видно за секунду"
    );

    // Перезапуск программы: сертификат и токен прежние, телефон возвращается сам.
    drop(received);
    watcher.abort();
    core.shutdown().await.expect("shutdown");
    let core = bootstrap(config).await.expect("restart");
    eventually(&core, |view| view["status"] == "running").await;
    let mut reached = phone.connect().await;
    for _ in 0..20 {
        if reached.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        reached = phone.connect().await;
    }
    reached.expect("reconnect");
    assert_eq!(send(&phone, "GET", "/spools", None).await.0, 200);

    // Отзыв рвёт открытый поток и закрывает вход.
    let (opened, mut open) = tokio::sync::mpsc::unbounded_channel();
    let watcher = {
        let phone = phone.clone();
        tokio::spawn(async move {
            phone
                .stream("/changes", |text| opened.send(text).is_ok())
                .await
        })
    };
    open.recv().await.expect("stream is open");
    let (_, view) = desktop(&core, "GET", "/mobile", None).await;
    assert!(
        !view.to_string().contains(&token),
        "токен не покидает телефон"
    );
    let device = view["devices"][0]["id"]
        .as_str()
        .expect("device")
        .to_owned();
    desktop(&core, "DELETE", &format!("/mobile/devices/{device}"), None).await;
    let ended = tokio::time::timeout(within, watcher)
        .await
        .expect("stream is cut");
    assert!(ended.expect("task").is_err());
    phone.connect().await.expect("computer is still there");
    assert_eq!(send(&phone, "GET", "/spools", None).await.0, 401);

    // Выключение закрывает порт.
    desktop(
        &core,
        "PUT",
        "/mobile",
        Some(json!({ "enabled": false, "port": port })),
    )
    .await;
    eventually(&core, |view| view["status"] == "off").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(matches!(phone.connect().await, Err(LinkError::Unreachable)));
    core.shutdown().await.expect("shutdown");
}
