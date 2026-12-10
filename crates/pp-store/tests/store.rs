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
