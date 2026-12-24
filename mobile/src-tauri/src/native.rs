//! Мост к Kotlin: защищённое хранение токена, вибрация, уведомления, файлы.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Runtime};

#[cfg(target_os = "android")]
struct Native<R: Runtime>(tauri::plugin::PluginHandle<R>);

/// Подключает класс `NativePlugin`.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("native")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                use tauri::Manager;
                let handle =
                    _api.register_android_plugin("dev.printpilot.mobile", "NativePlugin")?;
                _app.manage(Native(handle));
            }
            Ok(())
        })
        .build()
}

/// Команда с текстовым ответом.
#[cfg(target_os = "android")]
pub fn call<R: Runtime>(app: &AppHandle<R>, command: &str, text: &str) -> Result<String, String> {
    use tauri::Manager;
    #[derive(serde::Deserialize)]
    struct Text {
        text: String,
    }
    app.state::<Native<R>>()
        .0
        .run_mobile_plugin::<Text>(command, serde_json::json!({ "text": text }))
        .map(|reply| reply.text)
        .map_err(|error| error.to_string())
}

/// Шифрует токен ключом Android Keystore.
#[cfg(target_os = "android")]
pub fn seal<R: Runtime>(app: &AppHandle<R>, text: &str) -> Result<String, String> {
    call(app, "seal", text)
}

/// Расшифровывает токен.
#[cfg(target_os = "android")]
pub fn unseal<R: Runtime>(app: &AppHandle<R>, text: &str) -> Result<String, String> {
    call(app, "unseal", text)
}

/// На компьютере оболочка не работает: сборка нужна только тестам.
#[cfg(not(target_os = "android"))]
pub fn seal<R: Runtime>(_: &AppHandle<R>, _: &str) -> Result<String, String> {
    Err("доступно только на Android".into())
}

/// См. [`seal`].
#[cfg(not(target_os = "android"))]
pub fn unseal<R: Runtime>(_: &AppHandle<R>, _: &str) -> Result<String, String> {
    Err("доступно только на Android".into())
}

/// См. [`seal`].
#[cfg(not(target_os = "android"))]
pub fn call<R: Runtime>(_: &AppHandle<R>, _: &str, _: &str) -> Result<String, String> {
    Err("доступно только на Android".into())
}

/// Команда без ответа.
#[cfg(target_os = "android")]
pub fn run<R: Runtime>(
    app: &AppHandle<R>,
    command: &str,
    args: serde_json::Value,
) -> Result<(), String> {
    use tauri::Manager;
    app.state::<Native<R>>()
        .0
        .run_mobile_plugin::<serde_json::Value>(command, args)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// См. [`seal`].
#[cfg(not(target_os = "android"))]
pub fn run<R: Runtime>(_: &AppHandle<R>, _: &str, _: serde_json::Value) -> Result<(), String> {
    Err("доступно только на Android".into())
}
