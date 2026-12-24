//! Интеграционные тесты истории печати.

use chrono::{DateTime, Duration, Utc};
use pp_domain::history::{FilamentSource, JobResult, PlanFilament, SliceDetails};
use pp_domain::printers::{
    AmsState, AmsTray, AmsUnit, ConnectionState, Printer, PrinterConnection, PrinterProtocol,
    PrinterSnapshot, Telemetry,
};
use pp_domain::{AmsSpoolLink, MaterialType, Spool, SpoolInput};
use pp_service::{AmsSyncService, HistoryFilter, HistoryService};
use pp_store::{ams_links, connect, migrate, spools};
use serde_json::json;
use sqlx::SqlitePool;

async fn fixture() -> (tempfile::TempDir, SqlitePool, Spool) {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    migrate(&pool).await.expect("migrate");
    sqlx::query(
        "INSERT INTO printers (id, serial, registration, secret_ref, tls_pin) \
         VALUES ('p1', 'SN1', '{}', NULL, NULL)",
    )
    .execute(&pool)
    .await
    .expect("printer");
    let spool = Spool::create(SpoolInput {
        manufacturer: "Bambu Lab".to_owned(),
        name: "PLA".to_owned(),
        material: MaterialType::Pla,
        color_hex: "#ff0000".to_owned(),
        color_name: None,
        nominal_weight_g: 1_000,
        remaining_weight_g: 800,
        purchase_cost: None,
        note: None,
    })
    .expect("spool");
    spools::insert(&pool, &spool).await.expect("insert spool");
    ams_links::insert(&pool, &AmsSpoolLink::create("p1", 0, 1, &spool.id))
        .await
        .expect("link");
    // Расход считается от процента, который AMS сообщил раньше.
    AmsSyncService::new(pool.clone())
        .refresh_weights("p1", &ams(80))
        .await
        .expect("first report");
    (dir, pool, spool)
}

fn ams(percent: u8) -> AmsState {
    AmsState {
        units: vec![AmsUnit {
            index: 0,
            trays: vec![AmsTray {
                slot: 1,
                material: Some("PLA".into()),
                color: Some("#FF0000".into()),
                remaining_percent: Some(percent),
                ..AmsTray::default()
            }],
            ..AmsUnit::default()
        }],
        empty_slots: Vec::new(),
    }
}

fn snapshot(state: &str, percent: u8) -> PrinterSnapshot {
    let mut telemetry = Telemetry {
        state: Some(state.into()),
        progress_percent: Some(50),
        remaining_minutes: Some(20),
        ams: Some(ams(percent)),
        ..Telemetry::default()
    };
    telemetry.task.name = Some("Кубик".into());
    telemetry.task.state_known = true;
    telemetry.task.start_mapping = Some(vec![Some((0, 1))]);
    PrinterSnapshot {
        printer: Printer {
            id: "p1".into(),
            name: "P1S".into(),
            serial: "SN1".into(),
            model: None,
            connection: PrinterConnection::Local {
                address: std::net::Ipv4Addr::LOCALHOST.into(),
                protocol: PrinterProtocol::Bambu,
                port: None,
            },
        },
        connection: ConnectionState::Connected,
        stale: false,
        received_at: None,
        telemetry,
        capabilities: Default::default(),
    }
}

fn plan() -> Vec<PlanFilament> {
    vec![PlanFilament {
        id: 1,
        material: Some("PLA".into()),
        color_hex: Some("#ff0000".into()),
        grams: 42.5,
        meters: 14.0,
    }]
}

async fn remaining(pool: &SqlitePool, id: &str) -> i64 {
    let all = spools::list(pool).await.expect("spools");
    all.iter()
        .find(|spool| spool.id == id)
        .expect("spool")
        .remaining_weight_g
}

#[tokio::test]
async fn job_survives_restart_and_never_touches_stock_twice() {
    let (_dir, pool, spool) = fixture().await;
    let start = Utc::now() - Duration::minutes(1);
    let sync = AmsSyncService::new(pool.clone());
    let history = HistoryService::new(pool.clone());
    let job = history
        .observe(&snapshot("RUNNING", 80), start)
        .await
        .expect("observe")
        .expect("job opened");
    history
        .set_details(
            &job.id,
            Some("Кубик"),
            SliceDetails {
                plan: plan(),
                ..SliceDetails::default()
            },
            None,
        )
        .await
        .expect("plan");
    assert_eq!(remaining(&pool, &spool.id).await, 800);

    // Приложение перезапустили: та же запись продолжается.
    let history = HistoryService::new(pool.clone());
    let mut stale = snapshot("FINISH", 76);
    stale.stale = true;
    assert!(
        history
            .observe(&stale, Utc::now())
            .await
            .expect("stale")
            .is_none()
    );
    let again = history
        .observe(&snapshot("RUNNING", 80), Utc::now())
        .await
        .expect("observe")
        .expect("same job");
    assert_eq!(again.id, job.id);

    // AMS списывает 40 г со склада, история — только показывает план.
    sync.refresh_weights("p1", &ams(76))
        .await
        .expect("ams usage");
    assert_eq!(remaining(&pool, &spool.id).await, 760);
    for _ in 0..2 {
        // FINISH держится на принтере: второй отчёт новой записи не создаёт.
        let open = history.observe(&snapshot("FINISH", 76), Utc::now()).await;
        assert!(open.expect("finish").is_none());
    }
    history.settle("p1", Utc::now()).await.expect("settle");
    assert_eq!(remaining(&pool, &spool.id).await, 760);

    let view = history.list(&HistoryFilter::default()).await.expect("list");
    assert_eq!(view.items.len(), 1);
    let done = &view.items[0];
    assert_eq!((done.result, done.progress), (JobResult::Finished, 100));
    assert_eq!(done.filament_source, Some(FilamentSource::Slicer));
    assert_eq!(done.filaments.len(), 1);
    assert_eq!(done.filaments[0].grams, Some(42.5));
    assert_eq!(
        done.filaments[0].spool_id.as_deref(),
        Some(spool.id.as_str())
    );
    assert_eq!((view.totals.jobs, view.totals.grams), (1, 42.5));
}

#[tokio::test]
async fn cancelled_job_uses_ams_and_accepts_late_cancel_code() {
    let (_dir, pool, spool) = fixture().await;
    let sync = AmsSyncService::new(pool.clone());
    let history = HistoryService::new(pool.clone());
    let start = Utc::now() - Duration::minutes(1);
    history
        .observe(&snapshot("RUNNING", 80), start)
        .await
        .expect("observe");
    history
        .observe(&snapshot("FAILED", 80), Utc::now())
        .await
        .expect("failed");
    let mut late = snapshot("FAILED", 80);
    late.telemetry.task.cancelled = true;
    history
        .observe(&late, Utc::now())
        .await
        .expect("cancel code");
    // Остаток пришёл уже после конца печати.
    sync.refresh_weights("p1", &ams(79))
        .await
        .expect("ams usage");
    history.settle("p1", Utc::now()).await.expect("settle");

    let filter = HistoryFilter {
        days: Some(7),
        printer_id: Some("p1".into()),
        result: Some(JobResult::Cancelled),
    };
    let view = history.list(&filter).await.expect("list");
    assert_eq!(view.totals.cancelled, 1);
    assert_eq!(view.items[0].filament_source, Some(FilamentSource::Ams));
    assert_eq!(view.items[0].filaments[0].grams, Some(10.0));

    // Удаление катушки и принтера историю не стирает.
    sqlx::query("DELETE FROM spools WHERE id = ?1")
        .bind(&spool.id)
        .execute(&pool)
        .await
        .expect("delete spool");
    sqlx::query("DELETE FROM printers")
        .execute(&pool)
        .await
        .expect("delete printer");
    let view = history.list(&HistoryFilter::default()).await.expect("list");
    assert_eq!(view.items[0].printer_id, None);
    assert_eq!(view.items[0].printer_name, "P1S");
    assert_eq!(view.items[0].filaments[0].spool_id, None);
    assert_eq!(view.items[0].filaments[0].grams, Some(10.0));
}

/// Печать закончилась, пока приложение не видело принтер.
#[tokio::test]
async fn gap_does_not_stretch_the_job_or_lose_usage() {
    let (_dir, pool, spool) = fixture().await;
    let sync = AmsSyncService::new(pool.clone());
    let history = HistoryService::new(pool.clone());
    let seen = Utc::now() - Duration::hours(70);
    let job = history
        .observe(&snapshot("RUNNING", 80), seen)
        .await
        .expect("observe")
        .expect("opened");

    // Первый отчёт после подключения — без состояния: старое не в счёт.
    let mut partial = snapshot("RUNNING", 80);
    partial.telemetry.task.state_known = false;
    history
        .observe(&partial, Utc::now())
        .await
        .expect("old state");
    partial.telemetry.task.state_known = true;
    partial.telemetry.state = None;
    history
        .observe(&partial, Utc::now())
        .await
        .expect("no state");

    history
        .observe(&snapshot("FINISH", 70), Utc::now())
        .await
        .expect("finish");
    sync.refresh_weights("p1", &ams(70))
        .await
        .expect("ams usage");
    history.settle("p1", Utc::now()).await.expect("settle");

    let view = history.list(&HistoryFilter::default()).await.expect("list");
    let done = &view.items[0];
    assert_eq!((view.items.len(), done.id.as_str()), (1, job.id.as_str()));
    // Оставалось 20 минут — столько и записано, а не трое суток.
    assert_eq!(done.duration_s, 20 * 60);
    assert_eq!(done.filament_source, Some(FilamentSource::Ams));
    assert_eq!(done.filaments[0].grams, Some(100.0));
    assert_eq!(
        done.filaments[0].spool_id.as_deref(),
        Some(spool.id.as_str())
    );
}

#[tokio::test]
async fn same_file_started_after_a_gap_is_a_second_job() {
    let (_dir, pool, _) = fixture().await;
    let history = HistoryService::new(pool);
    let seen = Utc::now() - Duration::hours(5);
    history
        .observe(&snapshot("RUNNING", 80), seen)
        .await
        .expect("observe");
    let mut again = snapshot("RUNNING", 80);
    again.telemetry.task.started_at = Some(Utc::now() - Duration::hours(1));
    history.observe(&again, Utc::now()).await.expect("observe");
    let view = history.list(&HistoryFilter::default()).await.expect("list");
    let results: Vec<_> = view.items.iter().map(|job| job.result).collect();
    assert_eq!(results, [JobResult::Running, JobResult::Unknown]);
}

#[tokio::test]
async fn moonraker_history_is_imported_without_duplicates() {
    let (_dir, pool, _) = fixture().await;
    let history = HistoryService::new(pool);
    let mut printer = snapshot("IDLE", 0).printer;
    printer.name = "Voron".into();
    let mut jobs = vec![
        json!({"job_id": "000002", "status": "in_progress", "start_time": 1_790_000_100.5,
               "end_time": null, "filament_used": 0.0, "filename": "b.gcode", "metadata": {}}),
        json!({"job_id": "000001", "status": "completed", "start_time": 1_790_000_000.25,
               "end_time": 1_790_000_060.0, "total_duration": 59.75, "filament_used": 5000.0,
               "filename": "parts/a.gcode",
               "metadata": {"filament_total": 10_000.0, "filament_weight_total": 30.0, "filament_type": "PETG"}}),
        json!({"status": "completed"}),
    ];
    let import = |jobs: Vec<serde_json::Value>| {
        let (history, printer) = (history.clone(), printer.clone());
        async move {
            history
                .import_moonraker(&printer, &jobs)
                .await
                .expect("import")
        }
    };
    assert_eq!(import(jobs.clone()).await, 2);
    assert_eq!(import(jobs.clone()).await, 0);
    let mut renamed = printer.clone();
    renamed.name = "Voron 2".into();
    let repeated = history.import_moonraker(&renamed, &jobs).await;
    assert_eq!(repeated.expect("import"), 0);

    // Идущее задание закончилось ошибкой: запись обновилась, а не удвоилась.
    jobs[0]["status"] = json!("klippy_shutdown");
    jobs[0]["end_time"] = json!(1_790_000_200.0);
    assert_eq!(import(jobs).await, 1);
    let view = history.list(&HistoryFilter::default()).await.expect("list");
    assert_eq!(view.items.len(), 2);
    assert_eq!(view.items[0].result, JobResult::Failed);
    let done = &view.items[1];
    assert_eq!(done.name.as_deref(), Some("a.gcode"));
    assert_eq!(
        done.started_at,
        DateTime::from_timestamp_millis(1_790_000_000_250).expect("time")
    );
    assert_eq!(
        (done.filaments[0].grams, done.filaments[0].meters),
        (Some(15.0), Some(5.0))
    );
    assert_eq!(done.filament_source, Some(FilamentSource::Moonraker));
}

#[tokio::test]
async fn sent_file_is_kept_and_exported_without_overwriting() {
    let (dir, pool, _) = fixture().await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).expect("downloads");
    let history = HistoryService::new(pool.clone())
        .with_files(dir.path().join("prints"), Some(downloads.clone()));
    let mut print = snapshot("RUNNING", 80);
    let name = "..\\Кубик: 1/2.gcode.3mf";
    print.telemetry.task.name = Some(name.into());
    let job = history
        .observe(&print, Utc::now())
        .await
        .expect("observe")
        .expect("job");
    assert!(history.export(&job.id).await.expect("export").is_none());

    let sent = dir.path().join("sent.3mf");
    std::fs::write(&sent, b"project").expect("sent");
    history
        .set_details(&job.id, Some(name), SliceDetails::default(), Some(&sent))
        .await
        .expect("details");
    for expected in ["_Кубик_ 1_2.gcode.3mf", "_Кубик_ 1_2 (2).gcode.3mf"] {
        let path = history.export(&job.id).await.expect("export");
        let path = path.expect("saved");
        assert_eq!(path, downloads.join(expected));
        assert_eq!(std::fs::read(path).expect("copy"), b"project");
    }

    // «Загрузки» закрыты (защита папок Windows): файл всё равно сохраняется.
    let closed = HistoryService::new(pool).with_files(
        dir.path().join("prints"),
        Some(dir.path().join("no-such-folder")),
    );
    let path = closed.export(&job.id).await.expect("export");
    let path = path.expect("fallback");
    assert!(path.starts_with(dir.path().join("exports")));
    assert_eq!(std::fs::read(path).expect("copy"), b"project");
}

#[tokio::test]
async fn re_added_printer_keeps_its_moonraker_history() {
    let (_dir, pool, _) = fixture().await;
    let history = HistoryService::new(pool.clone());
    let jobs = [
        json!({"job_id": "000001", "status": "completed", "start_time": 1_790_000_000.25,
               "end_time": 1_790_000_060.0, "filename": "a.gcode"}),
    ];
    let register = async |id: &str, serial: &str| {
        sqlx::query(
            "INSERT INTO printers (id, serial, registration, secret_ref, tls_pin) \
             VALUES (?1, ?2, '{}', NULL, NULL)",
        )
        .bind(id)
        .bind(serial)
        .execute(&pool)
        .await
        .expect("printer");
        let mut printer = snapshot("IDLE", 0).printer;
        (printer.id, printer.serial) = (id.into(), serial.into());
        printer
    };
    let old = register("k1", "KLIPPER10005").await;
    assert_eq!(history.import_moonraker(&old, &jobs).await.expect("old"), 1);

    // Такое же задание другого, действующего принтера остаётся за ним.
    let other = register("k2", "KLIPPERB").await;
    assert_eq!(
        history
            .import_moonraker(&other, &jobs)
            .await
            .expect("other"),
        1
    );

    sqlx::query("DELETE FROM printers WHERE id = 'k1'")
        .execute(&pool)
        .await
        .expect("delete");
    let new = register("k3", "KLIPPERC").await;
    assert_eq!(history.import_moonraker(&new, &jobs).await.expect("new"), 1);
    assert_eq!(
        history.import_moonraker(&new, &jobs).await.expect("again"),
        0
    );

    let view = history.list(&HistoryFilter::default()).await.expect("list");
    let mut owners: Vec<_> = view
        .items
        .iter()
        .filter_map(|job| job.printer_id.as_deref())
        .collect();
    owners.sort_unstable();
    assert_eq!((view.items.len(), owners), (2, vec!["k2", "k3"]));
}
