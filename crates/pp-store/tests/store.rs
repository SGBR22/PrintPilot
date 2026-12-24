//! Интеграционные тесты хранилища: миграции, PRAGMA, настройки, журнал.

use pp_domain::{ALL_KEYS, EventLevel, Locale, Settings, Theme};
use pp_store::{connect, events, meta, migrate, pool, settings};
use sqlx::SqlitePool;

struct Fixture {
    _dir: tempfile::TempDir,
    pool: SqlitePool,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("studio.sqlite3");
    let pool = connect(&db_path).await.expect("connect");
    Fixture { _dir: dir, pool }
}

async fn migrated_fixture() -> Fixture {
    let fixture = fixture().await;
    migrate(&fixture.pool).await.expect("migrate");
    fixture
}

#[tokio::test]
async fn migrations_apply_and_pragmas_are_enabled() {
    let fixture = migrated_fixture().await;

    assert_eq!(
        pool::journal_mode(&fixture.pool)
            .await
            .expect("journal_mode"),
        "wal"
    );
    assert_eq!(
        pool::busy_timeout_ms(&fixture.pool)
            .await
            .expect("busy_timeout"),
        5_000
    );
    assert!(
        pool::applied_migrations(&fixture.pool)
            .await
            .expect("count")
            >= 1
    );
}

#[tokio::test]
async fn migrations_are_idempotent() {
    let fixture = migrated_fixture().await;
    let second = migrate(&fixture.pool).await.expect("second migrate");
    assert_eq!(second.applied_now, 0);
    assert!(second.total >= 1);
}

#[tokio::test]
async fn settings_seed_is_idempotent_and_roundtrips() {
    let fixture = migrated_fixture().await;
    let defaults = Settings::default();

    let inserted = settings::seed_defaults(&fixture.pool, &defaults)
        .await
        .expect("seed");
    assert_eq!(inserted as usize, ALL_KEYS.len());

    let loaded = settings::load(&fixture.pool).await.expect("load");
    assert_eq!(loaded, defaults);

    let changed = Settings {
        theme: Theme::Dark,
        locale: Locale::En,
        sidebar_collapsed: true,
        reduce_motion: false,
        telemetry_enabled: false,
        auto_update_check: false,
        ..Settings::default()
    };
    settings::save(&fixture.pool, &changed).await.expect("save");
    assert_eq!(
        settings::load(&fixture.pool).await.expect("load changed"),
        changed
    );

    let reseeded = settings::seed_defaults(&fixture.pool, &defaults)
        .await
        .expect("reseed");
    assert_eq!(reseeded, 0, "существующие ключи не перезаписываются");
    assert!(
        settings::last_updated_at(&fixture.pool)
            .await
            .expect("updated_at")
            .is_some()
    );
}

#[tokio::test]
async fn corrupt_settings_surface_as_error() {
    let fixture = migrated_fixture().await;
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES ('theme', 'not-json', 'now')",
    )
    .execute(&fixture.pool)
    .await
    .expect("insert corrupt row");

    let error = settings::load(&fixture.pool)
        .await
        .expect_err("corrupt row must be reported");
    assert!(error.to_string().contains("theme"), "got: {error}");
}

#[tokio::test]
async fn events_are_recorded_and_read_back() {
    let fixture = migrated_fixture().await;
    let payload = serde_json::json!({ "port": 1234 });

    events::record(
        &fixture.pool,
        EventLevel::Info,
        "app_started",
        "ядро запущено",
        Some(&payload),
    )
    .await
    .expect("record");

    assert_eq!(events::count(&fixture.pool).await.expect("count"), 1);
    let recent = events::recent(&fixture.pool, 10).await.expect("recent");
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].kind, "app_started");
    assert_eq!(
        recent[0]
            .payload
            .as_ref()
            .and_then(|value| value["port"].as_i64()),
        Some(1234)
    );
}

#[tokio::test]
async fn install_metadata_is_written_once() {
    let fixture = migrated_fixture().await;

    meta::ensure_install(&fixture.pool, "install-a", 1)
        .await
        .expect("first");
    meta::ensure_install(&fixture.pool, "install-b", 2)
        .await
        .expect("second");

    assert_eq!(
        meta::get(&fixture.pool, meta::KEY_INSTALL_ID)
            .await
            .expect("get"),
        Some("install-a".to_owned())
    );
    assert_eq!(
        meta::get(&fixture.pool, meta::KEY_SCHEMA_VERSION)
            .await
            .expect("get"),
        Some("2".to_owned())
    );
    assert!(
        meta::get(&fixture.pool, meta::KEY_FIRST_STARTED_AT)
            .await
            .expect("get")
            .is_some()
    );
}

#[tokio::test]
async fn concurrent_writes_do_not_lock_the_database() {
    let fixture = migrated_fixture().await;
    settings::seed_defaults(&fixture.pool, &Settings::default())
        .await
        .expect("seed");

    let mut handles = Vec::new();
    for index in 0..8_u8 {
        let pool = fixture.pool.clone();
        handles.push(tokio::spawn(async move {
            let settings = Settings {
                theme: if index % 2 == 0 {
                    Theme::Dark
                } else {
                    Theme::Light
                },
                ..Settings::default()
            };
            settings::save(&pool, &settings).await
        }));
    }

    for handle in handles {
        handle.await.expect("task").expect("save");
    }

    settings::load(&fixture.pool)
        .await
        .expect("load after writes");
}

#[tokio::test]
async fn ams_usage_sums_spent_grams_per_spool_within_period() {
    let fixture = migrated_fixture().await;
    for (spool, spent) in [("a", 12), ("a", 8), ("b", 5), ("b", 0)] {
        let payload =
            serde_json::json!({ "spool_id": spool, "spent_g": spent, "remaining_g": 100 });
        events::record(
            &fixture.pool,
            EventLevel::Info,
            "ams_usage",
            "списано",
            Some(&payload),
        )
        .await
        .expect("record");
    }
    let other = serde_json::json!({ "spool_id": "a", "spent_g": 999 });
    events::record(
        &fixture.pool,
        EventLevel::Info,
        "other",
        "не расход",
        Some(&other),
    )
    .await
    .expect("record other");
    sqlx::query(
        "INSERT INTO app_events (level, kind, message, payload, created_at) \
         VALUES ('info', 'ams_usage', 'старое', '{\"spool_id\":\"a\",\"spent_g\":50}', '2000-01-01T00:00:00.000Z')",
    )
    .execute(&fixture.pool)
    .await
    .expect("old event");

    let usage = events::ams_usage(&fixture.pool, 30).await.expect("usage");
    assert_eq!(
        usage,
        vec![
            events::SpoolUsage {
                spool_id: "a".into(),
                spent_g: 20
            },
            events::SpoolUsage {
                spool_id: "b".into(),
                spent_g: 5
            },
        ]
    );
}

/// Обновление заполненной базы 0.7.2 и откат по инструкции из миграции 0012.
#[tokio::test]
async fn upgrade_from_0_7_2_keeps_user_data_and_can_be_rolled_back() {
    use sqlx::migrate::Migrator;

    let dir = tempfile::tempdir().expect("temp dir");
    let pool = pp_store::connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    let old = Migrator {
        migrations: pp_store::pool::MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= 10)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    old.run(&pool).await.expect("0.7.2");
    for sql in [
        "INSERT INTO printers VALUES ('p', 'SN', '{}', NULL, NULL)",
        "INSERT INTO spools (id, manufacturer, name, material, color_hex, nominal_weight_g, \
             remaining_weight_g, added_at, updated_at) \
         VALUES ('s', 'Bambu', 'PLA', 'pla', '#ffffff', 1000, 640, '2026', '2026')",
        "INSERT INTO ams_spool_links VALUES ('p', 0, 1, 's', '2026', '2026')",
    ] {
        sqlx::query(sql).execute(&pool).await.expect(sql);
    }
    let layout = pp_domain::dashboard::DashboardLayout::default_layout();
    pp_store::dashboard::replace(&pool, &layout)
        .await
        .expect("layout");
    let count = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&pool)
                .await
                .expect(sql)
        }
    };
    let widgets = count("SELECT COUNT(*) FROM dashboard_widgets").await;
    assert!(widgets > 0);

    pp_store::migrate(&pool).await.expect("0.8.0");
    assert_eq!(
        count("SELECT COUNT(*) FROM dashboard_widgets").await,
        widgets
    );
    assert_eq!(count("SELECT remaining_weight_g FROM spools").await, 640);
    assert_eq!(count("SELECT COUNT(*) FROM ams_spool_links").await, 1);

    // Старая версия новую базу не открывает, а после отката — открывает.
    assert!(old.run(&pool).await.is_err());
    let script = concat!(
        include_str!("../../../migrations/0015_lab_plan.sql"),
        include_str!("../../../migrations/0014_mobile_devices.sql"),
        include_str!("../../../migrations/0013_lab_details.sql"),
        include_str!("../../../migrations/0012_print_history.sql")
    );
    let steps: Vec<&str> = script
        .lines()
        .filter_map(|line| line.strip_prefix("--   "))
        .collect();
    assert_eq!(steps.len(), 14);
    for sql in steps {
        sqlx::query(sql).execute(&pool).await.expect(sql);
    }
    old.run(&pool).await.expect("0.7.2 again");
    assert_eq!(
        count("SELECT COUNT(*) FROM dashboard_widgets").await,
        widgets
    );
}

/// Откат 0015: 0.9.0 не знает новых полей деталей и строго проверяет JSON.
#[tokio::test]
async fn lab_plan_rollback_leaves_details_readable_by_0_9() {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = pp_store::connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    pp_store::migrate(&pool).await.expect("migrate");
    for (id, parts) in [
        (
            "a",
            r#"[{"name":"Винт","qty":10,"note":"","have":false,"have_qty":6,"url":"https://x"}]"#,
        ),
        ("b", "[]"),
    ] {
        sqlx::query(
            "INSERT INTO lab_projects (id, name, status, description, tags, files, created_at, \
                 updated_at, details) \
             VALUES (?1, 'Лампа', 'active', '', '[]', '[]', '2026', '2026', \
                 json_object('folder', 'D:/x', 'parts', json(?2)))",
        )
        .bind(id)
        .bind(parts)
        .execute(&pool)
        .await
        .expect("project");
    }
    for sql in include_str!("../../../migrations/0015_lab_plan.sql")
        .lines()
        .filter_map(|line| line.strip_prefix("--   "))
    {
        sqlx::query(sql).execute(&pool).await.expect(sql);
    }
    let details: Vec<String> = sqlx::query_scalar("SELECT details FROM lab_projects ORDER BY id")
        .fetch_all(&pool)
        .await
        .expect("details");
    assert_eq!(
        details,
        [
            r#"{"folder":"D:/x","parts":[{"name":"Винт","qty":10,"note":"","have":false}]}"#,
            r#"{"folder":"D:/x","parts":[]}"#,
        ]
    );
}

/// База, в которой ещё нет последней миграции.
async fn outdated_database(path: &std::path::Path) -> sqlx::SqlitePool {
    let pool = pp_store::connect(path).await.expect("connect");
    let migrations: Vec<_> = pp_store::pool::MIGRATIONS.iter().cloned().collect();
    let older = migrations[..migrations.len() - 1].to_vec();
    sqlx::migrate::Migrator {
        migrations: older.into(),
        ..sqlx::migrate::Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .expect("older schema");
    pp_store::meta::put(&pool, "marker", "мои данные")
        .await
        .expect("data");
    pool
}

#[tokio::test]
async fn outdated_database_is_backed_up_before_migration() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("studio.sqlite3");
    let pool = outdated_database(&db).await;
    let before = pp_store::applied_migrations(&pool).await.expect("count");
    // Прерванная попытка оставила недописанный файл.
    let backups = dir.path().join("backups");
    std::fs::create_dir_all(&backups).expect("dir");
    let partial = backups.join("studio-before-update.partial");
    std::fs::write(&partial, "обрывок").expect("leftover");

    let copy = pp_store::backup_before_migrate(&pool, &db)
        .await
        .expect("backup")
        .expect("copy is needed");
    pp_store::migrate(&pool).await.expect("migrate");
    assert!(!partial.exists());

    let saved = pp_store::connect(&copy).await.expect("open copy");
    assert_eq!(
        pp_store::applied_migrations(&saved).await.expect("count"),
        before
    );
    assert_eq!(
        pp_store::meta::get(&saved, "marker").await.expect("get"),
        Some("мои данные".to_owned())
    );
    saved.close().await;

    // Повторный запуск копию не трогает.
    let bytes = std::fs::read(&copy).expect("read");
    let again = pp_store::backup_before_migrate(&pool, &db)
        .await
        .expect("second start");
    assert_eq!(again, None);
    assert_eq!(std::fs::read(&copy).expect("read"), bytes);
}

#[tokio::test]
async fn new_database_is_not_backed_up() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("studio.sqlite3");
    let pool = pp_store::connect(&db).await.expect("connect");
    let copy = pp_store::backup_before_migrate(&pool, &db)
        .await
        .expect("new database");
    assert_eq!(copy, None);
    assert!(!dir.path().join("backups").exists());
}

#[tokio::test]
async fn failed_backup_is_reported_and_schema_stays() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("studio.sqlite3");
    let pool = outdated_database(&db).await;
    let before = pp_store::applied_migrations(&pool).await.expect("count");
    std::fs::write(dir.path().join("backups"), "не каталог").expect("obstacle");

    let error = pp_store::backup_before_migrate(&pool, &db)
        .await
        .expect_err("backup is impossible");
    assert!(matches!(error, pp_store::StoreError::Backup { .. }));
    assert_eq!(
        pp_store::applied_migrations(&pool).await.expect("count"),
        before
    );
}
