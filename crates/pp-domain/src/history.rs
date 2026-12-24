//! История печати: переходы состояний задания и расход пластика.
//!
//! Чистая логика без сети и базы. История только показывает расход и никогда
//! не меняет остаток катушек.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::printers::Telemetry;

/// Код `print_error`, которым Bambu сообщает об отмене пользователем.
pub const BAMBU_CANCEL_ERROR: u32 = 50_348_044;

/// Первые минуты задания: имя и номер ещё могут прийти с опозданием.
const SETTLE_MINUTES: i64 = 3;

/// Перерыв в наблюдении, после которого «сейчас» — уже не время окончания.
const GAP_MINUTES: i64 = 5;

/// Чем закончилось задание.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobResult {
    /// Печатается сейчас.
    Running,
    /// Напечатано до конца.
    Finished,
    /// Остановлено ошибкой.
    Failed,
    /// Отменено пользователем.
    Cancelled,
    /// Закончилось, пока приложение не видело принтер.
    Unknown,
}

impl JobResult {
    /// Стабильный идентификатор для API и базы.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Unknown => "unknown",
        }
    }

    /// Разбор значения из базы.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "running" => Self::Running,
            "finished" => Self::Finished,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }

    /// Статус задания из истории Moonraker.
    #[must_use]
    pub fn from_moonraker(status: &str) -> Self {
        match status {
            "in_progress" => Self::Running,
            "completed" => Self::Finished,
            "cancelled" => Self::Cancelled,
            "error" | "klippy_shutdown" | "klippy_disconnect" | "server_exit" | "interrupted" => {
                Self::Failed
            }
            _ => Self::Unknown,
        }
    }
}

/// Откуда известен расход пластика.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilamentSource {
    /// План слайсера из файла задания.
    Slicer,
    /// Списания AMS за время печати.
    Ams,
    /// История Moonraker.
    Moonraker,
}

impl FilamentSource {
    /// Стабильный идентификатор для API и базы.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slicer => "slicer",
            Self::Ams => "ams",
            Self::Moonraker => "moonraker",
        }
    }

    /// Разбор значения из базы.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "slicer" => Self::Slicer,
            "ams" => Self::Ams,
            "moonraker" => Self::Moonraker,
            _ => return None,
        })
    }
}

/// Расход одного филамента за задание.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JobFilament {
    /// Катушка склада, если её удалось определить.
    pub spool_id: Option<String>,
    /// Материал.
    pub material: Option<String>,
    /// Цвет `#RRGGBB`.
    pub color_hex: Option<String>,
    /// Граммы; `None`, если известна только длина.
    pub grams: Option<f64>,
    /// Метры.
    pub meters: Option<f64>,
}

/// Филамент из плана слайсера.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanFilament {
    /// Номер филамента в проекте, начиная с единицы.
    pub id: usize,
    /// Материал.
    pub material: Option<String>,
    /// Цвет `#RRGGBB`.
    pub color_hex: Option<String>,
    /// Граммы по плану.
    pub grams: f64,
    /// Метры по плану.
    pub meters: f64,
}

/// Что известно о задании из файла слайсера.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SliceDetails {
    /// Филаменты печатаемой пластины.
    pub plan: Vec<PlanFilament>,
    /// Время печати по расчёту слайсера, секунды.
    pub seconds: Option<i64>,
    /// Картинка пластины (PNG).
    pub preview: Option<Vec<u8>>,
}

/// Слот, из которого берётся филамент проекта, и катушка в нём на старте.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobSlot {
    /// Номер юнита AMS.
    pub unit: u8,
    /// Номер слота.
    pub slot: u8,
    /// Привязанная катушка склада.
    pub spool_id: Option<String>,
    /// Материал в слоте.
    pub material: Option<String>,
    /// Цвет в слоте.
    pub color_hex: Option<String>,
}

/// Служебное состояние идущего задания; переживает перезапуск приложения.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobTracking {
    /// Номер задания, если прошивка его сообщает.
    pub task_id: Option<String>,
    /// Когда задание видели в последний раз.
    pub last_seen: Option<DateTime<Utc>>,
    /// Остаток времени на тот момент, минуты.
    pub remaining_minutes: Option<u32>,
    /// Номер филамента проекта → слот AMS (`None` — внешняя катушка).
    pub mapping: Vec<Option<(u8, u8)>>,
    /// Что стояло в слотах на старте.
    pub slots: Vec<JobSlot>,
    /// План слайсера.
    pub plan: Option<Vec<PlanFilament>>,
    /// Время печати по расчёту слайсера, секунды.
    pub planned_seconds: Option<i64>,
    /// Картинка модели сохранена.
    pub preview: bool,
    /// Файл задания сохранён.
    pub archived: bool,
    /// Картинка на принтере Klipper: путь внутри каталога заданий.
    pub thumbnail: Option<String>,
}

/// То немногое из служебного состояния, что нужно экрану.
fn public_tracking<S: serde::Serializer>(
    tracking: &JobTracking,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Public {
        planned_s: Option<i64>,
        has_preview: bool,
        has_file: bool,
    }
    Public {
        planned_s: tracking.planned_seconds,
        has_preview: tracking.preview || tracking.thumbnail.is_some(),
        has_file: tracking.archived,
    }
    .serialize(serializer)
}

/// Задание в истории.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrintJob {
    /// Идентификатор записи.
    pub id: String,
    /// Принтер; `None`, если его удалили.
    pub printer_id: Option<String>,
    /// Имя принтера на момент печати.
    pub printer_name: String,
    /// Ключ импорта Moonraker.
    #[serde(skip)]
    pub import_key: Option<String>,
    /// Название задания.
    pub name: Option<String>,
    /// Номер пластины.
    pub plate: Option<u32>,
    /// Результат.
    pub result: JobResult,
    /// Начало.
    pub started_at: DateTime<Utc>,
    /// Конец; `None` у идущего задания.
    pub finished_at: Option<DateTime<Utc>>,
    /// Длительность, секунды.
    pub duration_s: i64,
    /// Последний известный прогресс, %.
    pub progress: u8,
    /// Источник расхода.
    pub filament_source: Option<FilamentSource>,
    /// Расход прикинут по доле прогресса, а не измерен.
    pub estimated: bool,
    /// Расход по катушкам.
    pub filaments: Vec<JobFilament>,
    /// Служебное состояние; наружу — расчётное время и наличие файлов.
    #[serde(flatten, serialize_with = "public_tracking")]
    pub tracking: JobTracking,
}

/// Что сделать с записью задания после очередного отчёта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobStep {
    /// Ничего не менять.
    Nothing,
    /// Началось новое задание.
    Open,
    /// То же задание продолжается.
    Keep,
    /// Задание закончилось.
    Close(JobResult, DateTime<Utc>),
    /// Прежнее закончилось незамеченным, идёт уже другое.
    Replace(DateTime<Utc>),
}

/// Решает судьбу записи по свежему отчёту принтера Bambu.
///
/// `FINISH` держится на принтере до следующей печати, поэтому конечное
/// состояние без открытой записи ничего не создаёт.
#[must_use]
pub fn next_step(open: Option<&PrintJob>, telemetry: &Telemetry, now: DateTime<Utc>) -> JobStep {
    let state = telemetry.state.as_deref().unwrap_or_default();
    let active = matches!(state, "PREPARE" | "RUNNING" | "PAUSE");
    let Some(job) = open else {
        return if active {
            JobStep::Open
        } else {
            JobStep::Nothing
        };
    };
    let other = is_other_job(job, telemetry, now);
    if active {
        return if other {
            JobStep::Replace(end_time(job, now))
        } else {
            JobStep::Keep
        };
    }
    let result = match state {
        "FINISH" | "FAILED" | "CANCELLED" | "IDLE" if other => JobResult::Unknown,
        "FINISH" => JobResult::Finished,
        "CANCELLED" => JobResult::Cancelled,
        "FAILED" if telemetry.task.cancelled => JobResult::Cancelled,
        "FAILED" => JobResult::Failed,
        "IDLE" if telemetry.task.cancelled => JobResult::Cancelled,
        "IDLE" => JobResult::Unknown,
        // Состояние неизвестно: это не подтверждение, что печать идёт.
        _ => return JobStep::Nothing,
    };
    JobStep::Close(result, end_time(job, now))
}

fn is_other_job(job: &PrintJob, telemetry: &Telemetry, now: DateTime<Utc>) -> bool {
    let task = &telemetry.task;
    let differs = |old: &Option<String>, new: &Option<String>| matches!((old, new), (Some(old), Some(new)) if old != new);
    // Печать, начатая после того, как прежнюю видели в последний раз.
    if let (Some(started), Some(seen)) = (task.started_at, job.tracking.last_seen) {
        if now >= started && started > seen + Duration::minutes(1) {
            return true;
        }
    }
    now - job.started_at > Duration::minutes(SETTLE_MINUTES)
        && (differs(&job.name, &task.name) || differs(&job.tracking.task_id, &task.id))
}

/// Время окончания: «сейчас», а после перерыва — оценка по остатку.
fn end_time(job: &PrintJob, now: DateTime<Utc>) -> DateTime<Utc> {
    let Some(seen) = job.tracking.last_seen else {
        return now;
    };
    if now - seen <= Duration::minutes(GAP_MINUTES) {
        return now;
    }
    let left = Duration::minutes(i64::from(job.tracking.remaining_minutes.unwrap_or(0)));
    (seen + left).min(now)
}

/// Расход задания из одного источника: план и списания никогда не складываются.
///
/// План слайсера точен только для законченной печати. Для прерванной берутся
/// списания AMS, а без них — доля плана по прогрессу с пометкой «оценка».
#[must_use]
pub fn job_filaments(
    result: JobResult,
    progress: u8,
    tracking: &JobTracking,
    ams: Vec<JobFilament>,
) -> (Option<FilamentSource>, bool, Vec<JobFilament>) {
    let whole = matches!(result, JobResult::Finished | JobResult::Running);
    match &tracking.plan {
        Some(plan) if !plan.is_empty() && (whole || ams.is_empty()) => {
            let share = if whole {
                1.0
            } else {
                f64::from(progress.min(100)) / 100.0
            };
            let items = plan
                .iter()
                .map(|filament| JobFilament {
                    spool_id: plan_spool(filament, tracking),
                    material: filament.material.clone(),
                    color_hex: filament.color_hex.clone(),
                    grams: Some(round2(filament.grams * share)),
                    meters: Some(round2(filament.meters * share)),
                })
                .collect();
            (Some(FilamentSource::Slicer), !whole, items)
        }
        _ if !ams.is_empty() => (Some(FilamentSource::Ams), false, ams),
        _ => (None, false, Vec::new()),
    }
}

/// Катушка для филамента плана: по раскладке слотов, а без неё — по
/// единственному слоту с тем же материалом и цветом.
fn plan_spool(filament: &PlanFilament, tracking: &JobTracking) -> Option<String> {
    if !tracking.mapping.is_empty() {
        let (unit, slot) = (*tracking.mapping.get(filament.id.checked_sub(1)?)?)?;
        return tracking
            .slots
            .iter()
            .find(|known| (known.unit, known.slot) == (unit, slot))?
            .spool_id
            .clone();
    }
    let same = |a: &Option<String>, b: &Option<String>| matches!((a, b), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
    let mut fits = tracking.slots.iter().filter(|slot| {
        same(&slot.material, &filament.material) && same(&slot.color_hex, &filament.color_hex)
    });
    match (fits.next(), fits.next()) {
        (Some(only), None) => only.spool_id.clone(),
        _ => None,
    }
}

/// Округление до сотых.
#[must_use]
pub fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: i64) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_790_000_000 + minute * 60, 0).unwrap_or_default()
    }

    fn job(name: &str, seen: i64, remaining: u32) -> PrintJob {
        PrintJob {
            id: "job".into(),
            printer_id: Some("p".into()),
            printer_name: "P1S".into(),
            import_key: None,
            name: Some(name.into()),
            plate: None,
            result: JobResult::Running,
            started_at: at(0),
            finished_at: None,
            duration_s: 0,
            progress: 40,
            filament_source: None,
            estimated: false,
            filaments: Vec::new(),
            tracking: JobTracking {
                last_seen: Some(at(seen)),
                remaining_minutes: Some(remaining),
                ..JobTracking::default()
            },
        }
    }

    fn report(state: &str, name: Option<&str>) -> Telemetry {
        let mut telemetry = Telemetry {
            state: Some(state.into()),
            ..Telemetry::default()
        };
        telemetry.task.name = name.map(str::to_owned);
        telemetry
    }

    #[test]
    fn job_opens_once_and_closes_with_the_right_result() {
        assert_eq!(
            next_step(None, &report("FINISH", Some("a")), at(0)),
            JobStep::Nothing
        );
        assert_eq!(
            next_step(None, &Telemetry::default(), at(0)),
            JobStep::Nothing
        );
        assert_eq!(
            next_step(None, &report("PREPARE", None), at(0)),
            JobStep::Open
        );

        let open = job("a", 10, 30);
        assert_eq!(
            next_step(Some(&open), &report("PAUSE", Some("a")), at(11)),
            JobStep::Keep
        );
        assert_eq!(
            next_step(Some(&open), &Telemetry::default(), at(11)),
            JobStep::Nothing
        );
        assert_eq!(
            next_step(Some(&open), &report("FINISH", None), at(11)),
            JobStep::Close(JobResult::Finished, at(11))
        );
        assert_eq!(
            next_step(Some(&open), &report("FAILED", None), at(11)),
            JobStep::Close(JobResult::Failed, at(11))
        );
        let mut cancelled = report("FAILED", None);
        cancelled.task.cancelled = true;
        assert_eq!(
            next_step(Some(&open), &cancelled, at(11)),
            JobStep::Close(JobResult::Cancelled, at(11))
        );
    }

    #[test]
    fn job_finished_while_app_was_closed_gets_an_estimated_end() {
        let open = job("a", 10, 30);
        assert_eq!(
            next_step(Some(&open), &report("FINISH", None), at(4000)),
            JobStep::Close(JobResult::Finished, at(40))
        );
        // Принтер уже печатает другое: прежнее закрывается, новое открывается.
        assert_eq!(
            next_step(Some(&open), &report("RUNNING", Some("b")), at(4000)),
            JobStep::Replace(at(40))
        );
        // Тот же файл, но начат после перерыва.
        let mut again = report("RUNNING", Some("a"));
        again.task.started_at = Some(at(500));
        assert_eq!(
            next_step(Some(&open), &again, at(600)),
            JobStep::Replace(at(40))
        );
    }

    #[test]
    fn late_name_belongs_to_the_same_job() {
        let open = job("old name", 1, 30);
        assert_eq!(
            next_step(Some(&open), &report("RUNNING", Some("new name")), at(2)),
            JobStep::Keep
        );
    }

    fn tracking(mapping: Vec<Option<(u8, u8)>>) -> JobTracking {
        let slot = |slot: u8, spool: &str, color: &str| JobSlot {
            unit: 0,
            slot,
            spool_id: Some(spool.into()),
            material: Some("PLA".into()),
            color_hex: Some(color.into()),
        };
        let plan = |id: usize, color: &str| PlanFilament {
            id,
            material: Some("PLA".into()),
            color_hex: Some(color.into()),
            grams: 100.0,
            meters: 33.0,
        };
        JobTracking {
            mapping,
            slots: vec![slot(0, "white", "#FFFFFF"), slot(2, "red", "#FF0000")],
            plan: Some(vec![plan(1, "#ff0000"), plan(3, "#00FF00")]),
            ..JobTracking::default()
        }
    }

    #[test]
    fn plan_is_split_between_spools_and_never_added_to_ams() {
        let ams = vec![JobFilament {
            spool_id: Some("white".into()),
            grams: Some(12.0),
            ..JobFilament::default()
        }];
        let spools = |items: &[JobFilament]| -> Vec<Option<String>> {
            items.iter().map(|item| item.spool_id.clone()).collect()
        };

        let mapped = tracking(vec![Some((0, 0)), None, Some((0, 2))]);
        let (source, estimated, items) =
            job_filaments(JobResult::Finished, 100, &mapped, ams.clone());
        assert_eq!((source, estimated), (Some(FilamentSource::Slicer), false));
        assert_eq!(spools(&items), [Some("white".into()), Some("red".into())]);
        assert_eq!(items[0].grams, Some(100.0));

        // Без раскладки — только однозначное совпадение материала и цвета.
        let guessed = job_filaments(JobResult::Finished, 100, &tracking(vec![]), vec![]).2;
        assert_eq!(spools(&guessed), [Some("red".into()), None]);

        // Прерванная печать: списания AMS точнее плана.
        let (source, _, items) = job_filaments(JobResult::Failed, 40, &mapped, ams);
        assert_eq!((source, items.len()), (Some(FilamentSource::Ams), 1));
        let (source, estimated, items) = job_filaments(JobResult::Cancelled, 40, &mapped, vec![]);
        assert_eq!((source, estimated), (Some(FilamentSource::Slicer), true));
        assert_eq!(items[0].grams, Some(40.0));
    }
}
