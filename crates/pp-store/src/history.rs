//! Репозиторий истории печати.

use std::collections::HashMap;

use chrono::{DateTime, SecondsFormat, Utc};
use pp_domain::history::{FilamentSource, JobFilament, JobResult, PrintJob};
use sqlx::{Row, SqlitePool, sqlite::SqliteRow};

use crate::error::StoreError;

const COLUMNS: &str = "id, printer_id, printer_name, import_key, name, plate, result, started_at, \
     finished_at, duration_s, progress, filament_source, estimated, tracking";

/// Время в том же виде, что и `app_events.created_at`: строки сравнимы.
fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn time(column: &'static str, value: &str) -> Result<DateTime<Utc>, StoreError> {
    DateTime::parse_from_rfc3339(value)
        .map(|time| time.with_timezone(&Utc))
        .map_err(|_| StoreError::InvalidColumn {
            column,
            value: value.to_owned(),
        })
}

fn to_job(row: &SqliteRow) -> Result<PrintJob, StoreError> {
    let result: String = row.try_get("result")?;
    let source: Option<String> = row.try_get("filament_source")?;
    let finished: Option<String> = row.try_get("finished_at")?;
    let tracking: String = row.try_get("tracking")?;
    Ok(PrintJob {
        id: row.try_get("id")?,
        printer_id: row.try_get("printer_id")?,
        printer_name: row.try_get("printer_name")?,
        import_key: row.try_get("import_key")?,
        name: row.try_get("name")?,
        plate: row.try_get("plate")?,
        result: JobResult::parse(&result).ok_or(StoreError::InvalidColumn {
            column: "print_jobs.result",
            value: result,
        })?,
        started_at: time(
            "print_jobs.started_at",
            &row.try_get::<String, _>("started_at")?,
        )?,
        finished_at: finished
            .map(|value| time("print_jobs.finished_at", &value))
            .transpose()?,
        duration_s: row.try_get("duration_s")?,
        progress: row.try_get("progress")?,
        filament_source: source.as_deref().and_then(FilamentSource::parse),
        estimated: row.try_get("estimated")?,
        filaments: Vec::new(),
        tracking: serde_json::from_str(&tracking).map_err(|source| StoreError::InvalidJson {
            key: "print_jobs.tracking".to_owned(),
            source,
        })?,
    })
}

/// Сохраняет задание вместе с расходом; повторное сохранение обновляет запись.
pub async fn save(pool: &SqlitePool, job: &PrintJob) -> Result<(), StoreError> {
    let tracking =
        serde_json::to_string(&job.tracking).map_err(|source| StoreError::InvalidJson {
            key: "print_jobs.tracking".to_owned(),
            source,
        })?;
    let mut tx = pool.begin().await?;
    sqlx::query(&format!(
        "INSERT INTO print_jobs ({COLUMNS}) \
         VALUES (?1, (SELECT id FROM printers WHERE id = ?2), ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, \
                 ?11, ?12, ?13, ?14) \
         ON CONFLICT (id) DO UPDATE SET \
            printer_id = excluded.printer_id, name = excluded.name, plate = excluded.plate, \
            result = excluded.result, started_at = excluded.started_at, \
            finished_at = excluded.finished_at, duration_s = excluded.duration_s, \
            progress = excluded.progress, filament_source = excluded.filament_source, \
            estimated = excluded.estimated, tracking = excluded.tracking"
    ))
    .bind(&job.id)
    .bind(&job.printer_id)
    .bind(&job.printer_name)
    .bind(&job.import_key)
    .bind(&job.name)
    .bind(job.plate)
    .bind(job.result.as_str())
    .bind(stamp(job.started_at))
    .bind(job.finished_at.map(stamp))
    .bind(job.duration_s)
    .bind(job.progress)
    .bind(job.filament_source.map(FilamentSource::as_str))
    .bind(job.estimated)
    .bind(tracking)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM print_job_filaments WHERE job_id = ?1")
        .bind(&job.id)
        .execute(&mut *tx)
        .await?;
    for (position, filament) in (0_i64..).zip(&job.filaments) {
        // Катушку могли удалить, пока шла печать: тогда ссылка остаётся пустой.
        sqlx::query(
            "INSERT INTO print_job_filaments \
                (job_id, position, spool_id, material, color_hex, grams, meters) \
             VALUES (?1, ?2, (SELECT id FROM spools WHERE id = ?3), ?4, ?5, ?6, ?7)",
        )
        .bind(&job.id)
        .bind(position)
        .bind(&filament.spool_id)
        .bind(&filament.material)
        .bind(&filament.color_hex)
        .bind(filament.grams)
        .bind(filament.meters)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Идущее задание принтера, записанное по телеметрии.
pub async fn open_job(pool: &SqlitePool, printer_id: &str) -> Result<Option<PrintJob>, StoreError> {
    one(
        pool,
        "printer_id = ?1 AND import_key IS NULL AND result = 'running'",
        printer_id,
    )
    .await
}

/// Последнее законченное задание принтера, записанное по телеметрии.
pub async fn last_closed(
    pool: &SqlitePool,
    printer_id: &str,
) -> Result<Option<PrintJob>, StoreError> {
    one(
        pool,
        "printer_id = ?1 AND import_key IS NULL AND result <> 'running'",
        printer_id,
    )
    .await
}

/// Задание по идентификатору.
pub async fn get(pool: &SqlitePool, id: &str) -> Result<Option<PrintJob>, StoreError> {
    one(pool, "id = ?1", id).await
}

/// Задание Moonraker, импортированное под прежним серийным номером принтера.
///
/// `tail` — ключ без серийного номера: номер задания и время начала. Ищет среди
/// записей этого принтера и записей без принтера: чужие не перепривязываются.
pub async fn moved_moonraker_job(
    pool: &SqlitePool,
    printer_id: &str,
    tail: &str,
    job: &PrintJob,
) -> Result<Option<PrintJob>, StoreError> {
    let id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM print_jobs \
         WHERE started_at = ?1 AND substr(import_key, instr(import_key, ':') + 1) = ?2 \
           AND name IS ?3 AND (printer_id IS NULL OR printer_id = ?4) LIMIT 1",
    )
    .bind(stamp(job.started_at))
    .bind(tail)
    .bind(&job.name)
    .bind(printer_id)
    .fetch_optional(pool)
    .await?;
    match id {
        Some(id) => get(pool, &id).await,
        None => Ok(None),
    }
}

async fn one(
    pool: &SqlitePool,
    condition: &str,
    value: &str,
) -> Result<Option<PrintJob>, StoreError> {
    let row = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM print_jobs WHERE {condition} ORDER BY started_at DESC LIMIT 1"
    ))
    .bind(value)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let mut jobs = vec![to_job(&row)?];
    attach_filaments(pool, &mut jobs).await?;
    Ok(jobs.pop())
}

/// Задания, начатые не раньше `since`, сначала новые.
pub async fn list(
    pool: &SqlitePool,
    since: Option<DateTime<Utc>>,
    printer_id: Option<&str>,
    result: Option<JobResult>,
) -> Result<Vec<PrintJob>, StoreError> {
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM print_jobs \
         WHERE (?1 IS NULL OR started_at >= ?1) \
           AND (?2 IS NULL OR printer_id = ?2) \
           AND (?3 IS NULL OR result = ?3) \
         ORDER BY started_at DESC"
    ))
    .bind(since.map(stamp))
    .bind(printer_id)
    .bind(result.map(JobResult::as_str))
    .fetch_all(pool)
    .await?;
    let mut jobs = rows.iter().map(to_job).collect::<Result<Vec<_>, _>>()?;
    attach_filaments(pool, &mut jobs).await?;
    Ok(jobs)
}

/// Печати, привязанные к проектам лаборатории, сначала новые.
pub async fn linked(pool: &SqlitePool) -> Result<Vec<PrintJob>, StoreError> {
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM print_jobs WHERE id IN \
            (SELECT job_id FROM lab_project_jobs WHERE state = 'linked') \
         ORDER BY started_at DESC"
    ))
    .fetch_all(pool)
    .await?;
    let mut jobs = rows.iter().map(to_job).collect::<Result<Vec<_>, _>>()?;
    attach_filaments(pool, &mut jobs).await?;
    Ok(jobs)
}

/// Последние закончившиеся печати без проекта, сначала новые. `decided` —
/// вместе с теми, о которых уже есть решение «ничья» или вопрос.
pub async fn without_project(
    pool: &SqlitePool,
    decided: bool,
    limit: i64,
) -> Result<Vec<PrintJob>, StoreError> {
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM print_jobs WHERE result <> 'running' AND id NOT IN \
            (SELECT job_id FROM lab_project_jobs WHERE (state = 'linked' AND project_id IS NOT NULL) OR NOT ?1) \
         ORDER BY started_at DESC LIMIT ?2"
    ))
    .bind(decided)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut jobs = rows.iter().map(to_job).collect::<Result<Vec<_>, _>>()?;
    attach_filaments(pool, &mut jobs).await?;
    Ok(jobs)
}

async fn attach_filaments(pool: &SqlitePool, jobs: &mut [PrintJob]) -> Result<(), StoreError> {
    let ids: Vec<&str> = jobs.iter().map(|job| job.id.as_str()).collect();
    let ids = serde_json::to_string(&ids).map_err(|source| StoreError::InvalidJson {
        key: "print_jobs.id".to_owned(),
        source,
    })?;
    let rows = sqlx::query(
        "SELECT job_id, spool_id, material, color_hex, grams, meters FROM print_job_filaments \
         WHERE job_id IN (SELECT value FROM json_each(?1)) ORDER BY job_id, position",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut found: HashMap<String, Vec<JobFilament>> = HashMap::new();
    for row in rows {
        found
            .entry(row.try_get("job_id")?)
            .or_default()
            .push(JobFilament {
                spool_id: row.try_get("spool_id")?,
                material: row.try_get("material")?,
                color_hex: row.try_get("color_hex")?,
                grams: row.try_get("grams")?,
                meters: row.try_get("meters")?,
            });
    }
    for job in jobs {
        job.filaments = found.remove(&job.id).unwrap_or_default();
    }
    Ok(())
}

/// Закрывает задания удалённых принтеров: отчётов о них больше не будет.
pub async fn close_orphans(pool: &SqlitePool) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE print_jobs SET result = 'unknown' WHERE printer_id IS NULL AND result = 'running'",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Списания AMS одного принтера за промежуток, по катушкам склада.
pub async fn ams_spent(
    pool: &SqlitePool,
    printer_id: &str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<JobFilament>, StoreError> {
    let rows: Vec<(String, f64, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT json_extract(e.payload, '$.spool_id') AS spool, \
                CAST(SUM(json_extract(e.payload, '$.spent_g')) AS REAL), \
                MAX(s.material), MAX(s.color_hex) \
         FROM app_events e JOIN spools s ON s.id = json_extract(e.payload, '$.spool_id') \
         WHERE e.kind = 'ams_usage' AND e.created_at >= ?2 AND e.created_at < ?3 \
           AND json_extract(e.payload, '$.printer_id') = ?1 \
           AND json_extract(e.payload, '$.spent_g') > 0 \
         GROUP BY spool ORDER BY 2 DESC",
    )
    .bind(printer_id)
    .bind(stamp(from))
    .bind(stamp(to))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(spool_id, grams, material, color_hex)| JobFilament {
            spool_id: Some(spool_id),
            material,
            color_hex,
            grams: Some(grams),
            meters: None,
        })
        .collect())
}
