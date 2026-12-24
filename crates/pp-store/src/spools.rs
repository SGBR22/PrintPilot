//! Репозиторий склада катушек.
//!
//! Единственное место, где выполняется SQL по таблице `spools`. Наружу
//! отдаются доменные типы: строка базы не «протекает» в верхние слои.
//! Каждая операция записи выполняется одной инструкцией, то есть атомарно.

use pp_domain::{Currency, MaterialType, Money, Spool};
use sqlx::SqlitePool;

use crate::error::StoreError;

/// Сводные показатели склада.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpoolTotals {
    /// Сколько катушек на складе.
    pub count: i64,
    /// Суммарный остаток пластика, г.
    pub remaining_weight_g: i64,
    /// Суммарная номинальная масса пластика, г.
    pub nominal_weight_g: i64,
}

const SELECT_ALL: &str = "SELECT spools.id, spools.manufacturer, spools.name, \
     spools.material, spools.color_hex, spools.color_name, spools.nominal_weight_g, \
     spools.remaining_weight_g, spools.purchase_cost_minor, spools.purchase_currency, \
     spools.note, spools.added_at, spools.updated_at FROM spools \
     ORDER BY spools.added_at DESC, spools.id ASC";

const SELECT_ONE: &str = "SELECT spools.id, spools.manufacturer, spools.name, \
     spools.material, spools.color_hex, spools.color_name, spools.nominal_weight_g, \
     spools.remaining_weight_g, spools.purchase_cost_minor, spools.purchase_currency, \
     spools.note, spools.added_at, spools.updated_at FROM spools WHERE spools.id = ?1";

const INSERT: &str = "\
INSERT INTO spools (id, manufacturer, name, material, color_hex, color_name, \
    nominal_weight_g, remaining_weight_g, purchase_cost_minor, purchase_currency, \
    note, added_at, updated_at) \
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)";

const UPDATE: &str = "\
UPDATE spools SET manufacturer = ?2, name = ?3, material = ?4, color_hex = ?5, \
    color_name = ?6, nominal_weight_g = ?7, remaining_weight_g = ?8, \
    purchase_cost_minor = ?9, purchase_currency = ?10, note = ?11, updated_at = ?12 \
WHERE id = ?1 AND updated_at = ?13";

const DELETE: &str = "DELETE FROM spools WHERE id = ?1";

/// Строка таблицы `spools` в том виде, в котором её отдаёт SQLite.
type Row = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
    i64,
    Option<i64>,
    Option<String>,
    Option<String>,
    String,
    String,
);

/// Все катушки: сначала недавно добавленные.
pub async fn list(pool: &SqlitePool) -> Result<Vec<Spool>, StoreError> {
    let rows: Vec<Row> = sqlx::query_as(SELECT_ALL).fetch_all(pool).await?;

    rows.into_iter().map(to_spool).collect()
}

/// Одна катушка по идентификатору.
pub async fn get(pool: &SqlitePool, id: &str) -> Result<Option<Spool>, StoreError> {
    let row: Option<Row> = sqlx::query_as(SELECT_ONE)
        .bind(id)
        .fetch_optional(pool)
        .await?;

    row.map(to_spool).transpose()
}

/// Вставляет новую катушку.
pub async fn insert(pool: impl sqlx::SqliteExecutor<'_>, spool: &Spool) -> Result<(), StoreError> {
    let (cost_minor, cost_currency) = split_cost(spool.purchase_cost.as_ref());
    sqlx::query(INSERT)
        .bind(&spool.id)
        .bind(&spool.manufacturer)
        .bind(&spool.name)
        .bind(spool.material.as_str())
        .bind(&spool.color_hex)
        .bind(spool.color_name.as_deref())
        .bind(spool.nominal_weight_g)
        .bind(spool.remaining_weight_g)
        .bind(cost_minor)
        .bind(cost_currency)
        .bind(spool.note.as_deref())
        .bind(&spool.added_at)
        .bind(&spool.updated_at)
        .execute(pool)
        .await?;
    Ok(())
}

/// Заменяет содержимое катушки, если она не менялась с `base` (`updated_at`).
/// Возвращает `false`, если её уже нет или она изменилась.
pub async fn replace(pool: &SqlitePool, spool: &Spool, base: &str) -> Result<bool, StoreError> {
    let (cost_minor, cost_currency) = split_cost(spool.purchase_cost.as_ref());
    let result = sqlx::query(UPDATE)
        .bind(&spool.id)
        .bind(&spool.manufacturer)
        .bind(&spool.name)
        .bind(spool.material.as_str())
        .bind(&spool.color_hex)
        .bind(spool.color_name.as_deref())
        .bind(spool.nominal_weight_g)
        .bind(spool.remaining_weight_g)
        .bind(cost_minor)
        .bind(cost_currency)
        .bind(spool.note.as_deref())
        .bind(&spool.updated_at)
        .bind(base)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Удаляет катушку. Возвращает `false`, если её уже нет.
pub async fn delete(pool: &SqlitePool, id: &str) -> Result<bool, StoreError> {
    let result = sqlx::query(DELETE).bind(id).execute(pool).await?;
    Ok(result.rows_affected() > 0)
}

/// Сводные показатели по всему складу.
pub async fn totals(pool: &SqlitePool) -> Result<SpoolTotals, StoreError> {
    let (count, remaining, nominal): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(remaining_weight_g), 0), \
         COALESCE(SUM(nominal_weight_g), 0) FROM spools",
    )
    .fetch_one(pool)
    .await?;

    Ok(SpoolTotals {
        count,
        remaining_weight_g: remaining,
        nominal_weight_g: nominal,
    })
}

fn split_cost(cost: Option<&Money>) -> (Option<i64>, Option<&'static str>) {
    match cost {
        Some(money) => (Some(money.amount_minor), Some(money.currency.as_str())),
        None => (None, None),
    }
}

fn to_spool(row: Row) -> Result<Spool, StoreError> {
    let (
        id,
        manufacturer,
        name,
        material,
        color_hex,
        color_name,
        nominal_weight_g,
        remaining_weight_g,
        cost_minor,
        cost_currency,
        note,
        added_at,
        updated_at,
    ) = row;

    let material = match MaterialType::parse(&material) {
        Some(parsed) => parsed,
        None => {
            return Err(StoreError::InvalidColumn {
                column: "spools.material",
                value: material,
            });
        }
    };

    let purchase_cost = match (cost_minor, cost_currency) {
        (None, None) => None,
        (Some(amount_minor), Some(currency)) => {
            let parsed = Currency::parse(&currency).ok_or_else(|| StoreError::InvalidColumn {
                column: "spools.purchase_currency",
                value: currency,
            })?;
            Some(
                Money::new(amount_minor, parsed).map_err(|error| StoreError::InvalidColumn {
                    column: "spools.purchase_cost_minor",
                    value: format!("{amount_minor} ({error})"),
                })?,
            )
        }
        (amount_minor, currency) => {
            return Err(StoreError::InvalidColumn {
                column: "spools.purchase_cost",
                value: format!("partial cost: {amount_minor:?}/{currency:?}"),
            });
        }
    };

    Ok(Spool {
        id,
        manufacturer,
        name,
        material,
        color_hex,
        color_name,
        nominal_weight_g,
        remaining_weight_g,
        purchase_cost,
        note,
        added_at,
        updated_at,
    })
}
