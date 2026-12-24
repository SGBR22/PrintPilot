//! Десктопная оболочка PrintPilot Studio.
//!
//! Оболочка не содержит бизнес-логики: она поднимает ядро (`pp_app::bootstrap`),
//! отдаёт фронтенду адрес API и токен локальной сессии и гарантирует корректное
//! завершение ядра при закрытии окна.
//!
//! Обновления — задача оболочки: плагин Tauri Updater проверяет манифест
//! `latest.json`, сверяет подпись встроенным открытым ключом и запускает
//! установщик. Ядро о механизме обновления не знает.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;
use std::sync::Mutex;

use pp_app::{AppPaths, Core, CoreConfig, bootstrap};
use serde::Serialize;
use tauri::{Manager, RunEvent, WindowEvent};

/// Данные, которые фронтенд получает при старте.
#[derive(Debug, Clone, Serialize)]
struct BootstrapInfo {
    /// Базовый URL ядра, например `http://127.0.0.1:53124`.
    api_base_url: String,
    /// Токен локальной сессии (живёт только в памяти процесса).
    session_token: String,
    /// Версия ядра.
    app_version: String,
    /// Признак десктопного режима.
    is_desktop: bool,
}

/// Состояние оболочки: ядро, его runtime и данные для фронтенда.
struct ShellState {
    info: BootstrapInfo,
    core: Mutex<Option<Core>>,
    runtime: tokio::runtime::Handle,
}

/// Масштаб интерфейса для окна: на большом мониторе содержимое растёт вместе
/// с окном, а не остаётся мелким посреди пустоты. Шаг 0,05 — чтобы не
/// пересчитывать страницу на каждый пиксель.
fn ui_zoom(width: f64, height: f64) -> f64 {
    let fit = (width / 2130.0).min(height / 1150.0);
    (fit * 20.0).round().clamp(20.0, 40.0) / 20.0
}

/// Подгоняет масштаб под текущий размер окна.
fn fit_zoom(app_handle: &tauri::AppHandle) {
    let Some(window) = app_handle.get_webview_window("main") else {
        return;
    };
    let (Ok(size), Ok(factor)) = (window.inner_size(), window.scale_factor()) else {
        return;
    };
    // Свёрнутое окно сообщает нулевой размер.
    if size.width == 0 || size.height == 0 {
        return;
    }
    let size = size.to_logical::<f64>(factor);
    if let Err(error) = window.set_zoom(ui_zoom(size.width, size.height)) {
        eprintln!("PrintPilot Studio: масштаб не применился: {error}");
    }
}

/// Отдаёт фронтенду адрес API и токен сессии.
#[tauri::command]
fn bootstrap_info(state: tauri::State<'_, ShellState>) -> BootstrapInfo {
    state.info.clone()
}

/// Окно выбора папки проекта; `None` — пользователь передумал.
#[tauri::command]
async fn pick_folder(window: tauri::WebviewWindow) -> Option<String> {
    let folder = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .pick_folder()
        .await?;
    Some(folder.path().display().to_string())
}

fn main() -> ExitCode {
    let config = CoreConfig::from_env().desktop(true);

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            report_startup_failure(&format!("не удалось создать runtime: {error}"));
            return ExitCode::FAILURE;
        }
    };

    let core = match runtime.block_on(bootstrap(config)) {
        Ok(core) => core,
        Err(error) => {
            report_startup_failure(&format!("ядро не запустилось: {error}"));
            return ExitCode::FAILURE;
        }
    };

    let info = BootstrapInfo {
        api_base_url: core.base_url().to_owned(),
        session_token: core.session_token().to_owned(),
        app_version: core.info().app_version.to_owned(),
        is_desktop: core.info().is_desktop,
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(ShellState {
            info,
            core: Mutex::new(Some(core)),
            runtime: runtime.handle().clone(),
        })
        .invoke_handler(tauri::generate_handler![bootstrap_info, pick_folder])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(error) => {
            report_startup_failure(&format!("оболочка не собралась: {error}"));
            return ExitCode::FAILURE;
        }
    };

    app.run(|app_handle, event| {
        if matches!(
            event,
            RunEvent::Ready
                | RunEvent::WindowEvent {
                    event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                    ..
                }
        ) {
            fit_zoom(app_handle);
        }
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            shutdown_core(app_handle);
        }
    });

    ExitCode::SUCCESS
}

/// Показывает причину сбоя запуска: у оконной сборки Windows консоли нет.
fn report_startup_failure(reason: &str) {
    eprintln!("PrintPilot Studio: {reason}");
    let logs = AppPaths::resolve()
        .map(|paths| format!("\n\nЖурнал: {}", paths.log_dir_display()))
        .unwrap_or_default();
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("PrintPilot Studio")
        .set_description(format!("Приложение не запустилось: {reason}{logs}"))
        .show();
}

/// Останавливает ядро ровно один раз; повторные вызовы — no-op.
fn shutdown_core(app_handle: &tauri::AppHandle) {
    let Some(state) = app_handle.try_state::<ShellState>() else {
        return;
    };

    let core = match state.core.lock() {
        Ok(mut guard) => guard.take(),
        Err(poisoned) => {
            eprintln!("PrintPilot Studio: состояние оболочки было испорчено: {poisoned}");
            poisoned.into_inner().take()
        }
    };

    if let Some(core) = core {
        if let Err(error) = state.runtime.block_on(core.shutdown()) {
            eprintln!("PrintPilot Studio: ошибка остановки ядра: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ui_zoom;

    #[test]
    fn zoom_grows_only_on_large_windows() {
        for (width, height, zoom) in [
            (1280.0, 800.0, 1.0),
            (1920.0, 1032.0, 1.0),
            (2560.0, 1392.0, 1.2),
            (3440.0, 1392.0, 1.2),
            (3840.0, 2112.0, 1.8),
        ] {
            assert!(
                (ui_zoom(width, height) - zoom).abs() < 1e-9,
                "{width}x{height}"
            );
        }
    }
}
