//! Встроенный ИИ-помощник: локальная модель в `llama-server` и агент поверх
//! сервисов ядра. Ничего не уходит с ПК, кроме скачивания движка и модели.

pub mod actions;
pub mod agent;
pub mod engine;
pub mod memory;
pub mod models;

pub use pp_store::memory::{Episode, Fact};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;
use tokio::sync::OnceCell;

pub use agent::{ChatReply, ChatTurn, PendingView, ToolContext};
use engine::{EngineBuild, MODELS, Server, VOICES, VULKAN, WHISPER};
use models::{Found, Kind, Settings};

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
    /// Идентификатор.
    pub id: String,
    /// Название.
    pub label: String,
    /// Сколько видеопамяти нужно, МиБ; ноль — неизвестно.
    pub min_vram_mib: u32,
    /// Размер файла, байты.
    pub size: u64,
    /// Есть ли файл на этом ПК.
    pub installed: bool,
    /// Чужая программа или папка, где лежит файл; пусто — скачан помощником.
    pub source: Option<String>,
    #[serde(skip)]
    path: PathBuf,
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
    /// Модели чата: каталог и найденные на ПК.
    pub models: Vec<ModelView>,
    /// Модели речи.
    pub voices: Vec<ModelView>,
    /// Выбранная модель чата, если она есть на ПК.
    pub model: Option<String>,
    /// Выбранная модель речи, если она есть на ПК.
    pub voice: Option<String>,
    /// Скачан ли движок чата.
    pub engine_ready: bool,
    /// Скачан ли движок речи.
    pub voice_engine_ready: bool,
    /// Модель, загруженная в память.
    pub running: Option<String>,
    /// Папки, которые указал пользователь.
    pub folders: Vec<PathBuf>,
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
    pending: Mutex<HashMap<String, Pending>>,
    settings: Mutex<Settings>,
    found: tokio::sync::RwLock<Option<Vec<Found>>>,
    voice: tokio::sync::Mutex<()>,
}

/// Действие, ждущее «Разрешить».
#[derive(Debug)]
struct Pending {
    proposal: actions::Proposal,
    created: Instant,
    episode: Option<i64>,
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
        let settings = Mutex::new(Settings::load(&root));
        Self {
            inner: Arc::new(Inner {
                root,
                http: reqwest::Client::new(),
                tools,
                phase: Mutex::new(Phase::Idle),
                server: tokio::sync::Mutex::new(None),
                vram: OnceCell::new(),
                pending: Mutex::new(HashMap::new()),
                settings,
                found: tokio::sync::RwLock::new(None),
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

    fn settings(&self) -> Settings {
        self.inner
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<(), AssistantError> {
        let mut settings = self
            .inner
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        change(&mut settings);
        Ok(settings.save(&self.inner.root)?)
    }

    /// Модели, найденные в других программах; первый вызов просматривает папки.
    async fn found(&self) -> Vec<Found> {
        if let Some(found) = self.inner.found.read().await.as_ref() {
            return found.clone();
        }
        self.scan().await
    }

    /// Ищет уже скачанные модели заново.
    async fn scan(&self) -> Vec<Found> {
        let mut folders = models::known_folders();
        for folder in self.settings().folders {
            folders.push((folder.to_string_lossy().into_owned(), folder));
        }
        let own = self.inner.root.clone();
        let found = tokio::task::spawn_blocking(move || {
            let mut found = models::scan(&folders);
            found.retain(|model| !model.path.starts_with(&own));
            found
        })
        .await
        .unwrap_or_default();
        *self.inner.found.write().await = Some(found.clone());
        found
    }

    /// Каталог и найденное одним списком.
    async fn list(&self, kind: Kind) -> Vec<ModelView> {
        let catalog = match kind {
            Kind::Chat => MODELS,
            Kind::Voice => VOICES,
        };
        let mut found = self.found().await;
        found.retain(|model| model.kind == kind);
        let mut list: Vec<ModelView> = catalog
            .iter()
            .map(|info| {
                let own = engine::model_path(&self.inner.root, info);
                let has_own =
                    std::fs::metadata(&own).is_ok_and(|meta| meta.len() == info.file.size);
                // Тот же файл в другой программе: размер до байта совпадает.
                let twin = found
                    .iter()
                    .position(|model| model.size == info.file.size)
                    .map(|index| found.remove(index))
                    .filter(|_| !has_own);
                ModelView {
                    id: info.id.into(),
                    label: info.label.into(),
                    min_vram_mib: info.min_vram_mib,
                    size: info.file.size,
                    installed: has_own || twin.is_some(),
                    source: twin.as_ref().map(|model| model.source.clone()),
                    path: twin.map_or(own, |model| model.path),
                }
            })
            .collect();
        list.extend(found.into_iter().map(|model| ModelView {
            id: model.id,
            label: model.label,
            min_vram_mib: 0,
            size: model.size,
            installed: true,
            source: Some(model.source),
            path: model.path,
        }));
        list
    }

    /// Модель по идентификатору, чат или речь.
    async fn find(&self, id: &str) -> Result<(Kind, ModelView), AssistantError> {
        for kind in [Kind::Chat, Kind::Voice] {
            if let Some(view) = self.list(kind).await.into_iter().find(|view| view.id == id) {
                return Ok((kind, view));
            }
        }
        Err(AssistantError::UnknownModel(id.into()))
    }

    /// Состояние помощника.
    pub async fn status(&self) -> AssistantStatus {
        let vram = *self.inner.vram.get_or_init(engine::nvidia_vram_mib).await;
        let recommended = engine::recommended(vram).id;
        let settings = self.settings();
        let models = self.list(Kind::Chat).await;
        let voices = self.list(Kind::Voice).await;
        let running = self
            .inner
            .server
            .try_lock()
            .ok()
            .and_then(|server| server.as_ref().map(|server| server.model.clone()));
        AssistantStatus {
            supported: cfg!(windows),
            vram_mib: vram,
            recommended,
            model: chosen(&models, settings.chat.as_deref(), recommended),
            voice: chosen(&voices, settings.voice.as_deref(), VOICES[0].id),
            models,
            voices,
            engine_ready: self.engine_exe().exists(),
            voice_engine_ready: engine::whisper_exe(&self.inner.root).exists(),
            running,
            folders: settings.folders,
            phase: self.phase(),
        }
    }

    fn phase(&self) -> Phase {
        self.inner
            .phase
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Запоминает выбранную модель чата или речи.
    pub async fn select(&self, id: &str) -> Result<(), AssistantError> {
        let (kind, view) = self.find(id).await?;
        if !view.installed {
            return Err(AssistantError::NotInstalled);
        }
        self.change_settings(|settings| match kind {
            Kind::Chat => settings.chat = Some(view.id),
            Kind::Voice => settings.voice = Some(view.id),
        })
    }

    /// Ищет модели на ПК заново, при желании — ещё и в указанной папке.
    pub async fn search(&self, folder: Option<&str>) -> Result<usize, AssistantError> {
        if let Some(folder) = folder.map(str::trim).filter(|text| !text.is_empty()) {
            let path = PathBuf::from(folder.trim_matches('"'));
            if !path.is_absolute() || !path.is_dir() {
                return Err(AssistantError::Invalid("такой папки нет".into()));
            }
            self.change_settings(|settings| {
                if !settings.folders.contains(&path) {
                    settings.folders.push(path);
                }
            })?;
        }
        Ok(self.scan().await.len())
    }

    /// Стирает с диска модель, которую скачал помощник.
    ///
    /// Вместе с последней моделью уходит и движок. Файлы других программ
    /// помощник не удаляет.
    pub async fn remove(&self, id: &str) -> Result<(), AssistantError> {
        let info = engine::model(id).ok_or_else(|| {
            AssistantError::Invalid(
                "этот файл принадлежит другой программе, удалите его там".into(),
            )
        })?;
        if matches!(self.phase(), Phase::Downloading { .. } | Phase::Starting) {
            return Err(AssistantError::Busy);
        }
        let voice = VOICES.iter().any(|voice| voice.id == id);
        // Замки держатся до конца: занятый процессом файл Windows не отдаст.
        let mut server = self.inner.server.lock().await;
        let _speech = self.inner.voice.lock().await;
        if server.as_ref().is_some_and(|server| server.model == id)
            && let Some(running) = server.take()
        {
            running.stop().await;
        }
        let path = engine::model_path(&self.inner.root, info);
        erase(&path).await?;
        erase(&path.with_extension("part")).await?;

        let (kind, build) = if voice {
            (Kind::Voice, &WHISPER)
        } else {
            (Kind::Chat, &VULKAN)
        };
        if self.list(kind).await.iter().all(|model| !model.installed) {
            if let Some(running) = server.take_if(|_| !voice) {
                running.stop().await;
            }
            let dir = engine::engine_dir(&self.inner.root, build);
            if dir.exists() {
                tokio::fs::remove_dir_all(dir).await.map_err(busy_file)?;
            }
        }
        Ok(())
    }

    /// Скачивает в фоне то, чего не хватает: движок, модель или и то и другое.
    pub async fn install(&self, id: &str) -> Result<(), AssistantError> {
        let (kind, view) = self.find(id).await?;
        let model = engine::model(id)
            .filter(|_| !view.installed)
            .map(|info| (info.file, view.path.clone()));
        let (build, exe) = match kind {
            Kind::Chat => (&VULKAN, self.engine_exe()),
            Kind::Voice => (&WHISPER, engine::whisper_exe(&self.inner.root)),
        };
        self.install_files(build, exe, model)?;
        self.change_settings(|settings| match kind {
            Kind::Chat => settings.chat = Some(view.id),
            Kind::Voice => settings.voice = Some(view.id),
        })
    }

    fn install_files(
        &self,
        build: &'static EngineBuild,
        exe: PathBuf,
        model: Option<(engine::Artifact, PathBuf)>,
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
        model: Option<(engine::Artifact, PathBuf)>,
    ) -> Result<(), AssistantError> {
        let root = &self.inner.root;
        let mut files: Vec<(engine::Artifact, PathBuf)> = Vec::new();
        if !exe.exists() {
            for archive in build.archives {
                files.push((*archive, engine::archive_path(root, archive)));
            }
        }
        files.extend(model);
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
        think: bool,
    ) -> Result<ChatReply, AssistantError> {
        agent::validate(history)?;
        let (kind, model) = self.find(model_id).await?;
        if kind != Kind::Chat || !model.installed {
            return Err(AssistantError::NotInstalled);
        }
        // Своя задача: отмена ответа не обрывает загрузку модели на полпути.
        let service = self.clone();
        let endpoint = tokio::spawn(async move { service.ensure_server(&model).await })
            .await
            .map_err(|error| AssistantError::Install(error.to_string()))??;
        let tools = &self.inner.tools;
        let mut reply = agent::converse(&self.inner.http, &endpoint, history, tools, think).await?;
        let question = history.last().map_or("", |turn| turn.content.as_str());
        let used: Vec<String> = reply
            .steps
            .iter()
            .filter(|step| step.ok)
            .map(|step| step.tool.clone())
            .collect();
        reply.episode =
            pp_store::memory::record(&tools.pool, question, &used, &reply.reply, &reply.facts)
                .await
                .map_err(|error| tracing::warn!(%error, "assistant experience was not recorded"))
                .ok();
        self.learn_later(endpoint, history);
        let mut pending = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        pending.retain(|_, item| item.created.elapsed() < PENDING_TTL);
        for proposal in std::mem::take(&mut reply.proposals) {
            let id: String = rand::random::<[u8; 16]>()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            reply.pending.push(PendingView {
                id: id.clone(),
                summary: proposal.summary.clone(),
            });
            pending.insert(
                id,
                Pending {
                    proposal,
                    created: Instant::now(),
                    episode: reply.episode,
                },
            );
        }
        Ok(reply)
    }

    /// Учится на разговоре в фоне, пока пользователь читает ответ.
    fn learn_later(&self, endpoint: agent::Endpoint, history: &[ChatTurn]) {
        let said = history.last().map_or("", |turn| turn.content.trim());
        // Вопросы и короткие реплики ничему не учат, а видеокарту занимают.
        if said.ends_with('?') || said.chars().count() < 15 {
            return;
        }
        let service = self.clone();
        let history = history.to_vec();
        tokio::spawn(async move {
            let inner = &service.inner;
            match agent::reflect(&inner.http, &endpoint, &history, &inner.tools).await {
                Ok(0) => {}
                Ok(count) => tracing::info!(count, "assistant learned something new"),
                Err(error) => tracing::warn!(%error, "assistant could not learn"),
            }
        });
    }

    /// Оценка ответа: 👍 закрепляет, 👎 с пояснением учит, как было правильно.
    pub async fn feedback(
        &self,
        episode: i64,
        good: bool,
        correction: Option<&str>,
    ) -> Result<(), AssistantError> {
        let correction = correction
            .filter(|text| !text.trim().is_empty())
            .map(memory::normalize)
            .transpose()?;
        let pool = &self.inner.tools.pool;
        if pp_store::memory::rate(pool, episode, good, correction.as_deref()).await? {
            Ok(())
        } else {
            Err(AssistantError::Invalid("разговор не найден".into()))
        }
    }

    /// Накопленный опыт, сначала новый.
    pub async fn experience(&self) -> Result<Vec<Episode>, AssistantError> {
        Ok(pp_store::memory::experience(&self.inner.tools.pool).await?)
    }

    /// Забывает один случай из опыта.
    pub async fn forget_episode(&self, id: i64) -> Result<(), AssistantError> {
        Ok(pp_store::memory::forget_episode(&self.inner.tools.pool, id).await?)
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
        let Some(Pending {
            proposal,
            created,
            episode,
        }) = entry
        else {
            return Err(AssistantError::Expired);
        };
        if created.elapsed() >= PENDING_TTL {
            return Err(AssistantError::Expired);
        }
        // Решение пользователя — тоже оценка: так помощник узнаёт, что предлагать.
        if let Some(episode) = episode
            && let Err(error) =
                pp_store::memory::rate(&self.inner.tools.pool, episode, approve, None).await
        {
            tracing::warn!(%error, "assistant experience was not rated");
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

    async fn ensure_server(&self, model: &ModelView) -> Result<agent::Endpoint, AssistantError> {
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
        if !exe.exists() || !model.path.exists() {
            return Err(AssistantError::NotInstalled);
        }
        self.set_phase(Phase::Starting);
        let started = engine::start(
            &self.inner.root,
            &exe,
            &model.id,
            &model.path,
            &self.inner.http,
        )
        .await;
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
        check_wav(wav)?;
        let voices = self.list(Kind::Voice).await;
        let choice = chosen(&voices, self.settings().voice.as_deref(), VOICES[0].id);
        let model = voices
            .into_iter()
            .find(|voice| Some(&voice.id) == choice.as_ref())
            .filter(|_| engine::whisper_exe(&self.inner.root).exists())
            .ok_or(AssistantError::NotInstalled)?;
        // Одно распознавание за раз: оно занимает все ядра процессора.
        let _turn = self.inner.voice.lock().await;
        let dir = self.inner.root.join("voice");
        tokio::fs::create_dir_all(&dir).await?;
        let file = dir.join(format!("{:016x}.wav", rand::random::<u64>()));
        tokio::fs::write(&file, wav).await?;
        let text = engine::transcribe(&self.inner.root, &model.path, &file).await;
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

/// Модель, которой пользоваться: выбор пользователя, рекомендация, любая.
fn chosen(models: &[ModelView], choice: Option<&str>, recommended: &str) -> Option<String> {
    let installed = |id: &str| {
        models
            .iter()
            .find(|model| model.installed && model.id == id)
    };
    choice
        .and_then(installed)
        .or_else(|| installed(recommended))
        .or_else(|| models.iter().find(|model| model.installed))
        .map(|model| model.id.clone())
}

/// Удаляет файл; отсутствующий — уже удалён.
async fn erase(path: &std::path::Path) -> Result<(), AssistantError> {
    match tokio::fs::remove_file(path).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(busy_file(error)),
        _ => Ok(()),
    }
}

fn busy_file(error: std::io::Error) -> AssistantError {
    AssistantError::Install(format!("файл не удалился, возможно, он занят: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn model_is_erased_with_engine_but_foreign_files_stay() {
        let dir = tempfile::tempdir().expect("temp dir");
        let service = service(dir.path()).await;
        let root = dir.path().join("assistant");
        let info = VOICES.last().expect("model");
        let own = engine::model_path(&root, info);
        std::fs::create_dir_all(own.parent().expect("parent")).expect("dirs");
        // Разреженный файл нужного размера вместо настоящей модели.
        let file = std::fs::File::create(&own).expect("file");
        file.set_len(info.file.size).expect("size");
        drop(file);
        let exe = engine::whisper_exe(&root);
        std::fs::create_dir_all(exe.parent().expect("parent")).expect("dirs");
        std::fs::write(&exe, b"exe").expect("exe");
        let foreign = dir.path().join("mine").join("ggml-mine.bin");
        std::fs::create_dir_all(foreign.parent().expect("parent")).expect("dirs");
        std::fs::write(&foreign, b"lmggdata").expect("foreign");

        *service.inner.found.write().await = Some(Vec::new());
        assert_eq!(service.status().await.voice.as_deref(), Some(info.id));
        service.remove(info.id).await.expect("removed");
        assert!(!own.exists() && !exe.exists());
        assert!(service.status().await.voice.is_none());

        let folder = foreign
            .parent()
            .expect("parent")
            .to_string_lossy()
            .into_owned();
        service.search(Some(&folder)).await.expect("search");
        let status = service.status().await;
        let mine = status
            .voices
            .iter()
            .find(|voice| voice.label == "mine")
            .expect("found on this PC");
        service.select(&mine.id).await.expect("select");
        assert_eq!(service.status().await.voice.as_ref(), Some(&mine.id));
        assert!(service.remove(&mine.id).await.is_err());
        assert!(foreign.exists());
        assert!(service.search(Some("нет/такой")).await.is_err());
    }

    #[test]
    fn only_short_wav_is_accepted() {
        let mut wav = b"RIFF\0\0\0\0WAVE".to_vec();
        wav.resize(44 + 32_000, 0);
        assert!(check_wav(&wav).is_ok());
        assert!(check_wav(b"not audio at all, definitely not a wav file....").is_err());
        wav.resize(MAX_WAV_BYTES + 1, 0);
        assert!(check_wav(&wav).is_err());
    }

    async fn service(dir: &std::path::Path) -> AssistantService {
        let pool = pp_store::connect(&dir.join("studio.sqlite3"))
            .await
            .expect("connect");
        pp_store::migrate(&pool).await.expect("migrate");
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
        AssistantService::new(
            dir.join("assistant"),
            ToolContext {
                spools: crate::SpoolService::new(pool.clone()),
                system,
                printers: None,
                lab: crate::LabService::new(pool.clone()),
                pool,
            },
        )
    }

    #[tokio::test]
    async fn confirmation_is_one_time_and_decline_does_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let service = service(dir.path()).await;
        let spools = service.inner.tools.spools.clone();
        let input: pp_domain::SpoolInput = serde_json::from_value(serde_json::json!({
            "manufacturer": "eSun", "name": "PLA+", "material": "pla",
            "color_hex": "#000000", "nominal_weight_g": 1000, "remaining_weight_g": 1000
        }))
        .expect("input");
        let add = |id: &str| {
            service.inner.pending.lock().expect("lock").insert(
                id.to_owned(),
                Pending {
                    proposal: actions::Proposal {
                        action: actions::Action::AddSpool(input.clone()),
                        summary: "Добавить катушку".into(),
                    },
                    created: Instant::now(),
                    episode: None,
                },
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
