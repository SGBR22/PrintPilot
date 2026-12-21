//! Модели на этом ПК: поиск уже скачанных другими программами и выбор пользователя.
//!
//! Чужие файлы используются на месте: они не копируются и никогда не удаляются.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Для чего модель.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Чат.
    Chat,
    /// Распознавание речи.
    Voice,
}

/// Модель, найденная вне папки помощника.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Идентификатор: `local-` и начало SHA-256 пути.
    pub id: String,
    /// Название для интерфейса.
    pub label: String,
    /// Программа или папка, где лежит файл.
    pub source: String,
    /// Файл.
    pub path: PathBuf,
    /// Размер, байты.
    pub size: u64,
    /// Назначение.
    pub kind: Kind,
}

/// Выбор пользователя; хранится рядом с моделями.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Модель чата.
    pub chat: Option<String>,
    /// Модель речи.
    pub voice: Option<String>,
    /// Папки с моделями, которые указал пользователь.
    pub folders: Vec<PathBuf>,
}

impl Settings {
    /// Читает выбор; нет файла или он испорчен — выбора нет.
    #[must_use]
    pub fn load(root: &Path) -> Self {
        std::fs::read(root.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Сохраняет выбор.
    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(root)?;
        std::fs::write(
            root.join("settings.json"),
            serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?,
        )
    }
}

/// Папки программ, которые хранят модели на этом ПК.
#[must_use]
pub fn known_folders() -> Vec<(String, PathBuf)> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut list = Vec::new();
    if let Some(home) = var("USERPROFILE").or_else(|| var("HOME")) {
        list.push(("LM Studio", home.join(".lmstudio").join("models")));
        list.push(("LM Studio", home.join(".cache/lm-studio/models")));
        list.push(("Hugging Face", home.join(".cache/huggingface/hub")));
        list.push(("Ollama", home.join(".ollama").join("models")));
    }
    if let Some(path) = var("OLLAMA_MODELS") {
        list.push(("Ollama", path));
    }
    if let Some(path) = var("HF_HOME") {
        list.push(("Hugging Face", path.join("hub")));
    }
    if let Some(path) = var("APPDATA") {
        list.push(("Jan", path.join("Jan").join("data")));
    }
    if let Some(path) = var("LOCALAPPDATA") {
        list.push(("llama.cpp", path.join("llama.cpp")));
        list.push(("GPT4All", path.join("nomic.ai").join("GPT4All")));
    }
    list.into_iter()
        .map(|(source, path)| (source.to_owned(), path))
        .collect()
}

/// Сколько файлов и папок просматривается в одном месте.
const MAX_ENTRIES: usize = 20_000;
/// Глубина вложенности: у Hugging Face модель лежит на четвёртом уровне.
const MAX_DEPTH: usize = 6;
/// Меньше этого чат-модели не бывают: отсекает словари и заготовки.
const MIN_CHAT_BYTES: u64 = 200 * 1024 * 1024;

/// Ищет модели в папках; каждый файл — один раз.
#[must_use]
pub fn scan(folders: &[(String, PathBuf)]) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for (source, folder) in folders {
        let mut list = ollama(folder, MIN_CHAT_BYTES);
        walk(folder, source, MIN_CHAT_BYTES, &mut list);
        for model in list {
            if !found.iter().any(|known| known.path == model.path) {
                found.push(model);
            }
        }
    }
    found
}

fn walk(folder: &Path, source: &str, min_chat: u64, out: &mut Vec<Found>) {
    let mut stack = vec![(folder.to_owned(), 0)];
    let mut left = MAX_ENTRIES;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if left == 0 {
                return;
            }
            left -= 1;
            let path = entry.path();
            // Ссылки на файлы нужны (так хранит Hugging Face), на папки — нет: петли.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let kind = match path.extension().and_then(|ext| ext.to_str()) {
                Some(ext) if ext.eq_ignore_ascii_case("gguf") && is_chat_name(name) => Kind::Chat,
                Some("bin") if name.starts_with("ggml-") => Kind::Voice,
                _ => continue,
            };
            let label = name.trim_start_matches("ggml-").to_owned();
            out.extend(open(path, label, source, kind, min_chat));
        }
    }
}

/// Не чат: проекторы картинок, поисковые модели и части разрезанных файлов.
fn is_chat_name(name: &str) -> bool {
    let name = name.to_lowercase();
    !["mmproj", "embed", "rerank", "bge-", "-of-0"]
        .iter()
        .any(|part| name.contains(part))
}

/// Проверяет подпись и размер файла.
fn open(path: PathBuf, label: String, source: &str, kind: Kind, min_chat: u64) -> Option<Found> {
    use std::io::Read;
    let size = std::fs::metadata(&path).ok()?.len();
    let mut magic = [0_u8; 4];
    std::fs::File::open(&path)
        .ok()?
        .read_exact(&mut magic)
        .ok()?;
    let good = match kind {
        Kind::Chat => &magic == b"GGUF" && size >= min_chat,
        Kind::Voice => &magic == b"lmgg",
    };
    if !good {
        return None;
    }
    let digest = Sha256::digest(path.to_string_lossy().as_bytes());
    let short: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    Some(Found {
        id: format!("local-{short}"),
        label,
        source: source.to_owned(),
        path,
        size,
        kind,
    })
}

/// Модели Ollama: имя лежит в манифесте, сам файл — в `blobs/sha256-…`.
fn ollama(folder: &Path, min_chat: u64) -> Vec<Found> {
    let library = folder.join("manifests/registry.ollama.ai/library");
    let mut out = Vec::new();
    for model in std::fs::read_dir(library).into_iter().flatten().flatten() {
        for tag in std::fs::read_dir(model.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let Some(manifest) = std::fs::read(tag.path())
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            else {
                continue;
            };
            let digest = manifest["layers"].as_array().and_then(|layers| {
                layers
                    .iter()
                    .find(|layer| layer["mediaType"] == "application/vnd.ollama.image.model")?
                    ["digest"]
                    .as_str()?
                    .strip_prefix("sha256:")
            });
            // Имя файла собирается из манифеста: только шестнадцатеричная сумма.
            let Some(digest) = digest.filter(|text| text.bytes().all(|b| b.is_ascii_hexdigit()))
            else {
                continue;
            };
            let label = format!(
                "{}:{}",
                model.file_name().to_string_lossy(),
                tag.file_name().to_string_lossy()
            );
            if !is_chat_name(&label) {
                continue;
            }
            let path = folder.join("blobs").join(format!("sha256-{digest}"));
            out.extend(open(path, label, "Ollama", Kind::Chat, min_chat));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_models_of_other_programs() {
        let dir = tempfile::tempdir().expect("temp dir");
        let write = |path: &str, bytes: &[u8]| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
            std::fs::write(path, bytes).expect("write");
        };
        write("org/repo/Model-Q4.gguf", b"GGUFdata");
        write("org/repo/mmproj-Model.gguf", b"GGUFdata");
        write("org/repo/fake.gguf", b"not a model");
        write("ggml-small.bin", b"lmggdata");
        write("other.bin", b"lmggdata");
        write("blobs/sha256-abc123", b"GGUFdata");
        write(
            "manifests/registry.ollama.ai/library/qwen/9b",
            br#"{"layers":[{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:abc123"}]}"#,
        );
        write(
            "manifests/registry.ollama.ai/library/evil/1",
            br#"{"layers":[{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:../../secret"}]}"#,
        );

        let mut list = ollama(dir.path(), 1);
        walk(dir.path(), "LM Studio", 1, &mut list);
        let mut labels: Vec<_> = list
            .iter()
            .map(|model| (model.label.as_str(), model.kind))
            .collect();
        labels.sort_by_key(|(label, _)| *label);
        assert_eq!(
            labels,
            [
                ("Model-Q4", Kind::Chat),
                ("qwen:9b", Kind::Chat),
                ("small", Kind::Voice)
            ]
        );
        assert!(scan(&[("X".into(), dir.path().join("missing"))]).is_empty());
    }

    #[test]
    fn choice_survives_restart_and_broken_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = Settings {
            chat: Some("qwen3-8b".into()),
            ..Settings::default()
        };
        settings.save(dir.path()).expect("save");
        assert_eq!(Settings::load(dir.path()).chat.as_deref(), Some("qwen3-8b"));
        std::fs::write(dir.path().join("settings.json"), b"{oops").expect("write");
        assert!(Settings::load(dir.path()).chat.is_none());
    }
}
