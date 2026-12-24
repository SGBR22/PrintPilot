//! История печати: запись заданий Bambu по телеметрии, импорт из Moonraker, итоги.
//!
//! Остаток катушек история не меняет: со склада списывает только AMS
//! ([`crate::AmsSyncService`]), поэтому двойного списания быть не может.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration as StdDuration;
use tokio::io::AsyncWriteExt as _;

use chrono::{DateTime, Duration, Utc};
use pp_domain::history::{
    FilamentSource, JobFilament, JobResult, JobSlot, JobStep, JobTracking, PrintJob, SliceDetails,
    job_filaments, next_step, round2,
};
use pp_domain::printers::{ConnectionState, PrinterProtocol, PrinterSnapshot};
use pp_store::{ams_links, history as store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::bridge::Uploads;
use crate::error::ServiceError;
use crate::printers::PrinterService;

/// Как часто записывать идущее задание, если ничего важного не изменилось.
const SAVE_SECONDS: i64 = 60;
/// AMS сообщает остаток с опозданием: столько ждём после конца печати.
const AMS_LAG_MINUTES: i64 = 5;
/// Сколько заданий отдаётся экрану; итоги считаются по всем.
const LIST_LIMIT: usize = 500;
/// Страница истории Moonraker и предел первого импорта.
const PAGE: usize = 100;
const IMPORT_LIMIT: usize = 5000;
/// Попытки забрать план слайсера с принтера.
const PLAN_ATTEMPTS: u32 = 4;
const PLAN_RETRY: StdDuration = StdDuration::from_secs(360);
/// Сколько места занимают файлы заданий; самые старые удаляются.
const ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const TICK: StdDuration = StdDuration::from_secs(10);

/// Отбор на экране истории.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HistoryFilter {
    /// Период в днях; без него — вся история.
    pub days: Option<i64>,
    /// Принтер.
    pub printer_id: Option<String>,
    /// Результат.
    pub result: Option<JobResult>,
}

/// Итоги за период по законченным заданиям.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct HistoryTotals {
    /// Число печатей.
    pub jobs: usize,
    /// Общее время, секунды.
    pub seconds: i64,
    /// Израсходовано, граммы.
    pub grams: f64,
    /// Остановлено ошибкой.
    pub failed: usize,
    /// Отменено.
    pub cancelled: usize,
}

/// История для экрана и виджета.
#[derive(Debug, Clone, Serialize)]
pub struct HistoryView {
    /// Задания, сначала новые.
    pub items: Vec<PrintJob>,
    /// Показаны не все задания.
    pub truncated: bool,
    /// Итоги по всем подходящим заданиям.
    pub totals: HistoryTotals,
}

/// Сервис истории печати.
#[derive(Debug, Clone)]
pub struct HistoryService {
    pool: SqlitePool,
    /// Запись читает и меняет задание целиком: одновременно — только одна.
    gate: Arc<tokio::sync::Mutex<()>>,
    /// Каталог картинок и файлов заданий; без него они не сохраняются.
    dir: Option<PathBuf>,
    downloads: Option<PathBuf>,
    uploads: Uploads,
}

/// Копирует файл под свободным именем: «имя», «имя (2)»…
async fn copy_new(source: &Path, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let mut source = tokio::fs::File::open(source).await?;
    for copy in 1..1000 {
        let suffix = if copy == 1 {
            String::new()
        } else {
            format!(" ({copy})")
        };
        let path = dir.join(format!("{name}{suffix}.gcode.3mf"));
        let mut options = tokio::fs::OpenOptions::new();
        let mut target = match options.write(true).create_new(true).open(&path).await {
            Ok(target) => target,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let written = match tokio::io::copy(&mut source, &mut target).await {
            Ok(_) => target.flush().await,
            Err(error) => Err(error),
        };
        if let Err(error) = written {
            drop(target);
            let _ = tokio::fs::remove_file(&path).await;
            return Err(error);
        }
        return Ok(path);
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Имя файла из названия задания: без расширения и знаков, запрещённых в Windows.
fn export_name(name: &str) -> String {
    let name = name.strip_suffix(".3mf").unwrap_or(name);
    let name = name.strip_suffix(".gcode").unwrap_or(name);
    let clean: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(120)
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() { "print" } else { clean }.to_owned()
}

impl HistoryService {
    /// Создаёт сервис поверх пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            gate: Arc::default(),
            dir: None,
            downloads: None,
            uploads: Uploads::default(),
        }
    }

    /// Сохраняет картинки моделей и файлы заданий в каталоге `dir`, а по просьбе
    /// пользователя выкладывает файл задания в `downloads`.
    #[must_use]
    pub fn with_files(mut self, dir: PathBuf, downloads: Option<PathBuf>) -> Self {
        self.dir = Some(dir);
        self.downloads = downloads;
        self
    }

    pub(crate) fn uploads(&self) -> Uploads {
        self.uploads.clone()
    }

    /// Путь файла задания. Идентификатор Moonraker содержит чужой текст,
    /// поэтому в имени — только его хеш.
    fn file(&self, job_id: &str, extension: &str) -> Option<PathBuf> {
        let name = format!("{:x}.{extension}", Sha256::digest(job_id.as_bytes()));
        Some(self.dir.as_ref()?.join(name))
    }

    /// Картинка модели; для Klipper при первом показе берётся с принтера.
    pub async fn preview(
        &self,
        job_id: &str,
        printers: Option<&PrinterService>,
    ) -> Result<Option<Vec<u8>>, ServiceError> {
        let Some(path) = self.file(job_id, "png") else {
            return Ok(None);
        };
        if let Ok(bytes) = tokio::fs::read(&path).await {
            return Ok(Some(bytes));
        }
        let Some(job) = store::get(&self.pool, job_id).await? else {
            return Ok(None);
        };
        let (Some(printers), Some(printer), Some(thumbnail)) =
            (printers, &job.printer_id, &job.tracking.thumbnail)
        else {
            return Ok(None);
        };
        match printers.klipper_thumbnail(printer, thumbnail).await {
            Ok(bytes) if crate::printer_files::is_preview(&bytes) => {
                write_file(&path, &bytes).await;
                Ok(Some(bytes))
            }
            _ => Ok(None),
        }
    }

    /// Файл задания для телефона: имя для сохранения и содержимое.
    pub async fn job_file(
        &self,
        job_id: &str,
    ) -> Result<Option<(String, tokio::fs::File)>, ServiceError> {
        let Some(source) = self.file(job_id, "3mf") else {
            return Ok(None);
        };
        let Some(job) = store::get(&self.pool, job_id).await? else {
            return Ok(None);
        };
        let Ok(file) = tokio::fs::File::open(&source).await else {
            return Ok(None);
        };
        Ok(Some((
            export_name(job.name.as_deref().unwrap_or_default()),
            file,
        )))
    }

    /// Копирует файл задания в «Загрузки» и возвращает путь копии; если Windows не
    /// пускает туда программу — в папку `exports` рядом с историей. Готовые файлы не
    /// перезаписывает. `None` — файла не было или он вытеснен новыми.
    pub async fn export(&self, job_id: &str) -> Result<Option<PathBuf>, ServiceError> {
        let Some((source, dir)) = self.file(job_id, "3mf").zip(self.dir.as_ref()) else {
            return Ok(None);
        };
        let Some(job) = store::get(&self.pool, job_id).await? else {
            return Ok(None);
        };
        if !tokio::fs::try_exists(&source).await.unwrap_or(false) {
            return Ok(None);
        }
        let name = export_name(job.name.as_deref().unwrap_or_default());
        if let Some(downloads) = &self.downloads {
            match copy_new(&source, downloads, &name).await {
                Ok(path) => return Ok(Some(path)),
                Err(error) => tracing::warn!(%error, "downloads folder is not writable"),
            }
        }
        let exports = dir.with_file_name("exports");
        tokio::fs::create_dir_all(&exports)
            .await
            .map_err(ServiceError::Export)?;
        copy_new(&source, &exports, &name)
            .await
            .map(Some)
            .map_err(ServiceError::Export)
    }

    /// Задания и итоги по отбору.
    pub async fn list(&self, filter: &HistoryFilter) -> Result<HistoryView, ServiceError> {
        let since = filter
            .days
            .map(|days| Utc::now() - Duration::days(days.clamp(1, 3650)));
        let printer = filter.printer_id.as_deref();
        let mut items = store::list(&self.pool, since, printer, filter.result).await?;
        let mut totals = HistoryTotals::default();
        for job in items.iter().filter(|job| job.result != JobResult::Running) {
            totals.jobs += 1;
            totals.seconds += job.duration_s;
            totals.grams += job.filaments.iter().filter_map(|f| f.grams).sum::<f64>();
            totals.failed += usize::from(job.result == JobResult::Failed);
            totals.cancelled += usize::from(job.result == JobResult::Cancelled);
        }
        totals.grams = round2(totals.grams);
        let truncated = items.len() > LIST_LIMIT;
        items.truncate(LIST_LIMIT);
        Ok(HistoryView {
            items,
            truncated,
            totals,
        })
    }

    /// Обновляет историю по отчёту принтера Bambu; возвращает идущее задание.
    ///
    /// Устаревшие снимки пропускаются: обрыв связи — не конец печати.
    pub async fn observe(
        &self,
        snapshot: &PrinterSnapshot,
        now: DateTime<Utc>,
    ) -> Result<Option<PrintJob>, ServiceError> {
        if snapshot.stale
            || snapshot.connection != ConnectionState::Connected
            || !snapshot.telemetry.task.state_known
        {
            return Ok(None);
        }
        let _gate = self.gate.lock().await;
        let printer_id = &snapshot.printer.id;
        let telemetry = &snapshot.telemetry;
        let open = store::open_job(&self.pool, printer_id).await?;
        match (next_step(open.as_ref(), telemetry, now), open) {
            (JobStep::Open, _) => Ok(Some(self.open(snapshot, now).await?)),
            (JobStep::Replace(ended), Some(job)) => {
                self.close(job, JobResult::Unknown, ended, now).await?;
                Ok(Some(self.open(snapshot, now).await?))
            }
            (JobStep::Keep, Some(job)) => {
                let mut next = job.clone();
                self.refresh(&mut next, snapshot, now).await?;
                let due = job
                    .tracking
                    .last_seen
                    .is_none_or(|seen| now - seen >= Duration::seconds(SAVE_SECONDS));
                let mut quiet = next.clone();
                quiet.tracking.last_seen = job.tracking.last_seen;
                quiet.tracking.remaining_minutes = job.tracking.remaining_minutes;
                quiet.duration_s = job.duration_s;
                if due || quiet != job {
                    store::save(&self.pool, &next).await?;
                }
                Ok(Some(next))
            }
            (JobStep::Close(result, ended), Some(job)) => {
                self.close(job, result, ended, now).await?;
                Ok(None)
            }
            _ => {
                // Код отмены иногда приходит уже после FAILED.
                if telemetry.task.cancelled && telemetry.state.as_deref() == Some("FAILED") {
                    if let Some(mut job) = store::last_closed(&self.pool, printer_id).await? {
                        let fresh = job
                            .finished_at
                            .is_some_and(|end| now - end < Duration::minutes(2));
                        if fresh && job.result == JobResult::Failed {
                            job.result = JobResult::Cancelled;
                            store::save(&self.pool, &job).await?;
                        }
                    }
                }
                Ok(None)
            }
        }
    }

    async fn open(
        &self,
        snapshot: &PrinterSnapshot,
        now: DateTime<Utc>,
    ) -> Result<PrintJob, ServiceError> {
        let telemetry = &snapshot.telemetry;
        let previous = store::last_closed(&self.pool, &snapshot.printer.id)
            .await?
            .and_then(|job| job.finished_at);
        // Приложение запустили посреди печати: начало известно принтеру.
        let started_at = telemetry
            .task
            .started_at
            .filter(|_| telemetry.state.as_deref() != Some("PREPARE"))
            .filter(|start| *start <= now && now - *start < Duration::days(14))
            .filter(|start| previous.is_none_or(|end| *start >= end))
            .unwrap_or(now);
        let mut job = PrintJob {
            id: uuid::Uuid::new_v4().to_string(),
            printer_id: Some(snapshot.printer.id.clone()),
            printer_name: snapshot.printer.name.clone(),
            import_key: None,
            name: None,
            plate: None,
            result: JobResult::Running,
            started_at,
            finished_at: None,
            duration_s: 0,
            progress: 0,
            filament_source: None,
            estimated: false,
            filaments: Vec::new(),
            tracking: JobTracking::default(),
        };
        self.refresh(&mut job, snapshot, now).await?;
        store::save(&self.pool, &job).await?;
        Ok(job)
    }

    /// Переносит в запись всё, что сейчас сообщает принтер.
    async fn refresh(
        &self,
        job: &mut PrintJob,
        snapshot: &PrinterSnapshot,
        now: DateTime<Utc>,
    ) -> Result<(), ServiceError> {
        let telemetry = &snapshot.telemetry;
        let task = &telemetry.task;
        if task.name.is_some() && task.name != job.name {
            // План относился к файлу с прежним именем.
            job.name.clone_from(&task.name);
            job.tracking.plan = None;
            job.tracking.planned_seconds = None;
            job.tracking.preview = false;
            job.tracking.archived = false;
        }
        job.plate = task.plate().or(job.plate);
        job.progress = telemetry.progress_percent.unwrap_or(job.progress).min(100);
        job.duration_s = (now - job.started_at).num_seconds().max(0);
        let tracking = &mut job.tracking;
        tracking.task_id = task.id.clone().or(tracking.task_id.take());
        tracking.last_seen = Some(now);
        tracking.remaining_minutes = telemetry.remaining_minutes;
        if let Some(mapping) = task.mapping.as_ref().or(task.start_mapping.as_ref()) {
            tracking.mapping.clone_from(mapping);
        }
        if let Some(ams) = &telemetry.ams {
            let links = ams_links::list_for_printer(&self.pool, &snapshot.printer.id).await?;
            for unit in &ams.units {
                for tray in unit.trays.iter().filter(|tray| tray.material.is_some()) {
                    let spool_id = links
                        .iter()
                        .find(|link| (link.ams_unit, link.slot) == (unit.index, tray.slot))
                        .map(|link| link.spool_id.clone());
                    let known = tracking
                        .slots
                        .iter_mut()
                        .find(|slot| (slot.unit, slot.slot) == (unit.index, tray.slot));
                    match known {
                        // Катушка, с которой начали, остаётся за заданием, даже
                        // если посреди печати в слот поставили другую.
                        Some(slot) if slot.spool_id.is_none() => slot.spool_id = spool_id,
                        Some(_) => {}
                        None => tracking.slots.push(JobSlot {
                            unit: unit.index,
                            slot: tray.slot,
                            spool_id,
                            material: tray.material.clone(),
                            color_hex: tray.color.clone(),
                        }),
                    }
                }
            }
        }
        self.count_filament(job, now).await
    }

    async fn close(
        &self,
        mut job: PrintJob,
        result: JobResult,
        ended: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<(), ServiceError> {
        job.result = result;
        if result == JobResult::Finished {
            job.progress = 100;
        }
        job.finished_at = Some(ended);
        job.duration_s = (ended - job.started_at).num_seconds().max(0);
        // Расход за время без связи списывается при подключении, поэтому
        // промежуток считается от «сейчас», а не от показанного конца.
        job.tracking.last_seen = Some(now);
        let until = usage_end(&job, ended);
        self.count_filament(&mut job, until).await?;
        store::save(&self.pool, &job).await?;
        tracing::info!(result = job.result.as_str(), "print job recorded");
        crate::lab_prints::link_soft(&self.pool).await;
        Ok(())
    }

    async fn count_filament(
        &self,
        job: &mut PrintJob,
        until: DateTime<Utc>,
    ) -> Result<(), ServiceError> {
        let Some(printer_id) = &job.printer_id else {
            return Ok(());
        };
        // Конец промежутка включительно: списание могло случиться в этот же миг.
        let until = until + Duration::milliseconds(1);
        let ams = store::ams_spent(&self.pool, printer_id, job.started_at, until).await?;
        (job.filament_source, job.estimated, job.filaments) =
            job_filaments(job.result, job.progress, &job.tracking, ams);
        Ok(())
    }

    /// Сохраняет данные слайсера, когда бы они ни пришли: печать могла закончиться.
    ///
    /// `source` — принятый файл задания, который нужно оставить в архиве.
    pub async fn set_details(
        &self,
        job_id: &str,
        name: Option<&str>,
        details: SliceDetails,
        source: Option<&Path>,
    ) -> Result<(), ServiceError> {
        let _gate = self.gate.lock().await;
        let Some(mut job) = store::get(&self.pool, job_id).await? else {
            return Ok(());
        };
        if job.name.as_deref() != name {
            return Ok(());
        }
        job.tracking.plan = Some(details.plan);
        job.tracking.planned_seconds = details.seconds;
        if let (Some(bytes), Some(path)) = (details.preview, self.file(job_id, "png")) {
            job.tracking.preview = write_file(&path, &bytes).await;
        }
        if let (Some(source), Some(path)) = (source, self.file(job_id, "3mf")) {
            if let Some(dir) = &self.dir {
                let _ = tokio::fs::create_dir_all(dir).await;
            }
            job.tracking.archived = tokio::fs::copy(source, &path).await.is_ok();
            if let Some(dir) = self.dir.clone() {
                let _ = tokio::task::spawn_blocking(move || trim(&dir, ARCHIVE_BYTES)).await;
            }
        }
        let until = match job.finished_at {
            Some(end) => self.clip(&job, usage_end(&job, end)).await?,
            None => Utc::now(),
        };
        self.count_filament(&mut job, until).await?;
        store::save(&self.pool, &job).await?;
        Ok(())
    }

    /// Обрезает промежуток началом следующей печати: её расход чужой.
    async fn clip(
        &self,
        job: &PrintJob,
        until: DateTime<Utc>,
    ) -> Result<DateTime<Utc>, ServiceError> {
        let Some(printer_id) = &job.printer_id else {
            return Ok(until);
        };
        Ok(store::open_job(&self.pool, printer_id)
            .await?
            .map_or(until, |next| {
                until.min(next.started_at - Duration::milliseconds(1))
            }))
    }

    /// Досчитывает списания AMS, пришедшие вскоре после конца печати.
    pub async fn settle(&self, printer_id: &str, now: DateTime<Utc>) -> Result<(), ServiceError> {
        let _gate = self.gate.lock().await;
        store::close_orphans(&self.pool).await?;
        let Some(mut job) = store::last_closed(&self.pool, printer_id).await? else {
            return Ok(());
        };
        let Some(end) = job.finished_at else {
            return Ok(());
        };
        let until = usage_end(&job, end);
        if now > until + Duration::minutes(1) {
            return Ok(());
        }
        let until = self.clip(&job, until).await?;
        let before = job.clone();
        self.count_filament(&mut job, until).await?;
        if job != before {
            store::save(&self.pool, &job).await?;
        }
        Ok(())
    }

    /// Записывает задания из истории Moonraker; повтор ничего не дублирует.
    ///
    /// Возвращает число новых и изменившихся записей.
    pub async fn import_moonraker(
        &self,
        printer: &pp_domain::printers::Printer,
        jobs: &[Value],
    ) -> Result<usize, ServiceError> {
        let mut changed = 0;
        for value in jobs {
            let Some(mut job) = moonraker_job(printer, value) else {
                continue;
            };
            let mut known = store::get(&self.pool, &job.id).await?;
            if known.is_none() {
                // Принтер удалили и добавили снова: серийный номер в ключе уже другой.
                let tail = job.id.split_once(':').map_or("", |(_, tail)| tail);
                known = store::moved_moonraker_job(&self.pool, &printer.id, tail, &job).await?;
            }
            if let Some(known) = &known {
                job.id.clone_from(&known.id);
                job.import_key.clone_from(&known.import_key);
                // Имя принтера в истории — на момент печати.
                job.printer_name.clone_from(&known.printer_name);
            }
            if known.as_ref() != Some(&job) {
                store::save(&self.pool, &job).await?;
                changed += 1;
            }
        }
        if changed > 0 {
            crate::lab_prints::link_soft(&self.pool).await;
        }
        Ok(changed)
    }

    /// Ведёт историю, пока ядро работает.
    pub async fn run(self, printers: PrinterService, stop: CancellationToken) {
        crate::lab_prints::link_soft(&self.pool).await;
        tokio::select! {
            () = stop.cancelled() => {}
            () = async { tokio::join!(self.watch_bambu(&printers), self.watch_klipper(&printers)); } => {}
        }
    }

    async fn watch_bambu(&self, printers: &PrinterService) {
        let mut snapshots = printers.subscribe();
        let mut tick = tokio::time::interval(TICK);
        // Задание и его имя → сколько раз ходили за планом и когда можно снова.
        let mut attempts: HashMap<(String, Option<String>), (u32, Instant)> = HashMap::new();
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let ids: Vec<String> = snapshots.borrow().keys().cloned().collect();
                    for id in ids {
                        if let Err(error) = self.settle(&id, Utc::now()).await {
                            tracing::warn!(%error, "print history was not settled");
                        }
                    }
                }
                changed = snapshots.changed() => {
                    if changed.is_err() { return; }
                    let current: Vec<PrinterSnapshot> = snapshots
                        .borrow_and_update()
                        .values()
                        .filter(|s| s.printer.connection.protocol() == PrinterProtocol::Bambu)
                        .cloned()
                        .collect();
                    for snapshot in current {
                        let job = match self.observe(&snapshot, Utc::now()).await {
                            Ok(job) => job,
                            Err(error) => {
                                tracing::warn!(%error, "print job was not recorded");
                                continue;
                            }
                        };
                        let Some(job) = job.filter(|job| job.tracking.plan.is_none()) else {
                            continue;
                        };
                        let printer = snapshot.printer.id.clone();
                        if self.take_upload(&printer, &job).await {
                            continue;
                        }
                        // Во время PREPARE файл может ещё загружаться.
                        if snapshot.telemetry.state.as_deref() != Some("RUNNING") {
                            continue;
                        }
                        let (count, next) = attempts
                            .entry((job.id.clone(), job.name.clone()))
                            .or_insert((0, Instant::now()));
                        if *count >= PLAN_ATTEMPTS || Instant::now() < *next {
                            continue;
                        }
                        *count += 1;
                        *next = Instant::now() + PLAN_RETRY;
                        // Скачивание долгое: отчёты принтера его не ждут.
                        let (history, printers) = (self.clone(), printers.clone());
                        let task = snapshot.telemetry.task;
                        tokio::spawn(async move {
                            match printers.slicer_plan(&printer, &task).await {
                                Ok(Some(details)) => {
                                    let name = job.name.as_deref();
                                    if let Err(error) = history.set_details(&job.id, name, details, None).await {
                                        tracing::warn!(%error, "slicer plan was not saved");
                                    }
                                }
                                Ok(None) => tracing::info!("slicer plan was not found on the printer"),
                                Err(error) => tracing::info!(%error, "slicer plan is unavailable"),
                            }
                        });
                    }
                }
            }
        }
    }

    /// Берёт данные задания из файла, который прислала Bambu Studio.
    async fn take_upload(&self, printer_id: &str, job: &PrintJob) -> bool {
        let Some(upload) = self.uploads.find(printer_id, job.name.as_deref()) else {
            return false;
        };
        let (path, plate) = (upload.path.clone(), job.plate.or(upload.plate()));
        let details = tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(path).ok()?;
            crate::printer_files::details(std::io::BufReader::new(file), plate)
        })
        .await
        .ok()
        .flatten();
        let Some(details) = details else {
            tracing::warn!("received print file has no slicer plan");
            self.uploads.forget(&upload.path);
            return false;
        };
        let name = job.name.as_deref();
        match self
            .set_details(&job.id, name, details, Some(&upload.path))
            .await
        {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "received print was not saved");
                false
            }
        }
    }

    async fn watch_klipper(&self, printers: &PrinterService) {
        let snapshots = printers.subscribe();
        let mut tick = tokio::time::interval(TICK);
        let mut seen: HashMap<String, (Option<String>, Instant)> = HashMap::new();
        let mut complete: HashSet<String> = HashSet::new();
        loop {
            tick.tick().await;
            let current: Vec<PrinterSnapshot> = snapshots
                .borrow()
                .values()
                .filter(|s| s.printer.connection.protocol() == PrinterProtocol::Klipper)
                .filter(|s| !s.stale && s.connection == ConnectionState::Connected)
                .cloned()
                .collect();
            for snapshot in current {
                let id = &snapshot.printer.id;
                let state = snapshot.telemetry.state.clone();
                // Импорт при подключении, при смене состояния и изредка — вдогонку.
                if seen
                    .get(id)
                    .is_some_and(|(known, next)| *known == state && Instant::now() < *next)
                {
                    continue;
                }
                let full = !complete.contains(id);
                match self.import_all(printers, &snapshot, full).await {
                    Ok(()) => {
                        complete.insert(id.clone());
                    }
                    Err(error) => tracing::info!(%error, "Moonraker history is unavailable"),
                }
                let next = Instant::now() + StdDuration::from_secs(300);
                seen.insert(id.clone(), (state, next));
            }
        }
    }

    async fn import_all(
        &self,
        printers: &PrinterService,
        snapshot: &PrinterSnapshot,
        full: bool,
    ) -> Result<(), crate::printers::PrinterError> {
        let mut start = 0;
        loop {
            let page = printers
                .klipper_history(&snapshot.printer.id, start, PAGE)
                .await?;
            match self.import_moonraker(&snapshot.printer, &page).await {
                Ok(0) => {}
                Ok(count) => tracing::info!(count, "Moonraker history imported"),
                Err(error) => {
                    tracing::warn!(%error, "Moonraker history was not saved");
                    return Err(crate::printers::PrinterError::Invalid);
                }
            }
            start += page.len();
            if !full || page.len() < PAGE || start >= IMPORT_LIMIT {
                return Ok(());
            }
        }
    }
}

async fn write_file(path: &Path, bytes: &[u8]) -> bool {
    if let Some(dir) = path.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    match tokio::fs::write(path, bytes).await {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "print file was not saved");
            false
        }
    }
}

/// Удаляет самые старые файлы заданий сверх предела; картинки остаются.
fn trim(dir: &Path, limit: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "3mf"))
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// Самая большая картинка из данных Moonraker; путь — от каталога заданий.
fn thumbnail(value: &Value) -> Option<String> {
    let best = value
        .pointer("/metadata/thumbnails")?
        .as_array()?
        .iter()
        .max_by_key(|item| item.get("width").and_then(Value::as_u64))?;
    let path = best.get("relative_path")?.as_str()?;
    let path = match value.get("filename")?.as_str()?.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{path}"),
        None => path.to_owned(),
    };
    // Путь прислал принтер: за каталог заданий он выводить не должен.
    path.split('/')
        .all(|part| !matches!(part, "" | "." | "..") && !part.contains(['\\', '\0']))
        .then_some(path)
}

/// До какого времени списания AMS относятся к законченному заданию.
fn usage_end(job: &PrintJob, end: DateTime<Utc>) -> DateTime<Utc> {
    job.tracking.last_seen.map_or(end, |seen| seen.max(end)) + Duration::minutes(AMS_LAG_MINUTES)
}

/// Запись истории Moonraker как задание; без начала или номера — `None`.
fn moonraker_job(printer: &pp_domain::printers::Printer, value: &Value) -> Option<PrintJob> {
    let number = |pointer: &str| {
        value
            .pointer(pointer)?
            .as_f64()
            .filter(|number| number.is_finite() && *number > 0.0)
    };
    let text = |pointer: &str| {
        let text = value.pointer(pointer)?.as_str()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    let moment = |pointer: &str| {
        DateTime::<Utc>::from_timestamp_millis((number(pointer)? * 1000.0).round() as i64)
    };
    let job_id = text("/job_id")?;
    let started_at = moment("/start_time")?;
    let result = JobResult::from_moonraker(value.get("status")?.as_str()?);
    // `filament_used` — миллиметры; вес есть только в плане слайсера.
    let used = number("/filament_used");
    let grams = used.and_then(|used| {
        let total = number("/metadata/filament_total")?;
        Some(round2(
            number("/metadata/filament_weight_total")? * used / total,
        ))
    });
    // Номера заданий начинаются заново после сброса базы Moonraker, поэтому в
    // ключе есть и время. Номер, выданный программой, повторное добавление не
    // переживает: такие записи находит `moved_moonraker_job`.
    let key = format!("{}:{job_id}:{}", printer.serial, started_at.timestamp());
    Some(PrintJob {
        id: key.clone(),
        printer_id: Some(printer.id.clone()),
        printer_name: printer.name.clone(),
        import_key: Some(key),
        name: text("/filename").map(|file| file.rsplit('/').next().unwrap_or(&file).to_owned()),
        plate: None,
        result,
        started_at,
        finished_at: moment("/end_time").filter(|_| result != JobResult::Running),
        duration_s: number("/total_duration").unwrap_or(0.0) as i64,
        progress: if result == JobResult::Finished {
            100
        } else {
            0
        },
        filament_source: used.map(|_| FilamentSource::Moonraker),
        estimated: false,
        filaments: used
            .map(|used| JobFilament {
                spool_id: None,
                material: text("/metadata/filament_type"),
                color_hex: None,
                grams,
                meters: Some(round2(used / 1000.0)),
            })
            .into_iter()
            .collect(),
        tracking: JobTracking {
            planned_seconds: number("/metadata/estimated_time").map(|seconds| seconds as i64),
            thumbnail: thumbnail(value),
            ..JobTracking::default()
        },
    })
}
