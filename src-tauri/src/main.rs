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
use pp_domain::settings::{CloseAction, Locale, SettingsPatch};
use serde::Serialize;
use tauri::menu::MenuBuilder;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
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

/// Окно выбора файлов проекта. Пути отдаются от папки проекта; `None` — файл
/// лежит вне её, и ядро его не прочитает.
#[tauri::command]
async fn pick_files(window: tauri::WebviewWindow, folder: String) -> Vec<Option<String>> {
    let files = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_directory(&folder)
        .add_filter("3MF, STL, G-code", &["3mf", "stl", "gcode"])
        .pick_files()
        .await
        .unwrap_or_default();
    files
        .iter()
        .map(|file| relative(std::path::Path::new(&folder), file.path()))
        .collect()
}

/// Путь через `/`: таким его знает ядро.
fn relative(folder: &std::path::Path, file: &std::path::Path) -> Option<String> {
    // Регистр букв и ссылки в пути, набранном руками, могут отличаться.
    let (folder, file) = (folder.canonicalize().ok()?, file.canonicalize().ok()?);
    let parts: Vec<_> = file
        .strip_prefix(folder)
        .ok()?
        .iter()
        .map(|part| part.to_string_lossy())
        .collect();
    Some(parts.join("/"))
}

/// Открывает ссылку из проекта в браузере, а не в окне программы.
#[tauri::command]
fn open_link(url: &str) -> Result<(), String> {
    if !is_web_link(url) {
        return Err("открываются только ссылки http и https".into());
    }
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut command =
            std::process::Command::new(std::path::Path::new(&windows).join("explorer.exe"));
        // Запятую вне кавычек проводник считает разделителем.
        command.raw_arg(format!("\"{url}\""));
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Кавычка или пробел дали бы проводнику лишний аргумент.
fn is_web_link(url: &str) -> bool {
    let start = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (start.starts_with("https://") || start.starts_with("http://"))
        && !url
            .chars()
            .any(|sign| sign == '"' || sign.is_whitespace() || sign.is_control())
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

    let app = tauri::Builder::default()
        // Программа в трее уже работает: второй запуск только показывает её окно,
        // иначе два ядра писали бы в одну базу.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_window(app)
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![
            bootstrap_info,
            pick_folder,
            pick_files,
            open_link
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(error) => {
            report_startup_failure(&format!("оболочка не собралась: {error}"));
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

    // До `run`: окно появляется в нём и сразу спрашивает адрес ядра.
    app.manage(ShellState {
        info,
        core: Mutex::new(Some(core)),
        runtime: runtime.handle().clone(),
    });

    app.run(|app_handle, event| {
        if let RunEvent::WindowEvent {
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } = &event
        {
            if serves_phone(app_handle) {
                api.prevent_close();
                close_with_phone(app_handle);
            }
        }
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

/// Выполняет действие с работающим ядром; `None` — оно уже остановлено.
fn with_core<T>(app_handle: &tauri::AppHandle, work: impl FnOnce(&Core) -> T) -> Option<T> {
    let state = app_handle.try_state::<ShellState>()?;
    let core = state.core.lock().ok()?;
    core.as_ref().map(work)
}

fn serves_phone(app_handle: &tauri::AppHandle) -> bool {
    with_core(app_handle, Core::serves_phone).unwrap_or(false)
}

/// Закрытие окна при включённом доступе с телефона: спрашивает один раз и
/// запоминает ответ. Меняется во вкладке «Телефон».
fn close_with_phone(app_handle: &tauri::AppHandle) {
    let Some(settings) = with_core(app_handle, |core| core.settings().clone()) else {
        return app_handle.exit(0);
    };
    let runtime = app_handle.state::<ShellState>().runtime.clone();
    let app = app_handle.clone();
    runtime.spawn(async move {
        let (action, locale) = settings
            .read()
            .await
            .map_or((CloseAction::Ask, Locale::Ru), |view| {
                (view.values.close_action, view.values.locale)
            });
        let action = match action {
            CloseAction::Ask => {
                let Some(answer) = ask_close(&app, locale).await else {
                    return;
                };
                let patch = SettingsPatch {
                    close_action: Some(answer),
                    ..SettingsPatch::default()
                };
                if let Err(error) = settings.update(patch).await {
                    eprintln!("PrintPilot Studio: выбор не сохранился: {error}");
                }
                answer
            }
            known => known,
        };
        let handle = app.clone();
        let moved = app.run_on_main_thread(move || match action {
            CloseAction::Quit => handle.exit(0),
            CloseAction::Tray | CloseAction::Ask => hide_to_tray(&handle, locale),
        });
        if moved.is_err() {
            app.exit(0);
        }
    });
}

/// `None` — пользователь передумал закрывать окно.
async fn ask_close(app: &tauri::AppHandle, locale: Locale) -> Option<CloseAction> {
    let text = match locale {
        Locale::Ru => {
            "Доступ с телефона включён. Оставить программу работать в трее?\n\n«Да» — телефон останется на связи.\n«Нет» — программа закроется, телефон потеряет связь.\n\nВыбор запомнится, изменить его можно в «Настройки → Телефон»."
        }
        Locale::En => {
            "Phone access is on. Keep the app running in the tray?\n\nYes: the phone stays connected.\nNo: the app closes and the phone loses its connection.\n\nThe choice is remembered; change it in Settings → Phone."
        }
    };
    let mut dialog = rfd::AsyncMessageDialog::new()
        .set_title("PrintPilot Studio")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::YesNoCancel);
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    match dialog.show().await {
        rfd::MessageDialogResult::Yes => Some(CloseAction::Tray),
        rfd::MessageDialogResult::No => Some(CloseAction::Quit),
        _ => None,
    }
}

const TRAY: &str = "main";

/// Прячет окно; без значка в трее его было бы не вернуть, поэтому тогда — свернуть.
fn hide_to_tray(app: &tauri::AppHandle, locale: Locale) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let hidden = match show_tray(app, locale) {
        Ok(()) => window.hide(),
        Err(error) => {
            eprintln!("PrintPilot Studio: трей недоступен: {error}");
            window.minimize()
        }
    };
    if let Err(error) = hidden {
        eprintln!("PrintPilot Studio: окно не спряталось: {error}");
    }
}

fn show_tray(app: &tauri::AppHandle, locale: Locale) -> tauri::Result<()> {
    let (open, quit) = match locale {
        Locale::Ru => ("Открыть", "Выйти"),
        Locale::En => ("Open", "Quit"),
    };
    let menu = MenuBuilder::new(app)
        .text("open", open)
        .text("quit", quit)
        .build()?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("PrintPilot Studio")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app).map(drop)
}

/// Возвращает окно на экран; значок в трее при открытом окне не нужен.
fn show_window(app: &tauri::AppHandle) {
    app.remove_tray_by_id(TRAY);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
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
    use super::{relative, ui_zoom};

    #[test]
    fn picked_files_stay_inside_the_project_folder() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            relative(folder, &folder.join("src").join("main.rs")).as_deref(),
            Some("src/main.rs")
        );
        assert_eq!(
            relative(&folder.join("src"), &folder.join("Cargo.toml")),
            None
        );
    }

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

    #[test]
    fn only_web_links_reach_the_system() {
        for good in ["https://shop.ru/винт?a=1,2", "HTTP://shop"] {
            assert!(super::is_web_link(good), "{good}");
        }
        for bad in [
            "file:///C:/x.exe",
            "C:\\x.exe",
            "https://a\" /select,C:\\",
            "",
        ] {
            assert!(!super::is_web_link(bad), "{bad}");
        }
    }
}
