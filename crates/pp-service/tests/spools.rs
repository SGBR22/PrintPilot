//! Интеграционные тесты сервиса склада: сценарии, ошибки, журнал событий.

use pp_domain::{Currency, MaterialType, Money, SpoolInput};
use pp_service::{ServiceError, SpoolService};
use pp_store::{connect, events, migrate};
use sqlx::SqlitePool;

struct Fixture {
    _dir: tempfile::TempDir,
    pool: SqlitePool,
    service: SpoolService,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    migrate(&pool).await.expect("migrate");
    let service = SpoolService::new(pool.clone());
    Fixture {
        _dir: dir,
        pool,
        service,
    }
}

fn input(manufacturer: &str, name: &str, remaining: i64) -> SpoolInput {
    SpoolInput {
        manufacturer: manufacturer.to_owned(),
        name: name.to_owned(),
        material: MaterialType::Petg,
        color_hex: "#2f7fd8".to_owned(),
        color_name: Some("Blue".to_owned()),
        nominal_weight_g: 1_000,
        remaining_weight_g: remaining,
        purchase_cost: Some(Money::new(2_190, Currency::Rub).expect("cost")),
        note: None,
    }
}

#[tokio::test]
async fn create_list_and_summary() {
    let fixture = fixture().await;

    let first = fixture
        .service
        .create(input("Bambu Lab", "PETG HF", 900))
        .await
        .expect("create 1");
    let second = fixture
        .service
        .create(input("eSun", "PETG Solid", 400))
        .await
        .expect("create 2");

    assert_eq!(first.remaining_percent, 90.0);
    assert_ne!(first.spool.id, second.spool.id);

    let list = fixture.service.list().await.expect("list");
    assert_eq!(list.items.len(), 2);
    assert_eq!(list.summary.count, 2);
    assert_eq!(list.summary.remaining_total_g, 1_300);
    assert_eq!(list.summary.nominal_total_g, 2_000);
    assert_eq!(list.summary.remaining_percent, 65.0);

    let single = fixture
        .service
        .get(&first.spool.id)
        .await
        .expect("get by id");
    assert_eq!(single.spool.name, "PETG HF");
}

#[tokio::test]
async fn create_records_audit_event() {
    let fixture = fixture().await;
    fixture
        .service
        .create(input("Bambu Lab", "PETG HF", 1_000))
        .await
        .expect("create");

    let recent = events::recent(&fixture.pool, 5).await.expect("events");
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].kind, "spool_added");
    assert!(recent[0].message.contains("PETG HF"));
}

#[tokio::test]
async fn replace_changes_weight_and_keeps_identity() {
    let fixture = fixture().await;
    let created = fixture
        .service
        .create(input("Bambu Lab", "PETG HF", 900))
        .await
        .expect("create");

    let mut patch = input("Bambu Lab", "PETG HF", 120);
    patch.purchase_cost = None;
    let updated = fixture
        .service
        .replace(&created.spool.id, patch, None)
        .await
        .expect("replace");

    assert_eq!(updated.spool.id, created.spool.id);
    assert_eq!(updated.spool.added_at, created.spool.added_at);
    assert_eq!(updated.remaining_percent, 12.0);
    assert_eq!(updated.spool.purchase_cost, None);

    let kinds: Vec<String> = events::recent(&fixture.pool, 5)
        .await
        .expect("events")
        .into_iter()
        .map(|event| event.kind)
        .collect();
    assert_eq!(kinds, vec!["spool_updated", "spool_added"]);
}

#[tokio::test]
async fn delete_removes_spool_and_records_event() {
    let fixture = fixture().await;
    let created = fixture
        .service
        .create(input("Bambu Lab", "PETG HF", 900))
        .await
        .expect("create");

    fixture
        .service
        .delete(&created.spool.id)
        .await
        .expect("delete");

    let list = fixture.service.list().await.expect("list");
    assert!(list.items.is_empty());
    assert_eq!(list.summary.count, 0);

    let recent = events::recent(&fixture.pool, 5).await.expect("events");
    assert_eq!(recent[0].kind, "spool_deleted");
}

#[tokio::test]
async fn missing_spool_reports_not_found() {
    let fixture = fixture().await;

    let error = fixture.service.get("nope").await.expect_err("missing");
    assert_eq!(error.code(), "not_found");

    let error = fixture
        .service
        .replace("nope", input("A", "B", 10), None)
        .await
        .expect_err("missing replace");
    assert_eq!(error.code(), "not_found");

    let error = fixture
        .service
        .delete("nope")
        .await
        .expect_err("missing delete");
    assert_eq!(error.code(), "not_found");
}

#[tokio::test]
async fn invalid_weight_is_rejected_before_storage() {
    let fixture = fixture().await;
    let error = fixture
        .service
        .create(input("Bambu Lab", "PETG HF", 2_000))
        .await
        .expect_err("остаток больше номинала");

    assert_eq!(error.code(), "validation_error");
    assert!(matches!(error, ServiceError::Domain(_)));
    assert_eq!(fixture.service.list().await.expect("list").items.len(), 0);
    assert_eq!(events::count(&fixture.pool).await.expect("events"), 0);
}

#[tokio::test]
async fn failed_update_does_not_change_stored_row() {
    let fixture = fixture().await;
    let created = fixture
        .service
        .create(input("Bambu Lab", "PETG HF", 900))
        .await
        .expect("create");

    let error = fixture
        .service
        .replace(
            &created.spool.id,
            input("Bambu Lab", "PETG HF", 5_000),
            None,
        )
        .await
        .expect_err("replace must fail");
    assert_eq!(error.code(), "validation_error");

    let stored = fixture
        .service
        .get(&created.spool.id)
        .await
        .expect("still there");
    assert_eq!(stored.spool.remaining_weight_g, 900);
}

#[tokio::test]
async fn event_log_failure_does_not_fail_or_duplicate_the_spool() {
    let fixture = fixture().await;
    sqlx::query("DROP TABLE app_events")
        .execute(&fixture.pool)
        .await
        .expect("drop events");

    let created = fixture
        .service
        .create(input("Bambu Lab", "PLA Basic", 800))
        .await
        .expect("create succeeds without event log");
    fixture
        .service
        .replace(
            &created.spool.id,
            input("Bambu Lab", "PLA Basic", 700),
            None,
        )
        .await
        .expect("replace succeeds without event log");

    let spools = fixture.service.list().await.expect("list");
    assert_eq!(spools.items.len(), 1);
    assert_eq!(spools.items[0].spool.remaining_weight_g, 700);
}
