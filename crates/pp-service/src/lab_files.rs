//! Папка проекта на диске: что в ней лежит, картинки схем и открытие в системе.
//!
//! Файлы остаются там, где их держит пользователь: программа их не копирует
//! и не меняет. Путь внутри папки приходит от клиента, поэтому каждый раз
//! проверяется, что он не выходит за её пределы.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pp_domain::DomainError;
use serde::Serialize;

use crate::error::ServiceError;

/// Глубина вложенных папок и число файлов, которые показываются.
const MAX_DEPTH: usize = 4;
const MAX_FILES: usize = 400;
/// Столько записей просматривается всего: папка с чужим архивом не подвесит экран.
const MAX_SEEN: usize = 5_000;
const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;

/// Вид файла в проекте.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// 3D-модель или задание печати.
    Model,
    /// Картинка.
    Image,
    /// Документ.
    Document,
    /// Схема или плата в формате САПР электроники.
    Scheme,
    /// Остальное.
    Other,
}

impl FileKind {
    fn of(name: &str) -> Self {
        match extension(name).as_str() {
            "3mf" | "stl" | "step" | "stp" | "obj" | "f3d" | "f3z" | "fcstd" | "scad" | "blend"
            | "gcode" | "sldprt" | "sldasm" | "m3d" | "a3d" | "iges" | "igs" => Self::Model,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => Self::Image,
            "pdf" | "md" | "txt" | "docx" | "xlsx" | "csv" => Self::Document,
            "kicad_sch" | "kicad_pcb" | "sch" | "schdoc" | "pcbdoc" | "brd" | "dxf" | "dwg"
            | "fzz" => Self::Scheme,
            _ => Self::Other,
        }
    }
}

/// Файл внутри папки проекта.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectFile {
    /// Путь от папки проекта через `/`.
    pub path: String,
    /// Вид.
    pub kind: FileKind,
    /// Размер, байт.
    pub size: u64,
}

/// Содержимое папки проекта.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FolderView {
    /// Папка указана и доступна.
    pub exists: bool,
    /// Файлы по алфавиту.
    pub files: Vec<ProjectFile>,
    /// Показаны не все файлы.
    pub truncated: bool,
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn invalid(field: &'static str, reason: &str) -> ServiceError {
    DomainError::InvalidLab {
        field,
        reason: reason.to_owned(),
    }
    .into()
}

/// Папка проекта: полный путь к существующему каталогу.
fn root(folder: &str) -> Result<PathBuf, ServiceError> {
    let path = PathBuf::from(folder);
    if folder.is_empty() || !path.is_absolute() {
        return Err(invalid("folder", "укажите полный путь к папке проекта"));
    }
    if !path.is_dir() {
        return Err(invalid(
            "folder",
            "папка не найдена: её переместили, удалили или диск не подключён",
        ));
    }
    Ok(path)
}

/// Существующий файл внутри папки проекта; выход за её пределы — ошибка.
fn inside(folder: &str, relative: &str) -> Result<PathBuf, ServiceError> {
    let root = root(folder)?;
    let missing = |_| invalid("path", "файл не найден в папке проекта");
    let path = relative
        .split('/')
        .fold(root.clone(), |path, part| path.join(part));
    let real = path.canonicalize().map_err(missing)?;
    if !real.starts_with(root.canonicalize().map_err(missing)?) || !real.is_file() {
        return Err(invalid("path", "файл не найден в папке проекта"));
    }
    Ok(path)
}

/// Перечисляет файлы папки; отсутствующая папка — обычное состояние, не ошибка.
#[must_use]
pub fn list(folder: &str) -> FolderView {
    let Ok(root) = root(folder) else {
        return FolderView::default();
    };
    let mut view = FolderView {
        exists: true,
        ..FolderView::default()
    };
    let mut seen = 0;
    // Обход в ширину: файлы самой папки важнее вложенных.
    let mut level = vec![(root, String::new())];
    for _ in 0..=MAX_DEPTH {
        let mut next = Vec::new();
        for (dir, prefix) in level {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                seen += 1;
                if seen > MAX_SEEN || view.files.len() >= MAX_FILES {
                    view.truncated = true;
                    break;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if name.starts_with('.') || name.starts_with('~') {
                    continue;
                }
                let path = format!("{prefix}{name}");
                if kind.is_dir() {
                    next.push((entry.path(), format!("{path}/")));
                } else if kind.is_file() {
                    view.files.push(ProjectFile {
                        kind: FileKind::of(&name),
                        size: entry.metadata().map_or(0, |meta| meta.len()),
                        path,
                    });
                }
            }
        }
        level = next;
    }
    view.truncated |= !level.is_empty();
    view.files.sort_by_key(|file| file.path.to_lowercase());
    view
}

/// Картинка из папки проекта и её MIME-тип.
pub fn image(folder: &str, relative: &str) -> Result<(&'static str, Vec<u8>), ServiceError> {
    let mime = match extension(relative).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => return Err(invalid("path", "это не картинка")),
    };
    let path = inside(folder, relative)?;
    let broken = |_: io::Error| invalid("path", "файл не читается");
    if std::fs::metadata(&path).map_err(broken)?.len() > MAX_IMAGE_BYTES {
        return Err(invalid("path", "картинка больше 25 МБ"));
    }
    Ok((mime, std::fs::read(&path).map_err(broken)?))
}

/// Что открыть: файл, если он есть и его вид безопасен, иначе папку.
///
/// Программы и скрипты («остальное») сами не запускаются — открывается папка,
/// где они лежат.
fn target(folder: &str, relative: Option<&str>) -> Result<PathBuf, ServiceError> {
    let Some(relative) = relative else {
        return root(folder);
    };
    let path = inside(folder, relative)?;
    if FileKind::of(relative) == FileKind::Other {
        return Ok(path.parent().map_or(path.clone(), Path::to_path_buf));
    }
    Ok(path)
}

/// Открывает папку проекта или файл из неё в системе.
pub fn open(folder: &str, relative: Option<&str>) -> Result<(), ServiceError> {
    let mut command = opener(&target(folder, relative)?);
    let mut child = command
        .spawn()
        .map_err(|_| invalid("folder", "система не смогла открыть папку"))?;
    // Запуск ещё не значит, что окно открылось: проводник может завершиться
    // с ошибкой сразу. Ждём недолго, чтобы сказать об этом пользователю.
    for _ in 0..20 {
        if let Ok(Some(status)) = child.try_wait() {
            if launched(status.code()) {
                return Ok(());
            }
            tracing::warn!(%status, "opening a project folder failed");
            return Err(invalid("folder", "система не смогла открыть папку"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Дальше ждём в стороне, чтобы не оставлять завершённый процесс.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Проводник отвечает кодом 1 и при успехе, остальные программы — нулём.
fn launched(code: Option<i32>) -> bool {
    code == Some(0) || (cfg!(windows) && code == Some(1))
}

#[cfg(windows)]
fn opener(path: &Path) -> Command {
    use std::os::windows::process::CommandExt;

    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut command = Command::new(PathBuf::from(windows).join("explorer.exe"));
    // Кавычки обязательны: запятую проводник считает разделителем. В самих
    // путях Windows кавычек не бывает.
    command.raw_arg(quoted(path));
    command
}

#[cfg(windows)]
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display().to_string().replace('/', "\\"))
}

#[cfg(not(windows))]
fn opener(path: &Path) -> Command {
    let mut command = Command::new(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    command.arg(path);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("temp dir");
        // Пробелы, кириллица и запятая — обычные имена пользователя.
        let root = dir.path().join("Лампа, версия 2");
        std::fs::create_dir_all(root.join("Схемы")).expect("dirs");
        for (name, body) in [
            ("корпус.3mf", "m"),
            ("Схемы/плата.png", "p"),
            ("setup.exe", "x"),
            (".hidden", "h"),
        ] {
            std::fs::write(root.join(name), body).expect("file");
        }
        std::fs::write(dir.path().join("secret.png"), "s").expect("file");
        let text = root.display().to_string();
        (dir, text)
    }

    #[test]
    fn lists_files_by_kind_and_hides_service_files() {
        let (_dir, folder) = folder();
        let view = list(&folder);
        let found: Vec<_> = view
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.kind))
            .collect();
        assert_eq!(
            found,
            [
                ("setup.exe", FileKind::Other),
                ("корпус.3mf", FileKind::Model),
                ("Схемы/плата.png", FileKind::Image),
            ]
        );
        assert!(view.exists && !view.truncated);
        assert!(!list("").exists);
        assert!(!list(&format!("{folder}-нет")).exists);
    }

    #[test]
    fn images_never_leave_the_project_folder() {
        let (dir, folder) = folder();
        assert_eq!(
            image(&folder, "Схемы/плата.png").expect("image"),
            ("image/png", b"p".to_vec())
        );
        let outside = dir.path().join("secret.png").display().to_string();
        for path in [
            "../secret.png",
            "Схемы/../../secret.png",
            &outside,
            "нет.png",
        ] {
            assert!(image(&folder, path).is_err(), "{path}");
        }
        assert!(image(&folder, "корпус.3mf").is_err());
    }

    #[test]
    fn programs_are_not_started() {
        let (_dir, folder) = folder();
        let root = PathBuf::from(&folder);
        assert_eq!(target(&folder, None).expect("folder"), root);
        assert_eq!(target(&folder, Some("setup.exe")).expect("dir"), root);
        assert_eq!(
            target(&folder, Some("корпус.3mf")).expect("file"),
            root.join("корпус.3mf")
        );
        assert!(target(&folder, Some("../secret.png")).is_err());
        assert!(target("relative/path", None).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn explorer_gets_a_quoted_path() {
        assert_eq!(quoted(Path::new("C:/Мои, файлы")), "\"C:\\Мои, файлы\"");
        assert!(launched(Some(1)));
        // Код отказа при загрузке: окна нет, хотя процесс запускался.
        assert!(!launched(Some(-1_073_741_502)));
    }
}
