//! Репозиторий привязок слотов AMS к катушкам склада.
//!
//! Единственное место, где выполняется SQL по таблице `ams_spool_links`.
//! Таблица ограничена первичным ключом слота и UNIQUE по катушке, поэтому
//! дубликаты отбрасываются самой базой даже в обход доменных проверок.

use pp_domain::AmsSpoolLink;
use sqlx::SqlitePool;

use crate::error::StoreError;

const SELECT_ALL: &str = "SELECT printer_id, ams_unit, slot, spool_id, linked_at, \
     updated_at FROM ams_spool_links ORDER BY printer_id, ams_unit, slot";

const SELECT_FOR_PRINTER: &str = "SELECT printer_id, ams_unit, slot, spool_id, linked_at, \
     updated_at FROM ams_spool_links WHERE printer_id = ?1 ORDER BY ams_unit, slot";

const INSERT: &str = "INSERT INTO ams_spool_links \
     (printer_id, ams_unit, slot, spool_id, linked_at, updated_at) \
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)";

const DELETE_BY_SLOT: &str =
    "DELETE FROM ams_spool_links WHERE printer_id = ?1 AND ams_unit = ?2 AND slot = ?3";

const UPDATE_REMAINING: &str = "UPDATE spools SET remaining_weight_g = ?2, updated_at = ?3 \
     WHERE id = ?1 AND remaining_weight_g > ?2";

type Row = (String, i64, i64, String, String, String);

/// Все привязки всех принтеров.
pub async fn list(pool: &SqlitePool) -> Result<Vec<AmsSpoolLink>, StoreError> {
    let rows: Vec<Row> = sqlx::query_as(SELECT_ALL).fetch_all(pool).await?;
    Ok(rows.into_iter().map(to_link).collect())
}

/// Привязки одного принтера.
pub async fn list_for_printer(
    pool: &SqlitePool,
    printer_id: &str,
) -> Result<Vec<AmsSpoolLink>, StoreError> {
    let rows: Vec<Row> = sqlx::query_as(SELECT_FOR_PRINTER)
        .bind(printer_id)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(to_link).collect())
}

/// Привязывает слот к катушке. Конфликт ключа — доменная ошибка слоя выше.
pub async fn insert(
    pool: impl sqlx::SqliteExecutor<'_>,
    link: &AmsSpoolLink,
) -> Result<(), StoreError> {
    sqlx::query(INSERT)
        .bind(&link.printer_id)
        .bind(link.ams_unit)
        .bind(link.slot)
        .bind(&link.spool_id)
        .bind(&link.linked_at)
        .bind(&link.updated_at)
        .execute(pool)
        .await?;
    Ok(())
}

/// Снимает привязку слота. Возвращает `false`, если привязки не было.
pub async fn delete_by_slot(
    executor: impl sqlx::SqliteExecutor<'_>,
    printer_id: &str,
    ams_unit: u8,
    slot: u8,
) -> Result<bool, StoreError> {
    let result = sqlx::query(DELETE_BY_SLOT)
        .bind(printer_id)
        .bind(ams_unit)
        .bind(slot)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Уменьшает остаток катушки по данным AMS. Возвращает `false`, если катушки
/// нет или остаток уже не больше нового: так параллельный вызов с тем же
/// снимком ничего не меняет и не порождает второе списание.
pub async fn update_remaining(
    pool: impl sqlx::SqliteExecutor<'_>,
    spool_id: &str,
    remaining_weight_g: i64,
    updated_at: &str,
) -> Result<bool, StoreError> {
    let result = sqlx::query(UPDATE_REMAINING)
        .bind(spool_id)
        .bind(remaining_weight_g)
        .bind(updated_at)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

fn to_link(row: Row) -> AmsSpoolLink {
    let (printer_id, ams_unit, slot, spool_id, linked_at, updated_at) = row;
    AmsSpoolLink {
        printer_id,
        ams_unit: ams_unit as u8,
        slot: slot as u8,
        spool_id,
        linked_at,
        updated_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::{MaterialType, Spool, SpoolInput};

    struct Fixture {
        _dir: tempfile::TempDir,
        pool: SqlitePool,
    }

    async fn fixture() -> Fixture {
        let dir = tempfile::tempdir().expect("temp dir");
        let pool = crate::connect(&dir.path().join("studio.sqlite3"))
            .await
            .expect("connect");
        crate::migrate(&pool).await.expect("migrate");
        Fixture { _dir: dir, pool }
    }

    async fn insert_printer(pool: &SqlitePool, id: &str, serial: &str) {
        sqlx::query(
            "INSERT INTO printers (id, serial, registration, secret_ref, tls_pin) \
             VALUES (?1, ?2, '{}', NULL, NULL)",
        )
        .bind(id)
        .bind(serial)
        .execute(pool)
        .await
        .expect("insert printer");
    }

    async fn insert_spool(pool: &SqlitePool, id: &str) {
        let mut spool = Spool::create(SpoolInput {
            manufacturer: "Bambu Lab".to_owned(),
            name: "PLA Basic".to_owned(),
            material: MaterialType::Pla,
            color_hex: "#ff0000".to_owned(),
            color_name: None,
            nominal_weight_g: 1_000,
            remaining_weight_g: 1_000,
            purchase_cost: None,
            note: None,
        })
        .expect("spool");
        spool.id = id.to_owned();
        crate::spools::insert(pool, &spool)
            .await
            .expect("insert spool");
    }

    #[tokio::test]
    async fn insert_and_list_roundtrip() {
        let fixture = fixture().await;
        insert_printer(&fixture.pool, "p1", "SERIAL1").await;
        insert_spool(&fixture.pool, "s1").await;

        let link = AmsSpoolLink::create("p1", 0, 2, "s1");
        insert(&fixture.pool, &link).await.expect("insert link");

        let all = list(&fixture.pool).await.expect("list");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0], link);

        let own = list_for_printer(&fixture.pool, "p1").await.expect("own");
        assert_eq!(own.len(), 1);
        let foreign = list_for_printer(&fixture.pool, "p2")
            .await
            .expect("foreign");
        assert!(foreign.is_empty());
    }

    #[tokio::test]
    async fn duplicate_slot_and_duplicate_spool_are_rejected() {
        let fixture = fixture().await;
        insert_printer(&fixture.pool, "p1", "SERIAL1").await;
        insert_spool(&fixture.pool, "s1").await;
        insert_spool(&fixture.pool, "s2").await;

        insert(&fixture.pool, &AmsSpoolLink::create("p1", 0, 0, "s1"))
            .await
            .expect("first link");

        // Тот же слот с другой катушкой — конфликт первичного ключа.
        let result = insert(&fixture.pool, &AmsSpoolLink::create("p1", 0, 0, "s2")).await;
        assert!(result.is_err());

        // Та же катушка в другом слоте — конфликт UNIQUE по spool_id.
        let result = insert(&fixture.pool, &AmsSpoolLink::create("p1", 0, 1, "s1")).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn deleting_spool_or_printer_cascades_links() {
        let fixture = fixture().await;
        insert_printer(&fixture.pool, "p1", "SERIAL1").await;
        insert_spool(&fixture.pool, "s1").await;
        insert(&fixture.pool, &AmsSpoolLink::create("p1", 0, 0, "s1"))
            .await
            .expect("link");

        crate::spools::delete(&fixture.pool, "s1")
            .await
            .expect("delete spool");
        assert!(list(&fixture.pool).await.expect("list").is_empty());

        insert_spool(&fixture.pool, "s1").await;
        insert(&fixture.pool, &AmsSpoolLink::create("p1", 0, 0, "s1"))
            .await
            .expect("link again");
        sqlx::query("DELETE FROM printers WHERE id = 'p1'")
            .execute(&fixture.pool)
            .await
            .expect("delete printer");
        assert!(list(&fixture.pool).await.expect("list").is_empty());
    }

    #[tokio::test]
    async fn delete_by_slot_removes_only_that_link() {
        let fixture = fixture().await;
        insert_printer(&fixture.pool, "p1", "SERIAL1").await;
        insert_spool(&fixture.pool, "s1").await;
        insert_spool(&fixture.pool, "s2").await;
        insert(&fixture.pool, &AmsSpoolLink::create("p1", 0, 0, "s1"))
            .await
            .expect("link 1");
        insert(&fixture.pool, &AmsSpoolLink::create("p1", 0, 1, "s2"))
            .await
            .expect("link 2");

        assert!(
            delete_by_slot(&fixture.pool, "p1", 0, 0)
                .await
                .expect("delete")
        );
        let remaining = list(&fixture.pool).await.expect("list");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].spool_id, "s2");

        assert!(
            !delete_by_slot(&fixture.pool, "p1", 0, 0)
                .await
                .expect("delete again")
        );
    }

    #[tokio::test]
    async fn update_remaining_changes_weight() {
        let fixture = fixture().await;
        insert_spool(&fixture.pool, "s1").await;

        assert!(
            update_remaining(&fixture.pool, "s1", 400, "2026-12-04T00:00:00Z")
                .await
                .expect("update")
        );
        let spool = crate::spools::get(&fixture.pool, "s1")
            .await
            .expect("get")
            .expect("present");
        assert_eq!(spool.remaining_weight_g, 400);
    }
}
