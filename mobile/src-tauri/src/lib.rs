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

const HOST_FILE: &str = "host.json";

/// Состояние оболочки.
#[derive(Debug, Default)]
struct Shell {
    link: Mutex<Option<Link>>,
    streams: Mutex<HashMap<u32, CancellationToken>>,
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

/// Подключённый компьютер или `null`.
#[tauri::command]
fn paired_host(shell: State<'_, Shell>) -> Option<Host> {
    lock(&shell.link).as_ref().map(|link| link.host().clone())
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
    stop_streams(&shell);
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
    let reply = link.send_with(&method, &path, body, &headers).await?;
    Ok(TextReply {
        status: reply.status,
        body: String::from_utf8_lossy(&reply.body).into_owned(),
    })
}

/// Открывает поток событий ядра; возвращается, когда он оборвался.
#[tauri::command]
async fn core_stream(
    shell: State<'_, Shell>,
    id: u32,
    path: String,
    channel: Channel<String>,
) -> Result<(), LinkError> {
    let link = shell.link()?;
    let stop = CancellationToken::new();
    lock(&shell.streams).insert(id, stop.clone());
    let result = tokio::select! {
        () = stop.cancelled() => Ok(()),
        result = link.stream(&path, |text| channel.send(text).is_ok()) => result,
    };
    lock(&shell.streams).remove(&id);
    result
}

/// Закрывает поток.
#[tauri::command]
fn core_stream_stop(shell: State<'_, Shell>, id: u32) {
    if let Some(stop) = lock(&shell.streams).remove(&id) {
        stop.cancel();
    }
}

fn stop_streams(shell: &Shell) {
    for (_, stop) in lock(&shell.streams).drain() {
        stop.cancel();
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
        .setup(|app| {
            let handle = app.handle();
            *lock(&handle.state::<Shell>().link) = restore(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            paired_host,
            pair,
            peek,
            forget,
            connect,
            core_request,
            core_stream,
            core_stream_stop,
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("PrintPilot: оболочка не запустилась: {error}");
    }
}
