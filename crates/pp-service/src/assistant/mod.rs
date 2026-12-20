//! Встроенный ИИ-помощник: локальная модель в `llama-server` и агент поверх
//! сервисов ядра. Ничего не уходит с ПК, кроме скачивания движка и модели.

pub mod actions;
pub mod agent;
pub mod engine;
pub mod memory;

pub use pp_store::memory::Fact;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;
use tokio::sync::OnceCell;

pub use agent::{ChatReply, ChatTurn, PendingView, ToolContext};
use engine::{EngineBuild, MODELS, ModelInfo, Server, VULKAN, WHISPER};

/// Ошибка помощника.
#[derive(Debug, Error)]
pub enum AssistantError {
    /// Платформа не поддерживается.
    #[error("помощник пока доступен только в Windows")]
    Unsupported,
    /// Неизвестная модель.
    #[error("неизвестная модель: {0}")]
    UnknownModel(String),
    /// Модель или движок не скачаны.
    #[error("модель не установлена")]
    NotInstalled,
    /// Уже идёт скачивание.
    #[error("скачивание уже идёт")]
    Busy,
    /// Неверный запрос.
    #[error("{0}")]
    Invalid(String),
    /// Ошибка сети при скачивании.
    #[error("не удалось скачать: {0}")]
    Download(String),
    /// Файл не совпал с контрольной суммой.
    #[error("файл {0} повреждён или подменён: контрольная сумма не совпала")]
    Checksum(String),
    /// Движок не установился или не запустился.
    #[error("{0}")]
    Install(String),
    /// Ошибка обращения к модели.
    #[error("модель не ответила: {0}")]
    Model(String),
    /// Модель зациклилась на вызовах инструментов.
    #[error("помощник не смог закончить ответ, попробуйте переформулировать")]
    TooManySteps,
    /// Подтверждение не найдено или устарело.
    #[error("действие уже выполнено, отклонено или устарело")]
    Expired,
    /// Подтверждённое действие не выполнилось.
    #[error("не удалось выполнить: {0}")]
    Action(String),
    /// Ошибка файловой системы.
    #[error("ошибка файловой системы: {0}")]
    Io(#[from] std::io::Error),

    #[error("ошибка хранилища: {0}")]
    Store(#[from] pp_store::StoreError),
}

/// Что сейчас делает помощник.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum Phase {
    /// Ничего.
    #[default]
    Idle,
    /// Скачивание.
    Downloading {
        /// Скачано байтов.
        done: u64,
        /// Всего байтов.
        total: u64,
    },
    /// Загрузка модели в память.
    Starting,
    /// Последняя ошибка.
    Failed {
        /// Текст ошибки.
        message: String,
    },
}

/// Модель в состоянии помощника.
#[derive(Debug, Clone, Serialize)]
pub struct ModelView {
    /// Модель.
    #[serde(flatten)]
    pub info: ModelInfo,
    /// Размер файла, байты.
    pub size: u64,
    /// Скачана ли.
    pub installed: bool,
}

/// Состояние помощника для интерфейса.
#[derive(Debug, Clone, Serialize)]
pub struct AssistantStatus {
    /// Поддерживается ли платформа.
    pub supported: bool,
    /// Видеопамять NVIDIA, МиБ.
    pub vram_mib: Option<u32>,
    /// Рекомендуемая модель.
    pub recommended: &'static str,
    /// Каталог моделей.
    pub models: Vec<ModelView>,
    /// Модель, загруженная в память.
    pub running: Option<&'static str>,
    /// Установлено ли распознавание речи.
    pub voice_installed: bool,
    /// Текущая фаза.
    #[serde(flatten)]
    pub phase: Phase,
}

/// Сервис помощника.
#[derive(Debug, Clone)]
pub struct AssistantService {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    root: PathBuf,
    http: reqwest::Client,
    tools: ToolContext,
    phase: Mutex<Phase>,
    server: tokio::sync::Mutex<Option<Server>>,
    vram: OnceCell<Option<u32>>,
    pending: Mutex<HashMap<String, (actions::Proposal, Instant)>>,
    voice: tokio::sync::Mutex<()>,
}

/// Предел записи: минута WAV 16 кГц моно 16 бит.
pub const MAX_WAV_BYTES: usize = 44 + 16_000 * 2 * 60;

/// Принимает только WAV не длиннее минуты.
fn check_wav(wav: &[u8]) -> Result<(), AssistantError> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err(AssistantError::Invalid("нужен WAV-файл".into()));
    }
    if wav.len() > MAX_WAV_BYTES {
        return Err(AssistantError::Invalid("запись длиннее минуты".into()));
    }
    Ok(())
}

/// Сколько живёт неподтверждённое действие.
const PENDING_TTL: Duration = Duration::from_secs(600);

impl AssistantService {
    /// Создаёт сервис; файлы помощника лежат в `root`.
    #[must_use]
    pub fn new(root: PathBuf, tools: ToolContext) -> Self {
        Self {
            inner: Arc::new(Inner {
                root,
                http: reqwest::Client::new(),
                tools,
                phase: Mutex::new(Phase::Idle),
                server: tokio::sync::Mutex::new(None),
                vram: OnceCell::new(),
                pending: Mutex::new(HashMap::new()),
                voice: tokio::sync::Mutex::new(()),
            }),
        }
    }

    fn set_phase(&self, phase: Phase) {
        *self
            .inner
            .phase
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = phase;
    }

    fn engine_exe(&self) -> PathBuf {
        engine::server_exe(&engine::engine_dir(&self.inner.root, &VULKAN))
    }

    /// Состояние помощника.
    pub async fn status(&self) -> AssistantStatus {
        let vram = *self.inner.vram.get_or_init(engine::nvidia_vram_mib).await;
        let engine_ready = self.engine_exe().exists();
        let models = MODELS
            .iter()
            .map(|info| ModelView {
                info: *info,
                size: info.file.size,
                installed: engine_ready
                    && std::fs::metadata(engine::model_path(&self.inner.root, info))
                        .is_ok_and(|meta| meta.len() == info.file.size),
            })
            .collect();
        let running = self
            .inner
            .server
            .try_lock()
            .ok()
            .and_then(|server| server.as_ref().map(|server| server.model));
        AssistantStatus {
            supported: cfg!(windows),
            vram_mib: vram,
            recommended: engine::recommended(vram).id,
            models,
            running,
            voice_installed: self.voice_ready(),
            phase: self
                .inner
                .phase
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        }
    }

    fn voice_ready(&self) -> bool {
        let root = &self.inner.root;
        engine::whisper_exe(root).exists()
            && std::fs::metadata(engine::voice_model_path(root))
                .is_ok_and(|meta| meta.len() == engine::VOICE_MODEL.size)
    }

    /// Начинает скачивание движка и модели в фоне.
    pub fn install(&self, model_id: &str) -> Result<(), AssistantError> {
        let model =
            engine::model(model_id).ok_or_else(|| AssistantError::UnknownModel(model_id.into()))?;
        let root = &self.inner.root;
        self.install_files(
            &VULKAN,
            self.engine_exe(),
            (model.file, engine::model_path(root, model)),
        )
    }

    /// Начинает скачивание распознавания речи в фоне.
    pub fn install_voice(&self) -> Result<(), AssistantError> {
        let root = &self.inner.root;
        self.install_files(
            &WHISPER,
            engine::whisper_exe(root),
            (engine::VOICE_MODEL, engine::voice_model_path(root)),
        )
    }

    fn install_files(
        &self,
        build: &'static EngineBuild,
        exe: PathBuf,
        model: (engine::Artifact, PathBuf),
    ) -> Result<(), AssistantError> {
        if !cfg!(windows) {
            return Err(AssistantError::Unsupported);
        }
        {
            let mut phase = self
                .inner
                .phase
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if matches!(*phase, Phase::Downloading { .. } | Phase::Starting) {
                return Err(AssistantError::Busy);
            }
            *phase = Phase::Downloading { done: 0, total: 0 };
        }
        let service = self.clone();
        tokio::spawn(async move {
            let phase = match service.download_all(build, &exe, model).await {
                Ok(()) => Phase::Idle,
                Err(error) => {
                    tracing::warn!(%error, "assistant install failed");
                    Phase::Failed {
                        message: error.to_string(),
                    }
                }
            };
            service.set_phase(phase);
        });
        Ok(())
    }

    async fn download_all(
        &self,
        build: &'static EngineBuild,
        exe: &std::path::Path,
        model: (engine::Artifact, PathBuf),
    ) -> Result<(), AssistantError> {
        let root = &self.inner.root;
        let mut files: Vec<(engine::Artifact, PathBuf)> = Vec::new();
        if !exe.exists() {
            for archive in build.archives {
                files.push((*archive, engine::archive_path(root, archive)));
            }
        }
        files.push(model);
        let total: u64 = files.iter().map(|(artifact, _)| artifact.size).sum();
        let mut before = 0;
        for (artifact, path) in &files {
            engine::download(&self.inner.http, artifact, path, |done| {
                self.set_phase(Phase::Downloading {
                    done: before + done,
                    total,
                });
            })
            .await?;
            before += artifact.size;
        }
        if !exe.exists() {
            let dir = engine::engine_dir(root, build);
            for archive in build.archives {
                let path = engine::archive_path(root, archive);
                engine::unpack(&path, &dir).await?;
                let _ = tokio::fs::remove_file(path).await;
            }
            if !exe.exists() {
                return Err(AssistantError::Install(
                    "в архиве нет нужного исполняемого файла".into(),
                ));
            }
        }
        Ok(())
    }

    /// Отвечает на переписку, при необходимости загрузив модель в память.
    pub async fn chat(
        &self,
        model_id: &str,
        history: &[ChatTurn],
    ) -> Result<ChatReply, AssistantError> {
        agent::validate(history)?;
        let model =
            engine::model(model_id).ok_or_else(|| AssistantError::UnknownModel(model_id.into()))?;
        let endpoint = self.ensure_server(model).await?;
        let mut reply =
            agent::converse(&self.inner.http, &endpoint, history, &self.inner.tools).await?;
        let mut pending = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        pending.retain(|_, (_, created)| created.elapsed() < PENDING_TTL);
        for proposal in std::mem::take(&mut reply.proposals) {
            let id: String = rand::random::<[u8; 16]>()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            reply.pending.push(PendingView {
                id: id.clone(),
                summary: proposal.summary.clone(),
            });
            pending.insert(id, (proposal, Instant::now()));
        }
        Ok(reply)
    }

    /// Выполняет или отклоняет предложенное действие; каждое — один раз.
    ///
    /// Вызывается только из интерфейса: у модели нет инструмента подтверждения.
    pub async fn confirm(&self, id: &str, approve: bool) -> Result<String, AssistantError> {
        let entry = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        let Some((proposal, created)) = entry else {
            return Err(AssistantError::Expired);
        };
        if created.elapsed() >= PENDING_TTL {
            return Err(AssistantError::Expired);
        }
        if !approve {
            return Ok(format!("Отклонено: {}", proposal.summary));
        }
        actions::execute(proposal.action, &self.inner.tools)
            .await
            .map_err(AssistantError::Action)?;
        crate::record_soft(
            &self.inner.tools.pool,
            "assistant_action",
            &format!("помощник: {}", proposal.summary),
            &serde_json::json!({"summary": proposal.summary}),
        )
        .await;
        Ok(format!("Выполнено: {}", proposal.summary))
    }

    async fn ensure_server(
        &self,
        model: &'static ModelInfo,
    ) -> Result<agent::Endpoint, AssistantError> {
        let mut slot = self.inner.server.lock().await;
        if let Some(server) = slot.as_mut()
            && server.model == model.id
            && server.alive()
        {
            return Ok(agent::Endpoint {
                base: server.base.clone(),
                key: server.key.clone(),
            });
        }
        if let Some(old) = slot.take() {
            old.stop().await;
        }
        let exe = self.engine_exe();
        if !exe.exists() || !engine::model_path(&self.inner.root, model).exists() {
            return Err(AssistantError::NotInstalled);
        }
        self.set_phase(Phase::Starting);
        let started = engine::start(&self.inner.root, &exe, model, &self.inner.http).await;
        self.set_phase(match &started {
            Ok(_) => Phase::Idle,
            Err(error) => Phase::Failed {
                message: error.to_string(),
            },
        });
        let server = started?;
        let endpoint = agent::Endpoint {
            base: server.base.clone(),
            key: server.key.clone(),
        };
        *slot = Some(server);
        Ok(endpoint)
    }

    /// Распознаёт речь из WAV (16 кГц, моно, 16 бит), не дольше минуты.
    pub async fn transcribe(&self, wav: &[u8]) -> Result<String, AssistantError> {
        if !self.voice_ready() {
            return Err(AssistantError::NotInstalled);
        }
        check_wav(wav)?;
        // Одно распознавание за раз: оно занимает все ядра процессора.
        let _turn = self.inner.voice.lock().await;
        let dir = self.inner.root.join("voice");
        tokio::fs::create_dir_all(&dir).await?;
        let file = dir.join(format!("{:016x}.wav", rand::random::<u64>()));
        tokio::fs::write(&file, wav).await?;
        let text = engine::transcribe(&self.inner.root, &file).await;
        // Звук не хранится: файл удаляется сразу после распознавания.
        let _ = tokio::fs::remove_file(&file).await;
        text
    }

    /// Всё, что помощник запомнил, сначала новое.
    pub async fn memory(&self) -> Result<Vec<pp_store::memory::Fact>, AssistantError> {
        Ok(pp_store::memory::list(&self.inner.tools.pool).await?)
    }

    /// Запоминает факт вручную.
    pub async fn remember(&self, text: &str) -> Result<(), AssistantError> {
        let text = memory::normalize(text)?;
        Ok(pp_store::memory::add(&self.inner.tools.pool, &text).await?)
    }

    /// Исправляет факт.
    pub async fn edit_fact(&self, id: i64, text: &str) -> Result<(), AssistantError> {
        let text = memory::normalize(text)?;
        if pp_store::memory::update(&self.inner.tools.pool, id, &text).await? {
            Ok(())
        } else {
            Err(AssistantError::Invalid("факт не найден".into()))
        }
    }

    /// Забывает один факт или, без `id`, всё.
    pub async fn forget(&self, id: Option<i64>) -> Result<(), AssistantError> {
        let pool = &self.inner.tools.pool;
        match id {
            Some(id) => {
                pp_store::memory::delete(pool, id).await?;
            }
            None => pp_store::memory::clear(pool).await?,
        }
        Ok(())
    }

    /// Выгружает модель из памяти.
    pub async fn stop(&self) {
        if let Some(server) = self.inner.server.lock().await.take() {
            server.stop().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_short_wav_is_accepted() {
        let mut wav = b"RIFF\0\0\0\0WAVE".to_vec();
        wav.resize(44 + 32_000, 0);
        assert!(check_wav(&wav).is_ok());
        assert!(check_wav(b"not audio at all, definitely not a wav file....").is_err());
        wav.resize(MAX_WAV_BYTES + 1, 0);
        assert!(check_wav(&wav).is_err());
    }

    #[tokio::test]
    async fn confirmation_is_one_time_and_decline_does_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let pool = pp_store::connect(&dir.path().join("studio.sqlite3"))
            .await
            .expect("connect");
        pp_store::migrate(&pool).await.expect("migrate");
        let spools = crate::SpoolService::new(pool.clone());
        let system = crate::SystemService::new(
            pool.clone(),
            crate::SystemDescriptor {
                data_dir: String::new(),
                log_dir: String::new(),
                db_path: String::new(),
                is_desktop: false,
                started_at: chrono::Utc::now(),
                app_version: "test".into(),
                build_target: "test".into(),
            },
        );
        let service = AssistantService::new(
            dir.path().join("assistant"),
            ToolContext {
                spools: spools.clone(),
                system,
                printers: None,
                lab: crate::LabService::new(pool.clone()),
                pool,
            },
        );
        let input: pp_domain::SpoolInput = serde_json::from_value(serde_json::json!({
            "manufacturer": "eSun", "name": "PLA+", "material": "pla",
            "color_hex": "#000000", "nominal_weight_g": 1000, "remaining_weight_g": 1000
        }))
        .expect("input");
        let add = |id: &str| {
            service.inner.pending.lock().expect("lock").insert(
                id.to_owned(),
                (
                    actions::Proposal {
                        action: actions::Action::AddSpool(input.clone()),
                        summary: "Добавить катушку".into(),
                    },
                    Instant::now(),
                ),
            );
        };
        add("decline");
        service.confirm("decline", false).await.expect("declined");
        assert_eq!(spools.list().await.expect("list").items.len(), 0);

        add("approve");
        service.confirm("approve", true).await.expect("approved");
        assert_eq!(spools.list().await.expect("list").items.len(), 1);
        assert!(matches!(
            service.confirm("approve", true).await,
            Err(AssistantError::Expired)
        ));
        assert!(matches!(
            service.confirm("forged", true).await,
            Err(AssistantError::Expired)
        ));
        assert_eq!(spools.list().await.expect("list").items.len(), 1);
    }
}
