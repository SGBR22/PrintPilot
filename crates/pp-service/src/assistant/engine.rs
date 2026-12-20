//! Движок локальной модели: скачивание, проверка и запуск `llama-server`.
//!
//! Движок и модель скачиваются по закреплённым адресам и сверяются с SHA-256,
//! процесс слушает только `127.0.0.1` со случайным ключом.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

use super::AssistantError;

/// Файл для скачивания с закреплённой контрольной суммой.
#[derive(Debug, Clone, Copy)]
pub struct Artifact {
    /// Адрес загрузки.
    pub url: &'static str,
    /// SHA-256 в нижнем регистре.
    pub sha256: &'static str,
    /// Размер в байтах.
    pub size: u64,
}

/// Сборка `llama.cpp` под тип ускорения.
#[derive(Debug, Clone, Copy)]
pub struct EngineBuild {
    /// Идентификатор, он же имя папки.
    pub id: &'static str,
    /// Архивы сборки.
    pub archives: &'static [Artifact],
}

const LLAMA_TAG: &str = "b13540";

/// Vulkan: NVIDIA, AMD и Intel без CUDA.
pub const VULKAN: EngineBuild = EngineBuild {
    id: "vulkan",
    archives: &[Artifact {
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b13540/llama-b13540-bin-win-vulkan-x64.zip",
        sha256: "0dd6082a050f767cb292ae02344b2440b0b9ed88871edac684c5671e4b41590b",
        size: 31_112_202,
    }],
};

/// Распознавание речи `whisper.cpp` (CPU, MIT).
pub const WHISPER: EngineBuild = EngineBuild {
    id: "whisper",
    archives: &[Artifact {
        url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip",
        sha256: "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
        size: 9_168_428,
    }],
};

/// Модель речи: Whisper large-v3-turbo, квантование q5_0 (MIT).
pub const VOICE_MODEL: Artifact = Artifact {
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
    sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    size: 574_041_195,
};

/// Путь к модели речи.
#[must_use]
pub fn voice_model_path(root: &Path) -> PathBuf {
    root.join("models").join(file_name(VOICE_MODEL.url))
}

/// Исполняемый файл распознавания.
#[must_use]
pub fn whisper_exe(root: &Path) -> PathBuf {
    root.join("engine")
        .join("whisper-b5907")
        .join("Release")
        .join("whisper-cli.exe")
}

/// Распознаёт русскую речь из WAV-файла.
pub async fn transcribe(root: &Path, wav: &Path) -> Result<String, AssistantError> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |count| count.get().min(8))
        .to_string();
    let output = quiet(Command::new(whisper_exe(root)))
        .arg("-m")
        .arg(voice_model_path(root))
        .arg("-f")
        .arg(wav)
        .args(["-l", "ru", "-nt", "-np", "-t", &threads])
        // Подсказка словаря: без неё «PETG» распознаётся как «питга».
        .args([
            "--prompt",
            "PLA, PETG, ABS, ASA, TPU, PA, PC, HIPS, AMS, Bambu Lab, Klipper, принтер, катушка, сопло, стол.",
        ])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        return Err(AssistantError::Install(
            "распознавание речи не запустилось".into(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" "))
}

/// Модель из каталога.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct ModelInfo {
    /// Идентификатор.
    pub id: &'static str,
    /// Название для интерфейса.
    pub label: &'static str,
    /// Сколько видеопамяти нужно, МиБ.
    pub min_vram_mib: u32,
    /// Файл модели.
    #[serde(skip)]
    pub file: Artifact,
}

/// Каталог моделей: Qwen3, Apache-2.0, квантование Q4_K_M.
pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "qwen3-14b",
        label: "Qwen3 14B",
        min_vram_mib: 11_000,
        file: Artifact {
            url: "https://huggingface.co/Qwen/Qwen3-14B-GGUF/resolve/main/Qwen3-14B-Q4_K_M.gguf",
            sha256: "500a8806e85ee9c83f3ae08420295592451379b4f8cf2d0f41c15dffeb6b81f0",
            size: 9_001_752_960,
        },
    },
    ModelInfo {
        id: "qwen3-8b",
        label: "Qwen3 8B",
        min_vram_mib: 7_000,
        file: Artifact {
            url: "https://huggingface.co/Qwen/Qwen3-8B-GGUF/resolve/main/Qwen3-8B-Q4_K_M.gguf",
            sha256: "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785",
            size: 5_027_783_488,
        },
    },
    ModelInfo {
        id: "qwen3-4b",
        label: "Qwen3 4B",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/main/Qwen3-4B-Q4_K_M.gguf",
            sha256: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
            size: 2_497_280_256,
        },
    },
];

/// Модель по идентификатору.
#[must_use]
pub fn model(id: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|model| model.id == id)
}

/// Самая сильная модель, которая помещается в видеопамять.
#[must_use]
pub fn recommended(vram_mib: Option<u32>) -> &'static ModelInfo {
    let vram = vram_mib.unwrap_or(0);
    MODELS
        .iter()
        .find(|model| model.min_vram_mib <= vram)
        .unwrap_or(&MODELS[MODELS.len() - 1])
}

/// Свободная видеопамять NVIDIA, МиБ; `None`, если карты NVIDIA нет.
///
/// Считается свободная, а не вся: Bambu Studio, браузер и игры держат
/// гигабайты, и модель, которая не влезла целиком, работает в разы медленнее.
pub async fn nvidia_vram_mib() -> Option<u32> {
    let output = quiet(Command::new("nvidia-smi"))
        .args(["--query-gpu=memory.free", "--format=csv,noheader,nounits"])
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<u32>().ok())
        .max()
}

/// Имя файла по адресу.
fn file_name(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

/// Путь к файлу модели.
#[must_use]
pub fn model_path(root: &Path, model: &ModelInfo) -> PathBuf {
    root.join("models").join(file_name(model.file.url))
}

/// Папка сборки движка.
#[must_use]
pub fn engine_dir(root: &Path, build: &EngineBuild) -> PathBuf {
    let tag = if build.id == WHISPER.id {
        "b5907"
    } else {
        LLAMA_TAG
    };
    root.join("engine").join(format!("{}-{}", build.id, tag))
}

/// Путь к скачанному архиву сборки.
#[must_use]
pub fn archive_path(root: &Path, artifact: &Artifact) -> PathBuf {
    root.join("engine").join(file_name(artifact.url))
}

/// Исполняемый файл сервера в папке сборки.
#[must_use]
pub fn server_exe(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    })
}

/// Скачивает файл с проверкой размера и SHA-256; готовый файл не качается снова.
///
/// `progress` получает число скачанных байтов.
pub async fn download(
    http: &reqwest::Client,
    artifact: &Artifact,
    target: &Path,
    mut progress: impl FnMut(u64),
) -> Result<(), AssistantError> {
    if tokio::fs::metadata(target)
        .await
        .is_ok_and(|meta| meta.len() == artifact.size)
    {
        progress(artifact.size);
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let partial = target.with_extension("part");
    let mut response = http
        .get(artifact.url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| AssistantError::Download(error.to_string()))?;
    let mut file = tokio::fs::File::create(&partial).await?;
    let mut hasher = Sha256::new();
    let mut done = 0_u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| AssistantError::Download(error.to_string()))?
    {
        done += chunk.len() as u64;
        if done > artifact.size {
            break;
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        progress(done);
    }
    file.flush().await?;
    drop(file);
    let digest = hex(&hasher.finalize());
    if done != artifact.size || digest != artifact.sha256 {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(AssistantError::Checksum(file_name(artifact.url).to_owned()));
    }
    tokio::fs::rename(&partial, target).await?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Распаковывает архив встроенным в Windows `tar`.
pub async fn unpack(archive: &Path, dir: &Path) -> Result<(), AssistantError> {
    tokio::fs::create_dir_all(dir).await?;
    // Системный tar Windows: чужой tar из PATH (Git, MSYS) не понимает пути C:\.
    let tar = std::env::var_os("SystemRoot").map_or_else(
        || PathBuf::from("tar"),
        |root| PathBuf::from(root).join("System32").join("tar.exe"),
    );
    let status = quiet(Command::new(tar))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dir)
        .status()
        .await?;
    if status.success() {
        Ok(())
    } else {
        Err(AssistantError::Install(
            "архив движка не распаковался".into(),
        ))
    }
}

/// Запущенный сервер модели.
#[derive(Debug)]
pub struct Server {
    /// Адрес `http://127.0.0.1:порт`.
    pub base: String,
    /// Ключ доступа к серверу.
    pub key: String,
    /// Идентификатор модели.
    pub model: &'static str,
    child: Child,
    pid_file: PathBuf,
}

impl Server {
    /// Останавливает сервер.
    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
        let _ = tokio::fs::remove_file(&self.pid_file).await;
    }

    /// Жив ли процесс.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Запускает `llama-server` и ждёт загрузки модели.
pub async fn start(
    root: &Path,
    exe: &Path,
    model: &'static ModelInfo,
    http: &reqwest::Client,
) -> Result<Server, AssistantError> {
    let pid_file = root.join("llama-server.pid");
    kill_stale(&pid_file).await;
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))?
        .local_addr()?
        .port();
    let key = hex(&rand::random::<[u8; 24]>());
    let child = quiet(Command::new(exe))
        .arg("-m")
        .arg(model_path(root, model))
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .args(["--api-key", &key])
        // --jinja включает шаблон модели с вызовом инструментов.
        .args(["--jinja", "-ngl", "999", "-c", "8192", "--no-webui"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(pid) = child.id() {
        tokio::fs::write(&pid_file, pid.to_string()).await?;
    }
    let mut server = Server {
        base: format!("http://127.0.0.1:{port}"),
        key,
        model: model.id,
        child,
        pid_file,
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    loop {
        if !server.alive() {
            let _ = tokio::fs::remove_file(&server.pid_file).await;
            return Err(AssistantError::Install(
                "движок завершился при запуске".into(),
            ));
        }
        let ready = http
            .get(format!("{}/health", server.base))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success());
        if ready {
            return Ok(server);
        }
        if tokio::time::Instant::now() > deadline {
            server.stop().await;
            return Err(AssistantError::Install(
                "модель не загрузилась за 5 минут".into(),
            ));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Добивает сервер, оставшийся после аварийного выхода приложения.
///
/// shortcut: без job object процесс переживает падение ядра до следующего
/// запуска помощника; перейти на job object, если это станет мешать.
async fn kill_stale(pid_file: &Path) {
    let Ok(pid) = tokio::fs::read_to_string(pid_file).await else {
        return;
    };
    let Ok(pid) = pid.trim().parse::<u32>() else {
        return;
    };
    if cfg!(windows) {
        // Фильтр по имени образа: чужой процесс с тем же PID не трогаем.
        let _ = quiet(Command::new("taskkill"))
            .args([
                "/F",
                "/FI",
                &format!("PID eq {pid}"),
                "/FI",
                "IMAGENAME eq llama-server.exe",
            ])
            .status()
            .await;
    }
    let _ = tokio::fs::remove_file(pid_file).await;
}

/// Команда без окна консоли.
fn quiet(mut command: Command) -> Command {
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommends_strongest_model_that_fits() {
        assert_eq!(recommended(Some(12_227)).id, "qwen3-14b");
        assert_eq!(recommended(Some(8_192)).id, "qwen3-8b");
        assert_eq!(recommended(Some(4_096)).id, "qwen3-4b");
        assert_eq!(recommended(None).id, "qwen3-4b");
    }

    #[tokio::test]
    async fn download_rejects_wrong_checksum() {
        use axum::{Router, routing::get};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let app = Router::new().route("/f.bin", get(|| async { "hello" }));
            axum::serve(listener, app).await.expect("serve");
        });
        let url: &'static str = Box::leak(format!("http://{addr}/f.bin").into_boxed_str());
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("f.bin");
        let http = reqwest::Client::new();
        let wrong = Artifact {
            url,
            sha256: "00",
            size: 5,
        };
        assert!(matches!(
            download(&http, &wrong, &target, |_| {}).await,
            Err(AssistantError::Checksum(_))
        ));
        assert!(!target.exists());
        let right = Artifact {
            url,
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            size: 5,
        };
        download(&http, &right, &target, |_| {})
            .await
            .expect("download");
        assert_eq!(std::fs::read(&target).expect("read"), b"hello");
    }
}
