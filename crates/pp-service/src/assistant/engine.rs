//! Движок локальной модели: скачивание, проверка и запуск `llama-server`.
//!
//! Движок и модель скачиваются по закреплённым адресам и сверяются с SHA-256,
//! процесс слушает только `127.0.0.1` со случайным ключом.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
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

/// Каталог моделей речи: Whisper (MIT); первая — рекомендуемая.
pub const VOICES: &[ModelInfo] = &[
    ModelInfo {
        id: "whisper-turbo",
        label: "Whisper Turbo",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
            sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            size: 574_041_195,
        },
    },
    ModelInfo {
        id: "whisper-large",
        label: "Whisper Large v3",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-q5_0.bin",
            sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1",
            size: 1_081_140_203,
        },
    },
    ModelInfo {
        id: "whisper-turbo-q8",
        label: "Whisper Turbo HQ",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin",
            sha256: "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1",
            size: 874_188_075,
        },
    },
    ModelInfo {
        id: "whisper-medium",
        label: "Whisper Medium",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium-q5_0.bin",
            sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
            size: 539_212_467,
        },
    },
    ModelInfo {
        id: "whisper-small",
        label: "Whisper Small",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
            sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
            size: 190_085_487,
        },
    },
    ModelInfo {
        id: "whisper-base",
        label: "Whisper Base",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin",
            sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
            size: 59_707_625,
        },
    },
];

/// Исполняемый файл распознавания.
#[must_use]
pub fn whisper_exe(root: &Path) -> PathBuf {
    root.join("engine")
        .join("whisper-b5907")
        .join("Release")
        .join("whisper-cli.exe")
}

/// Распознаёт русскую речь из WAV-файла.
pub async fn transcribe(root: &Path, model: &Path, wav: &Path) -> Result<String, AssistantError> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |count| count.get().min(8))
        .to_string();
    let output = quiet(Command::new(whisper_exe(root)))
        .arg("-m")
        .arg(model)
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

/// Каталог моделей чата, квантование Q4_K_M.
///
/// Рекомендуется первая, что помещается в видеопамять: после третьей (ей
/// хватает любой) идут варианты на выбор. Id и имена файлов не меняются:
/// по ним находятся уже скачанные модели.
pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "qwen3.5-9b",
        label: "Qwen3.5 9B",
        min_vram_mib: 7_500,
        file: Artifact {
            url: "https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/main/Qwen3.5-9B-Q4_K_M.gguf",
            sha256: "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
            size: 5_680_522_464,
        },
    },
    ModelInfo {
        id: "qwen3.5-4b",
        label: "Qwen3.5 4B",
        min_vram_mib: 4_000,
        file: Artifact {
            url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf",
            sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
            size: 2_740_937_888,
        },
    },
    ModelInfo {
        id: "qwen3.5-2b",
        label: "Qwen3.5 2B",
        min_vram_mib: 0,
        file: Artifact {
            url: "https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/main/Qwen3.5-2B-Q4_K_M.gguf",
            sha256: "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
            size: 1_280_835_840,
        },
    },
    ModelInfo {
        id: "gpt-oss-20b",
        label: "GPT-OSS 20B",
        min_vram_mib: 14_000,
        file: Artifact {
            url: "https://huggingface.co/unsloth/gpt-oss-20b-GGUF/resolve/main/gpt-oss-20b-Q4_K_M.gguf",
            sha256: "c27536640e410032865dc68781d80a08b98f8db5e93575919af8ccc0568aeb4f",
            size: 11_624_759_488,
        },
    },
    ModelInfo {
        id: "gemma4-12b",
        label: "Gemma 4 12B",
        min_vram_mib: 9_500,
        file: Artifact {
            url: "https://huggingface.co/unsloth/gemma-4-12b-it-GGUF/resolve/main/gemma-4-12b-it-Q4_K_M.gguf",
            sha256: "0a270ec9fe6b34f4a0d33992b6135117b484ebc4766ab76b51d4ae8c457e4c42",
            size: 7_121_861_440,
        },
    },
    ModelInfo {
        id: "gemma4-e4b",
        label: "Gemma 4 E4B",
        min_vram_mib: 6_500,
        file: Artifact {
            url: "https://huggingface.co/unsloth/gemma-4-E4B-it-GGUF/resolve/main/gemma-4-E4B-it-Q4_K_M.gguf",
            sha256: "85a896a047553e842f25297ee5b031d64ff30147d9c4af17b1e4b394cd1fab87",
            size: 4_977_171_584,
        },
    },
    ModelInfo {
        id: "t-lite-2.1",
        label: "T-lite 2.1 8B",
        min_vram_mib: 7_000,
        file: Artifact {
            url: "https://huggingface.co/t-tech/T-lite-it-2.1-GGUF/resolve/main/T-lite-it-2.1-Q4_K_M.gguf",
            sha256: "68c75f5940c36baca18113058ad3d55f6d1d3e1123a8053bb4bba8481805c960",
            size: 5_027_750_240,
        },
    },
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
        min_vram_mib: 4_000,
        file: Artifact {
            url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/main/Qwen3-4B-Q4_K_M.gguf",
            sha256: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
            size: 2_497_280_256,
        },
    },
];

/// Модель чата или речи по идентификатору.
#[must_use]
pub fn model(id: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().chain(VOICES).find(|model| model.id == id)
}

/// Лучшая модель, которая помещается в видеопамять.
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

/// Скачивает файл с проверкой размера и SHA-256; готовый файл не качается снова,
/// а прерванная загрузка продолжается с места обрыва.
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
    let mut hasher = Sha256::new();
    let mut done = hash_partial(&partial, &mut hasher).await?;
    progress(done.min(artifact.size));
    // Файл мог скачаться целиком, но не переименоваться: запрос уже не нужен.
    if done < artifact.size {
        let network = |error: reqwest::Error| AssistantError::Download(error.to_string());
        let mut request = http.get(artifact.url);
        if done > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={done}-"));
        }
        let mut response = request.send().await.map_err(network)?;
        if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            // Остаток не от этого файла: следующая попытка начнёт с начала.
            tokio::fs::remove_file(&partial).await?;
        }
        response = response.error_for_status().map_err(network)?;
        let resumed = response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        if !resumed {
            hasher = Sha256::new();
            done = 0;
        }
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&partial)
            .await?;
        let mut broken = None;
        while done <= artifact.size {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    done += chunk.len() as u64;
                    hasher.update(&chunk);
                    file.write_all(&chunk).await?;
                    progress(done.min(artifact.size));
                }
                Ok(None) => break,
                Err(error) => {
                    broken = Some(network(error));
                    break;
                }
            }
        }
        file.flush().await?;
        if let Some(error) = broken {
            return Err(error);
        }
        if done < artifact.size {
            return Err(AssistantError::Download(
                "соединение закрылось раньше конца файла".into(),
            ));
        }
    }
    if done != artifact.size || hex(&hasher.finalize()) != artifact.sha256 {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(AssistantError::Checksum(file_name(artifact.url).to_owned()));
    }
    tokio::fs::rename(&partial, target).await?;
    Ok(())
}

/// Учитывает в сумме уже скачанную часть и возвращает её размер.
async fn hash_partial(path: &Path, hasher: &mut Sha256) -> Result<u64, AssistantError> {
    let mut file = match tokio::fs::File::open(path).await {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };
    let mut buffer = vec![0; 1024 * 1024];
    let mut size = 0;
    loop {
        let count = file.read(&mut buffer).await?;
        if count == 0 {
            return Ok(size);
        }
        hasher.update(&buffer[..count]);
        size += count as u64;
    }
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
    pub model: String,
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

/// Контекст 16K в той же видеопамяти, что 8K без сжатия кэша.
const TUNED: &[&str] = &[
    "-c", "16384", "-np", "1", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0",
];
/// Настройки, с которыми запускается любая модель.
const PLAIN: &[&str] = &["-c", "8192", "-np", "1"];

/// Запускает `llama-server`; модель без сжатого кэша — с простыми настройками.
pub async fn start(
    root: &Path,
    exe: &Path,
    id: &str,
    model: &Path,
    http: &reqwest::Client,
) -> Result<Server, AssistantError> {
    match launch(root, exe, id, model, http, TUNED).await {
        Err(AssistantError::Install(message)) => {
            tracing::warn!(%message, model = id, "retrying the model with plain settings");
            launch(root, exe, id, model, http, PLAIN).await
        }
        other => other,
    }
}

async fn launch(
    root: &Path,
    exe: &Path,
    id: &str,
    model: &Path,
    http: &reqwest::Client,
    tuning: &[&str],
) -> Result<Server, AssistantError> {
    let pid_file = root.join("llama-server.pid");
    kill_stale(&pid_file).await;
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))?
        .local_addr()?
        .port();
    let key = hex(&rand::random::<[u8; 24]>());
    let child = quiet(Command::new(exe))
        .arg("-m")
        .arg(model)
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .args(["--api-key", &key])
        // --jinja включает шаблон модели с вызовом инструментов.
        .args(["--jinja", "-ngl", "999", "--no-webui"])
        .args(tuning)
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
        model: id.to_owned(),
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
    fn recommends_best_model_that_fits() {
        assert_eq!(recommended(Some(24_000)).id, "qwen3.5-9b");
        assert_eq!(recommended(Some(7_700)).id, "qwen3.5-9b");
        assert_eq!(recommended(Some(5_000)).id, "qwen3.5-4b");
        assert_eq!(recommended(None).id, "qwen3.5-2b");
    }

    #[test]
    fn catalog_ids_and_files_are_unique() {
        let all: Vec<_> = MODELS.iter().chain(VOICES).collect();
        let ids: std::collections::HashSet<_> = all.iter().map(|model| model.id).collect();
        let files: std::collections::HashSet<_> =
            all.iter().map(|model| file_name(model.file.url)).collect();
        assert_eq!((ids.len(), files.len()), (all.len(), all.len()));
        assert!(all.iter().all(|model| model.file.sha256.len() == 64));
        // Файлы, которые уже скачаны версией 0.7.0.
        assert!(files.contains("Qwen3-8B-Q4_K_M.gguf"));
        assert!(files.contains("ggml-large-v3-turbo-q5_0.bin"));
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

    /// Сервер файла `hello`: запоминает заголовки `Range`, на которые ответил.
    async fn file_server(
        ranges: bool,
    ) -> (Artifact, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use axum::http::{HeaderMap, StatusCode};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        let answer = move |headers: HeaderMap| {
            let range = headers
                .get("range")
                .map(|value| value.to_str().expect("text").to_owned());
            log.lock()
                .expect("log")
                .push(range.clone().unwrap_or_default());
            let from = range.filter(|_| ranges).and_then(|range| {
                range
                    .strip_prefix("bytes=")?
                    .strip_suffix('-')?
                    .parse::<usize>()
                    .ok()
            });
            std::future::ready(match from {
                Some(from) => (StatusCode::PARTIAL_CONTENT, &"hello"[from..]),
                None => (StatusCode::OK, "hello"),
            })
        };
        tokio::spawn(async move {
            let app = axum::Router::new().route("/f.bin", axum::routing::get(answer));
            axum::serve(listener, app).await.expect("serve");
        });
        let artifact = Artifact {
            url: Box::leak(format!("http://{addr}/f.bin").into_boxed_str()),
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            size: 5,
        };
        (artifact, asked)
    }

    #[tokio::test]
    async fn download_continues_from_the_partial_file() {
        // Что уже на диске, умеет ли сервер Range, какие запросы ожидаются.
        let cases: [(&str, bool, &[&str]); 3] = [
            ("he", true, &["bytes=2-"]),
            ("he", false, &["bytes=2-"]),
            ("hello", true, &[]),
        ];
        for (partial, ranges, expected) in cases {
            let (artifact, asked) = file_server(ranges).await;
            let dir = tempfile::tempdir().expect("tempdir");
            let target = dir.path().join("f.bin");
            std::fs::write(dir.path().join("f.part"), partial).expect("partial");
            download(&reqwest::Client::new(), &artifact, &target, |_| {})
                .await
                .expect("download");
            assert_eq!(std::fs::read(&target).expect("read"), b"hello");
            assert_eq!(*asked.lock().expect("log"), expected);
            assert!(!dir.path().join("f.part").exists());
        }
    }

    #[tokio::test]
    async fn damaged_partial_file_is_dropped_and_retried() {
        let (artifact, asked) = file_server(true).await;
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("f.bin");
        std::fs::write(dir.path().join("f.part"), "XX").expect("partial");
        let http = reqwest::Client::new();
        assert!(matches!(
            download(&http, &artifact, &target, |_| {}).await,
            Err(AssistantError::Checksum(_))
        ));
        download(&http, &artifact, &target, |_| {})
            .await
            .expect("second attempt");
        assert_eq!(std::fs::read(&target).expect("read"), b"hello");
        assert_eq!(*asked.lock().expect("log"), ["bytes=2-", ""]);
    }

    #[tokio::test]
    async fn broken_download_keeps_what_was_received() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut request = [0; 1024];
            let _ = socket.read(&mut request).await;
            // Обещано пять байтов, пришло два, соединение закрыто.
            let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhe";
            socket.write_all(answer).await.expect("answer");
            socket.shutdown().await.expect("close");
        });
        let artifact = Artifact {
            url: Box::leak(format!("http://{addr}/f.bin").into_boxed_str()),
            sha256: "00",
            size: 5,
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let result = download(
            &reqwest::Client::new(),
            &artifact,
            &dir.path().join("f.bin"),
            |_| {},
        )
        .await;
        assert!(matches!(result, Err(AssistantError::Download(_))));
        let kept = std::fs::read(dir.path().join("f.part")).expect("kept");
        assert_eq!(kept, b"he");
    }
}
