//! Мобильная оболочка: хранит подключение к компьютеру и передаёт интерфейсу
//! запросы и потоки ядра. Данных мастерской на телефоне нет.

pub mod link;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use base64::Engine as _;
use link::{Hello, Host, Invite, Link, LinkError};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{Manager, State};
use tokio_util::sync::CancellationToken;

mod native;
mod watch;

const HOST_FILE: &str = "host.json";

/// Состояние оболочки.
#[derive(Debug, Default)]
struct Shell {
    link: Mutex<Option<Link>>,
    /// Идущие запросы и потоки по номеру от интерфейса.
    running: Mutex<HashMap<u32, CancellationToken>>,
    /// Наблюдение за печатью для уведомлений.
    watch: Mutex<Option<CancellationToken>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    host: Host,
    /// Токен, зашифрованный ключом Android Keystore.
    sealed: String,
}

impl Shell {
    fn link(&self) -> Result<Link, LinkError> {
        lock(&self.link).clone().ok_or(LinkError::NotPaired)
    }

    /// Выполняет работу, которую интерфейс может отменить по номеру.
    async fn cancellable<T>(
        &self,
        id: u32,
        work: impl std::future::Future<Output = Result<T, LinkError>>,
    ) -> Result<T, LinkError> {
        let stop = CancellationToken::new();
        lock(&self.running).insert(id, stop.clone());
        let result = tokio::select! {
            () = stop.cancelled() => Err(LinkError::Unreachable),
            result = work => result,
        };
        lock(&self.running).remove(&id);
        result
    }

    fn stop_everything(&self) {
        for (_, stop) in lock(&self.running).drain() {
            stop.cancel();
        }
        if let Some(stop) = lock(&self.watch).take() {
            stop.cancel();
        }
    }
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn device(error: impl std::fmt::Display) -> LinkError {
    LinkError::Device(error.to_string())
}

fn host_file(app: &tauri::AppHandle) -> Result<PathBuf, LinkError> {
    let dir = app.path().app_data_dir().map_err(device)?;
    std::fs::create_dir_all(&dir).map_err(device)?;
    Ok(dir.join(HOST_FILE))
}

/// Ответ ядра для интерфейса; двоичные данные идут через схему `core`.
#[derive(Debug, Serialize)]
struct TextReply {
    status: u16,
    body: String,
}

/// Состояние связи.
#[derive(Debug, Serialize)]
struct Connected {
    address: String,
    hello: Hello,
    ping_ms: u64,
}

/// Подключённый компьютер или `null`. Первый вызов расшифровывает токен.
#[tauri::command(async)]
fn paired_host(app: tauri::AppHandle, shell: State<'_, Shell>) -> Option<Host> {
    let known = lock(&shell.link).clone();
    let link = known.or_else(|| restore(&app))?;
    let host = link.host().clone();
    *lock(&shell.link) = Some(link);
    Some(host)
}

/// Подключение по QR-коду.
#[tauri::command]
async fn pair(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    invite: String,
    device_name: String,
) -> Result<Host, LinkError> {
    let invite = Invite::parse(&invite)?;
    let (host, token) = link::pair(&invite, &device_name).await?;
    let saved = Saved {
        host: host.clone(),
        sealed: native::seal(&app, &token).map_err(device)?,
    };
    std::fs::write(
        host_file(&app)?,
        serde_json::to_vec(&saved).map_err(device)?,
    )
    .map_err(device)?;
    *lock(&shell.link) = Some(Link::new(host.clone(), token)?);
    Ok(host)
}

/// Отпечаток компьютера по адресу — для подключения без камеры.
#[tauri::command]
async fn peek(address: std::net::IpAddr, port: u16) -> Result<String, LinkError> {
    link::peek(address, port).await
}

/// Забывает компьютер.
#[tauri::command]
fn forget(app: tauri::AppHandle, shell: State<'_, Shell>) -> Result<(), LinkError> {
    shell.stop_everything();
    *lock(&shell.link) = None;
    match std::fs::remove_file(host_file(&app)?) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(device(error)),
        _ => Ok(()),
    }
}

/// Находит компьютер и меряет задержку.
#[tauri::command]
async fn connect(shell: State<'_, Shell>) -> Result<Connected, LinkError> {
    let link = shell.link()?;
    let started = std::time::Instant::now();
    let (address, hello) = link.connect().await?;
    Ok(Connected {
        address: address.to_string(),
        hello,
        ping_ms: started.elapsed().as_millis().try_into().unwrap_or(u64::MAX),
    })
}

/// Запрос к ядру с текстовым ответом.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn core_request(
    shell: State<'_, Shell>,
    request: u32,
    method: String,
    path: String,
    body: Option<String>,
    audio: Option<String>,
    base: Option<String>,
    id: Option<String>,
) -> Result<TextReply, LinkError> {
    let link = shell.link()?;
    let audio = audio
        .map(|text| base64::engine::general_purpose::STANDARD.decode(text))
        .transpose()
        .map_err(device)?;
    let body = match (body, audio) {
        (_, Some(bytes)) => Some(("audio/wav", bytes)),
        (Some(text), None) => Some(("application/json", text.into_bytes())),
        (None, None) => None,
    };
    let headers: Vec<(&str, &str)> = [("x-pp-base", &base), ("x-pp-id", &id)]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value.as_deref()?)))
        .collect();
    let reply = shell
        .cancellable(request, link.send_with(&method, &path, body, &headers))
        .await?;
    Ok(TextReply {
        status: reply.status,
        body: String::from_utf8_lossy(&reply.body).into_owned(),
    })
}

/// Открывает поток событий ядра; возвращается, когда он оборвался.
#[tauri::command]
async fn core_stream(
    shell: State<'_, Shell>,
    request: u32,
    path: String,
    channel: Channel<String>,
) -> Result<(), LinkError> {
    let link = shell.link()?;
    shell
        .cancellable(
            request,
            link.stream(&path, |text| channel.send(text).is_ok()),
        )
        .await
}

/// Отменяет запрос или закрывает поток.
#[tauri::command]
fn core_cancel(shell: State<'_, Shell>, request: u32) {
    if let Some(stop) = lock(&shell.running).remove(&request) {
        stop.cancel();
    }
}

/// Системный отклик вибрацией: `tick`, `confirm`, `reject`, `hold`.
#[tauri::command(async)]
fn haptic(app: tauri::AppHandle, kind: &str) -> Result<(), LinkError> {
    native::run(&app, "haptic", serde_json::json!({ "text": kind })).map_err(device)
}

/// Не гасить экран, пока открыт экран принтера.
#[tauri::command(async)]
fn keep_awake(app: tauri::AppHandle, on: bool) -> Result<(), LinkError> {
    native::run(&app, "keepAwake", serde_json::json!({ "on": on })).map_err(device)
}

/// Нагрузка приложения и состояние батареи, JSON.
#[tauri::command(async)]
fn load(app: tauri::AppHandle) -> Result<String, LinkError> {
    native::call(&app, "load", "").map_err(device)
}

/// Отступы от системных полос и клавиатуры.
#[tauri::command(async)]
fn insets(app: tauri::AppHandle) -> Result<String, LinkError> {
    native::call(&app, "insets", "").map_err(device)
}

/// Значки системных полос: тёмные на светлой теме.
#[tauri::command(async)]
fn paint_bars(app: tauri::AppHandle, light: bool) -> Result<(), LinkError> {
    native::run(&app, "paintBars", serde_json::json!({ "on": light })).map_err(device)
}

/// Сворачивает приложение.
#[tauri::command(async)]
fn to_background(app: tauri::AppHandle) -> Result<(), LinkError> {
    native::run(&app, "toBackground", serde_json::json!({})).map_err(device)
}

/// Скачивает файл ядра в «Загрузки» телефона.
#[tauri::command]
async fn save_file(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    path: String,
    name: String,
) -> Result<(), LinkError> {
    let reply = shell.link()?.send("GET", &path, None).await?;
    if reply.status != 200 {
        return Err(LinkError::Refused {
            code: "not_found".into(),
            message: "Файл недоступен".into(),
        });
    }
    let copy = app
        .path()
        .app_cache_dir()
        .map_err(device)?
        .join("download.tmp");
    std::fs::write(&copy, &reply.body).map_err(device)?;
    let saved = native::run(
        &app,
        "save",
        serde_json::json!({ "path": copy, "name": name }),
    );
    let _ = std::fs::remove_file(&copy);
    saved.map_err(device)
}

/// Включает или выключает уведомления о печати.
#[tauri::command(async)]
fn watch_prints(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    words: Option<watch::Words>,
) -> Result<(), LinkError> {
    let mut current = lock(&shell.watch);
    if let Some(stop) = current.take() {
        stop.cancel();
    }
    let Some(words) = words else {
        return native::run(&app, "quiet", serde_json::json!({})).map_err(device);
    };
    native::run(&app, "askNotifications", serde_json::json!({})).map_err(device)?;
    let link = lock(&shell.link).clone().ok_or(LinkError::NotPaired)?;
    let stop = CancellationToken::new();
    *current = Some(stop.clone());
    tauri::async_runtime::spawn(async move {
        tokio::select! {
            () = stop.cancelled() => {}
            () = follow(&app, &link, words) => {}
        }
    });
    Ok(())
}

/// Переживает обрывы связи: иначе конец ночной печати остался бы незамеченным.
async fn follow(app: &tauri::AppHandle, link: &Link, words: watch::Words) {
    let mut watcher = watch::Watcher::new(words.clone());
    loop {
        let _ = link
            .stream("/printers/events", |text| {
                for notice in watcher.feed(&text) {
                    let shown = match notice {
                        watch::Notice::Live {
                            title,
                            text,
                            percent,
                        } => native::run(
                            app,
                            "live",
                            serde_json::json!({ "channel": words.channel_live, "title": title, "text": text, "percent": percent }),
                        ),
                        watch::Notice::Quiet => native::run(app, "quiet", serde_json::json!({})),
                        watch::Notice::Alert {
                            printer,
                            title,
                            text,
                        } => native::run(
                            app,
                            "alert",
                            serde_json::json!({ "channel": words.channel_alerts, "id": printer, "title": title, "text": text }),
                        ),
                    };
                    if let Err(error) = shown {
                        eprintln!("PrintPilot: уведомление не показано: {error}");
                    }
                }
                true
            })
            .await;
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}

/// Картинки и файлы ядра: `http://core.localhost/<путь API>`. Двоичный ответ
/// минует JSON, поэтому кадр камеры не тормозит интерфейс.
fn serve_binary(
    app: tauri::AppHandle,
    request: tauri::http::Request<Vec<u8>>,
    respond: tauri::UriSchemeResponder,
) {
    tauri::async_runtime::spawn(async move {
        let path = request
            .uri()
            .path_and_query()
            .map(|value| value.as_str().to_owned())
            .unwrap_or_default();
        let link = app.state::<Shell>().link();
        let reply = match link {
            Ok(link) => link.send("GET", &path, None).await,
            Err(error) => Err(error),
        };
        let (status, kind, body) = match reply {
            Ok(reply) => (reply.status, reply.content_type, reply.body),
            // Настоящих ответов 502 у ядра нет: интерфейс видит обрыв связи.
            Err(_) => (502, "text/plain".to_owned(), Vec::new()),
        };
        let response = tauri::http::Response::builder()
            .status(status)
            .header("content-type", kind)
            .header("access-control-allow-origin", "http://tauri.localhost")
            .header("cache-control", "no-store")
            .body(body);
        if let Ok(response) = response {
            respond.respond(response);
        }
    });
}

fn restore(app: &tauri::AppHandle) -> Option<Link> {
    let saved: Saved = serde_json::from_slice(&std::fs::read(host_file(app).ok()?).ok()?).ok()?;
    let token = native::unseal(app, &saved.sealed).ok()?;
    Link::new(saved.host, token).ok()
}

/// Точка входа приложения.
#[allow(unsafe_code)]
#[cfg_attr(target_os = "android", tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .manage(Shell::default())
        .plugin(native::init())
        .register_asynchronous_uri_scheme_protocol("core", |context, request, respond| {
            serve_binary(context.app_handle().clone(), request, respond);
        });
    #[cfg(target_os = "android")]
    let builder = builder
        .plugin(tauri_plugin_barcode_scanner::init())
        .plugin(tauri_plugin_biometric::init())
        .plugin(tauri_plugin_opener::init());
    let result = builder
        .invoke_handler(tauri::generate_handler![
            paired_host,
            pair,
            peek,
            forget,
            connect,
            core_request,
            core_stream,
            core_cancel,
            haptic,
            keep_awake,
            load,
            insets,
            paint_bars,
            to_background,
            save_file,
            watch_prints,
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("PrintPilot: оболочка не запустилась: {error}");
    }
}
