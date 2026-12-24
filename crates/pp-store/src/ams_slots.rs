//! Репозиторий последнего известного состояния слотов AMS.
//!
//! Единственное место, где выполняется SQL по таблице `ams_slots`.

use pp_domain::AmsSlotState;
use sqlx::SqlitePool;

use crate::error::StoreError;

const SELECT: &str = "SELECT printer_id, ams_unit, slot, uuid, material, color_hex, percent, \
     present, pending, skipped, previous_spool_id FROM ams_slots \
     WHERE ?1 IS NULL OR printer_id = ?1 ORDER BY printer_id, ams_unit, slot";

const UPSERT: &str = "INSERT OR REPLACE INTO ams_slots \
     (printer_id, ams_unit, slot, uuid, material, color_hex, percent, \
      present, pending, skipped, previous_spool_id) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)";

type Row = (
    String,
    u8,
    u8,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<u8>,
    bool,
    bool,
    bool,
    Option<String>,
);

/// Слоты одного принтера или всех, если `printer_id` не задан.
pub async fn list(
    pool: &SqlitePool,
    printer_id: Option<&str>,
) -> Result<Vec<AmsSlotState>, StoreError> {
    let rows: Vec<Row> = sqlx::query_as(SELECT)
        .bind(printer_id)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| AmsSlotState {
            printer_id: row.0,
            ams_unit: row.1,
            slot: row.2,
            uuid: row.3,
            material: row.4,
            color_hex: row.5,
            percent: row.6,
            present: row.7,
            pending: row.8,
            skipped: row.9,
            previous_spool_id: row.10,
        })
        .collect())
}

/// Записывает состояние слота целиком.
pub async fn save(
    executor: impl sqlx::SqliteExecutor<'_>,
    state: &AmsSlotState,
) -> Result<(), StoreError> {
    sqlx::query(UPSERT)
        .bind(&state.printer_id)
        .bind(state.ams_unit)
        .bind(state.slot)
        .bind(&state.uuid)
        .bind(&state.material)
        .bind(&state.color_hex)
        .bind(state.percent)
        .bind(state.present)
        .bind(state.pending)
        .bind(state.skipped)
        .bind(&state.previous_spool_id)
        .execute(executor)
        .await?;
    Ok(())
}
