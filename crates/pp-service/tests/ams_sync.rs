//! Интеграционные тесты синхронизации AMS со складом катушек.

use pp_domain::printers::{AmsState, AmsTray, AmsUnit};
use pp_domain::{AmsImportAction, AmsImportDecision, MaterialType, Spool, SpoolInput};
use pp_service::{AmsSyncService, SpoolService};
use pp_store::{connect, migrate, spools};
use sqlx::SqlitePool;

struct Fixture {
    _dir: tempfile::TempDir,
    pool: SqlitePool,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    migrate(&pool).await.expect("migrate");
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

fn spool_input(name: &str, remaining: i64) -> SpoolInput {
    SpoolInput {
        manufacturer: "Bambu Lab".to_owned(),
        name: name.to_owned(),
        material: MaterialType::Pla,
        color_hex: "#ff0000".to_owned(),
        color_name: None,
        nominal_weight_g: 1_000,
        remaining_weight_g: remaining,
        purchase_cost: None,
        note: None,
    }
}

fn tray(slot: u8, material: Option<&str>, color: Option<&str>, percent: Option<u8>) -> AmsTray {
    AmsTray {
        slot,
        material: material.map(str::to_owned),
        color: color.map(str::to_owned),
        remaining_percent: percent,
        active: false,
        uuid: None,
    }
}

fn ams(units: Vec<AmsUnit>) -> AmsState {
    AmsState {
        units,
        empty_slots: Vec::new(),
    }
}

fn unit(index: u8, trays: Vec<AmsTray>) -> AmsUnit {
    AmsUnit {
        index,
        humidity: None,
        temperature: None,
        trays,
    }
}

fn decision_create(unit: u8, slot: u8, input: SpoolInput) -> AmsImportDecision {
    AmsImportDecision {
        ams_unit: unit,
        slot,
        action: AmsImportAction::CreateNew,
        spool: Some(input),
        spool_id: None,
        previous_empty: false,
    }
}

fn decision_link(unit: u8, slot: u8, spool_id: &str) -> AmsImportDecision {
    AmsImportDecision {
        ams_unit: unit,
        slot,
        action: AmsImportAction::LinkExisting,
        spool: None,
        spool_id: Some(spool_id.to_owned()),
        previous_empty: false,
    }
}

fn decision_skip(unit: u8, slot: u8) -> AmsImportDecision {
    AmsImportDecision {
        ams_unit: unit,
        slot,
        action: AmsImportAction::Skip,
        spool: None,
        spool_id: None,
        previous_empty: false,
    }
}

#[tokio::test]
async fn plan_suggests_create_and_link_without_duplicates() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let existing = Spool::create(spool_input("PLA Red", 500)).expect("spool");
    spools::insert(&fixture.pool, &existing)
        .await
        .expect("insert");

    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(
        0,
        vec![
            tray(0, Some("PLA"), Some("#FF0000"), Some(80)),
            tray(1, Some("PETG"), Some("#00FF00"), Some(50)),
            tray(2, None, None, None),
        ],
    )]);

    let view = service.plan("p1", &state).await.expect("plan");
    assert_eq!(view.trays.len(), 3);
    assert_eq!(view.trays[2].status, pp_domain::AmsTrayImportStatus::Empty);
    assert_eq!(
        view.trays[0].status,
        pp_domain::AmsTrayImportStatus::MatchesExisting
    );
    assert_eq!(view.trays[0].candidates.len(), 1);
    assert_eq!(view.trays[1].status, pp_domain::AmsTrayImportStatus::New);
}

#[tokio::test]
async fn confirm_creates_spool_and_link_and_rejects_duplicate() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(
        0,
        vec![
            tray(0, Some("PLA"), Some("#FF0000"), Some(80)),
            tray(1, Some("PETG"), Some("#00FF00"), Some(50)),
        ],
    )]);

    let result = service
        .confirm(
            "p1",
            &state,
            vec![
                decision_create(0, 0, spool_input("PLA Red AMS", 800)),
                decision_create(0, 1, {
                    let mut input = spool_input("PETG Green", 500);
                    input.material = MaterialType::Petg;
                    input.color_hex = "#00ff00".to_owned();
                    input
                }),
            ],
        )
        .await
        .expect("confirm");
    assert_eq!(result.created.len(), 2);

    // Повторный план: оба слота привязаны, новых предложений нет.
    let view = service.plan("p1", &state).await.expect("plan again");
    assert!(
        view.trays
            .iter()
            .all(|tray| tray.status == pp_domain::AmsTrayImportStatus::Linked)
    );

    // Повторный импорт того же слота — доменная ошибка, а не дубликат.
    let duplicate = service
        .confirm(
            "p1",
            &state,
            vec![decision_create(0, 0, spool_input("Dupe", 900))],
        )
        .await;
    assert!(duplicate.is_err());

    // Привязка к уже привязанной катушке — тоже ошибка.
    let linked_id = result.created[0].spool.id.clone();
    let dupe_link = service
        .confirm("p1", &state, vec![decision_link(0, 1, &linked_id)])
        .await;
    assert!(dupe_link.is_err());
}

#[tokio::test]
async fn confirm_link_existing_and_skip() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let existing = Spool::create(spool_input("PLA Red", 500)).expect("spool");
    spools::insert(&fixture.pool, &existing)
        .await
        .expect("insert");

    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(
        0,
        vec![
            tray(0, Some("PLA"), Some("#FF0000"), Some(80)),
            tray(1, Some("ABS"), None, None),
        ],
    )]);

    let result = service
        .confirm(
            "p1",
            &state,
            vec![decision_link(0, 0, &existing.id), decision_skip(0, 1)],
        )
        .await
        .expect("confirm");
    assert_eq!(result.linked.len(), 1);
    assert_eq!(result.linked[0].spool_id, existing.id);
    assert_eq!(result.skipped, 1);

    // Привязка к несуществующей катушке — ошибка.
    let missing = service
        .confirm("p1", &state, vec![decision_link(0, 1, "missing-id")])
        .await;
    assert!(missing.is_err());
}

#[tokio::test]
async fn spool_linked_on_another_printer_is_not_offered() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    insert_printer(&fixture.pool, "p2", "SERIAL2").await;
    let existing = Spool::create(spool_input("PLA Red", 500)).expect("spool");
    spools::insert(&fixture.pool, &existing)
        .await
        .expect("insert");
    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(
        0,
        vec![tray(0, Some("PLA"), Some("#FF0000"), Some(80))],
    )]);
    let link = || vec![decision_link(0, 0, &existing.id)];
    service.confirm("p1", &state, link()).await.expect("link");

    let view = service.plan("p2", &state).await.expect("plan");
    assert_eq!(view.trays[0].status, pp_domain::AmsTrayImportStatus::New);
    let error = service
        .confirm("p2", &state, link())
        .await
        .expect_err("spool is taken");
    assert_eq!(error.code(), "validation_error");
}

#[tokio::test]
async fn confirm_rejects_decision_for_absent_tray() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, None)])]);

    let result = service
        .confirm(
            "p1",
            &state,
            vec![decision_create(0, 5, spool_input("Ghost", 1_000))],
        )
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn plan_refreshes_linked_weights_only_downward() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, Some(40))])]);

    // Создаём катушку с полным остатком и привязываем через импорт.
    service
        .confirm(
            "p1",
            &state,
            vec![decision_create(0, 0, spool_input("PLA Full", 1_000))],
        )
        .await
        .expect("confirm");

    // Следующий план уменьшает остаток до 40 % по телеметрии.
    let view = service.plan("p1", &state).await.expect("plan");
    assert_eq!(view.refreshed_weights, 1);

    let list = SpoolService::new(fixture.pool.clone())
        .list()
        .await
        .expect("list");
    let spool = list
        .items
        .iter()
        .find(|item| item.spool.name == "PLA Full")
        .expect("created spool");
    assert_eq!(spool.spool.remaining_weight_g, 400);

    // Повторный план ничего не обновляет: остаток уже синхронизирован.
    let view = service.plan("p1", &state).await.expect("plan again");
    assert_eq!(view.refreshed_weights, 0);
}

#[tokio::test]
async fn failed_decision_rolls_back_whole_confirm() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(
        0,
        vec![
            tray(0, Some("PLA"), Some("#FF0000"), Some(80)),
            tray(1, Some("PLA"), Some("#FF0000"), Some(80)),
        ],
    )]);

    // Первое решение валидно, второе ссылается на несуществующую катушку.
    let result = service
        .confirm(
            "p1",
            &state,
            vec![
                decision_create(0, 0, spool_input("PLA Red", 800)),
                decision_link(0, 1, "missing"),
            ],
        )
        .await;
    assert!(result.is_err());
    assert!(spools::list(&fixture.pool).await.expect("list").is_empty());
    assert!(
        pp_store::ams_links::list(&fixture.pool)
            .await
            .expect("links")
            .is_empty()
    );

    // Повтор без ошибочного решения проходит: слот не остался занят.
    let ok = service
        .confirm(
            "p1",
            &state,
            vec![decision_create(0, 0, spool_input("PLA Red", 800))],
        )
        .await
        .expect("retry");
    assert_eq!(ok.created.len(), 1);
}

#[tokio::test]
async fn unlink_frees_slot_and_keeps_spool() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let state = ams(vec![unit(
        0,
        vec![tray(0, Some("PLA"), Some("#FF0000"), Some(80))],
    )]);
    service
        .confirm(
            "p1",
            &state,
            vec![decision_create(0, 0, spool_input("PLA Red", 800))],
        )
        .await
        .expect("confirm");

    assert!(service.unlink("p1", 0, 0).await.expect("unlink"));
    assert!(!service.unlink("p1", 0, 0).await.expect("unlink again"));
    assert_eq!(spools::list(&fixture.pool).await.expect("list").len(), 1);

    let view = service.plan("p1", &state).await.expect("plan");
    assert_ne!(view.trays[0].status, pp_domain::AmsTrayImportStatus::Linked);
}

#[tokio::test]
async fn concurrent_refresh_records_one_usage_event() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let full = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, Some(100))])]);
    service
        .confirm(
            "p1",
            &full,
            vec![decision_create(0, 0, spool_input("PLA", 1_000))],
        )
        .await
        .expect("confirm");

    // Фоновая задача и экран импорта видят один и тот же снимок одновременно.
    let state = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, Some(40))])]);
    let (first, second) = tokio::join!(
        service.refresh_weights("p1", &state),
        service.refresh_weights("p1", &state)
    );
    assert_eq!(first.expect("first") + second.expect("second"), 1);

    let events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM app_events WHERE kind = 'ams_usage'")
            .fetch_one(&fixture.pool)
            .await
            .expect("count");
    assert_eq!(events, 1);
}

#[tokio::test]
async fn replaced_spool_is_unlinked_not_charged() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let low = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, Some(20))])]);
    service
        .confirm(
            "p1",
            &low,
            vec![decision_create(0, 0, spool_input("Old", 200))],
        )
        .await
        .expect("confirm");

    // В слот поставили новую катушку того же цвета: AMS показывает 100 %.
    let fresh = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, Some(100))])]);
    assert_eq!(
        service
            .refresh_weights("p1", &fresh)
            .await
            .expect("refresh"),
        0
    );
    // Новая катушка расходуется — старая запись склада больше не трогается.
    let used = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, Some(10))])]);
    assert_eq!(
        service.refresh_weights("p1", &used).await.expect("refresh"),
        0
    );

    let old = spools::list(&fixture.pool)
        .await
        .expect("list")
        .into_iter()
        .find(|spool| spool.name == "Old")
        .expect("old spool");
    assert_eq!(old.remaining_weight_g, 200);
}

#[tokio::test]
async fn new_spool_is_offered_once_and_charged_to_its_own_record() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let with = |uuid: &str, percent| {
        let mut tray = tray(0, Some("PLA"), Some("#FF0000FF"), Some(percent));
        tray.uuid = Some(uuid.to_owned());
        ams(vec![unit(0, vec![tray])])
    };
    service
        .confirm(
            "p1",
            &with("A1", 30),
            vec![decision_create(0, 0, spool_input("Old", 300))],
        )
        .await
        .expect("confirm");
    assert!(service.changes().await.expect("changes").is_empty());

    // Остаток почти тот же: замену выдаёт только метка.
    let fresh = with("B2", 28);
    service.refresh_weights("p1", &fresh).await.expect("track");
    service.refresh_weights("p1", &fresh).await.expect("again");
    let changes = service.changes().await.expect("changes");
    assert_eq!(changes.len(), 1);
    let previous = changes[0].previous.clone().expect("previous");
    assert_eq!(
        (previous.name.as_str(), previous.remaining_weight_g),
        ("Old", 300)
    );

    let mut create = decision_create(0, 0, spool_input("New", 280));
    create.previous_empty = true;
    service
        .confirm("p1", &fresh, vec![create])
        .await
        .expect("answer");
    assert!(service.changes().await.expect("changes").is_empty());
    assert_eq!(
        service
            .refresh_weights("p1", &with("B2", 20))
            .await
            .expect("spend"),
        1
    );
    let mut left: Vec<_> = spools::list(&fixture.pool)
        .await
        .expect("list")
        .into_iter()
        .map(|spool| (spool.name, spool.remaining_weight_g))
        .collect();
    left.sort();
    assert_eq!(left, [("New".to_owned(), 200), ("Old".to_owned(), 0)]);
}

#[tokio::test]
async fn skipped_spool_is_not_asked_again_after_empty_slot() {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let service = AmsSyncService::new(fixture.pool.clone());
    let empty = AmsState {
        units: Vec::new(),
        empty_slots: vec![(0, 0)],
    };
    let pla = ams(vec![unit(0, vec![tray(0, Some("PLA"), None, None)])]);
    let petg = ams(vec![unit(0, vec![tray(0, Some("PETG"), None, None)])]);
    let step = async |state: &AmsState| {
        service.refresh_weights("p1", state).await.expect("track");
        service.changes().await.expect("changes").len()
    };
    assert_eq!(step(&pla).await, 0, "первый отчёт — не замена");
    assert_eq!(step(&empty).await, 0);
    assert_eq!(step(&pla).await, 1, "катушку вставили в пустой слот");
    service
        // Принтер уже выключен: снимка нет, но отказаться можно.
        .confirm("p1", &AmsState::default(), vec![decision_skip(0, 0)])
        .await
        .expect("skip");
    assert_eq!(step(&pla).await, 0);
    assert_eq!(step(&empty).await, 0);
    assert_eq!(step(&pla).await, 0, "ту же катушку вернули");
    assert_eq!(step(&petg).await, 1, "другая катушка — новый вопрос");
}

async fn usage(pool: &SqlitePool) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT json_extract(payload, '$.spent_g') FROM app_events \
         WHERE kind = 'ams_usage' ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .expect("usage")
}

async fn only_spool(pool: &SqlitePool) -> Spool {
    spools::list(pool).await.expect("list").remove(0)
}

fn pla(percent: u8) -> AmsState {
    ams(vec![unit(
        0,
        vec![tray(0, Some("PLA"), None, Some(percent))],
    )])
}

/// Карточка на 1000 г, привязанная к слоту, где осталось 40 %.
async fn linked_at_forty() -> (Fixture, AmsSyncService) {
    let fixture = fixture().await;
    insert_printer(&fixture.pool, "p1", "SERIAL1").await;
    let spool = Spool::create(spool_input("PLA", 1_000)).expect("spool");
    spools::insert(&fixture.pool, &spool).await.expect("insert");
    let service = AmsSyncService::new(fixture.pool.clone());
    service
        .confirm("p1", &pla(40), vec![decision_link(0, 0, &spool.id)])
        .await
        .expect("link");
    service
        .refresh_weights("p1", &pla(40))
        .await
        .expect("align");
    (fixture, service)
}

#[tokio::test]
async fn linking_aligns_stock_without_usage_and_drop_is_charged() {
    let (fixture, service) = linked_at_forty().await;
    assert_eq!(only_spool(&fixture.pool).await.remaining_weight_g, 400);
    assert!(usage(&fixture.pool).await.is_empty());

    // Печать шла, пока программа была закрыта: новый сервис видит только базу.
    drop(service);
    AmsSyncService::new(fixture.pool.clone())
        .refresh_weights("p1", &pla(35))
        .await
        .expect("spend");
    assert_eq!(only_spool(&fixture.pool).await.remaining_weight_g, 350);
    assert_eq!(usage(&fixture.pool).await, [50]);
}

#[tokio::test]
async fn stale_card_is_aligned_again_without_second_usage() {
    let (fixture, service) = linked_at_forty().await;
    service
        .refresh_weights("p1", &pla(35))
        .await
        .expect("spend");

    let id = only_spool(&fixture.pool).await.id;
    SpoolService::new(fixture.pool.clone())
        .replace(&id, spool_input("PLA", 400), None)
        .await
        .expect("stale save");
    service
        .refresh_weights("p1", &pla(35))
        .await
        .expect("align");
    assert_eq!(only_spool(&fixture.pool).await.remaining_weight_g, 350);
    assert_eq!(usage(&fixture.pool).await, [50]);
}

#[tokio::test]
async fn failed_usage_event_rolls_back_and_is_charged_once_later() {
    let (fixture, service) = linked_at_forty().await;
    sqlx::query(
        "CREATE TRIGGER no_usage BEFORE INSERT ON app_events WHEN NEW.kind = 'ams_usage' \
         BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    )
    .execute(&fixture.pool)
    .await
    .expect("trigger");
    assert!(service.refresh_weights("p1", &pla(35)).await.is_err());
    assert_eq!(only_spool(&fixture.pool).await.remaining_weight_g, 400);
    let slots = pp_store::ams_slots::list(&fixture.pool, Some("p1"))
        .await
        .expect("slots");
    assert_eq!(slots[0].percent, Some(40));

    sqlx::query("DROP TRIGGER no_usage")
        .execute(&fixture.pool)
        .await
        .expect("drop");
    for _ in 0..2 {
        service
            .refresh_weights("p1", &pla(35))
            .await
            .expect("retry");
    }
    assert_eq!(only_spool(&fixture.pool).await.remaining_weight_g, 350);
    assert_eq!(usage(&fixture.pool).await, [50]);
}

#[tokio::test]
async fn answer_about_linked_slot_does_not_lose_usage() {
    let (fixture, service) = linked_at_forty().await;
    service
        .confirm("p1", &pla(35), vec![decision_skip(0, 0)])
        .await
        .expect("skip");
    service
        .refresh_weights("p1", &pla(35))
        .await
        .expect("spend");
    assert_eq!(usage(&fixture.pool).await, [50]);
}
