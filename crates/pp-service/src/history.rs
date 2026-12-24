//! История печати: запись заданий Bambu по телеметрии, импорт из Moonraker, итоги.
//!
//! Остаток катушек история не меняет: со склада списывает только AMS
//! ([`crate::AmsSyncService`]), поэтому двойного списания быть не может.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use pp_domain::history::{
    FilamentSource, JobFilament, JobResult, JobSlot, JobStep, JobTracking, PlanFilament, PrintJob,
    job_filaments, next_step, round2,
};
use pp_domain::printers::{ConnectionState, PrinterProtocol, PrinterSnapshot};
use pp_store::{ams_links, history as store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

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
}

impl HistoryService {
    /// Создаёт сервис поверх пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            gate: Arc::default(),
        }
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

    /// Сохраняет план слайсера, когда бы он ни пришёл: печать могла закончиться.
    pub async fn set_plan(
        &self,
        job_id: &str,
        name: Option<&str>,
        plan: Vec<PlanFilament>,
    ) -> Result<(), ServiceError> {
        let _gate = self.gate.lock().await;
        let Some(mut job) = store::get(&self.pool, job_id).await? else {
            return Ok(());
        };
        if job.name.as_deref() != name {
            return Ok(());
        }
        job.tracking.plan = Some(plan);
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
            let known = store::get(&self.pool, &job.id).await?;
            if let Some(known) = &known {
                // Имя принтера в истории — на момент печати.
                job.printer_name.clone_from(&known.printer_name);
            }
            if known.as_ref() != Some(&job) {
                store::save(&self.pool, &job).await?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Ведёт историю, пока ядро работает.
    pub async fn run(self, printers: PrinterService, stop: CancellationToken) {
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
                        // Во время PREPARE файл может ещё загружаться.
                        let Some(job) = job.filter(|job| {
                            job.tracking.plan.is_none()
                                && snapshot.telemetry.state.as_deref() == Some("RUNNING")
                        }) else {
                            continue;
                        };
                        let printer = snapshot.printer.id.clone();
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
                                Ok(Some(plan)) => {
                                    let name = job.name.as_deref();
                                    if let Err(error) = history.set_plan(&job.id, name, plan).await {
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
    // ключе есть и время; серийный номер переживает повторное добавление принтера.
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
        tracking: JobTracking::default(),
    })
}
