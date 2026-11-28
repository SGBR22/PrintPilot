//! Интеграционные тесты прикладных сервисов.

use chrono::Utc;
use pp_domain::{Locale, Settings, SettingsPatch, Theme};
use pp_service::{SettingsService, SystemDescriptor, SystemService};
use pp_store::{connect, migrate, settings};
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
    settings::seed_defaults(&pool, &Settings::default())
        .await
        .expect("seed");
    Fixture { _dir: dir, pool }
}

fn descriptor(db_path: &str, is_desktop: bool) -> SystemDescriptor {
    SystemDescriptor {
        data_dir: "C:/data".to_owned(),
        log_dir: "C:/logs".to_owned(),
        db_path: db_path.to_owned(),
        is_desktop,
        started_at: Utc::now(),
        app_version: "0.1.0".to_owned(),
        build_target: "windows-x86_64".to_owned(),
    }
}

#[tokio::test]
async fn settings_read_returns_defaults_and_schema_version() {
    let fixture = fixture().await;
    let service = SettingsService::new(fixture.pool.clone());

    let view = service.read().await.expect("read");
    assert_eq!(view.values, Settings::default());
    assert_eq!(view.schema_version, pp_domain::SETTINGS_SCHEMA_VERSION);
    assert!(view.updated_at.is_some(), "seed выставляет updated_at");
}

#[tokio::test]
async fn settings_update_persists_and_records_event() {
    let fixture = fixture().await;
    let service = SettingsService::new(fixture.pool.clone());

    let patch = SettingsPatch {
        theme: Some(Theme::Dark),
        locale: Some(Locale::En),
        sidebar_collapsed: Some(true),
        ..SettingsPatch::default()
    };
    let view = service.update(patch).await.expect("update");

    assert_eq!(view.values.theme, Theme::Dark);
    assert_eq!(view.values.locale, Locale::En);
    assert!(view.values.sidebar_collapsed);

    let reloaded = settings::load(&fixture.pool).await.expect("reload");
    assert_eq!(reloaded, view.values);

    let events = service_recent_events(&fixture).await;
    assert_eq!(events, 1, "изменение настроек пишет одно событие");
}

#[tokio::test]
async fn empty_patch_is_a_noop() {
    let fixture = fixture().await;
    let service = SettingsService::new(fixture.pool.clone());

    let before = service.read().await.expect("read");
    let after = service
        .update(SettingsPatch::default())
        .await
        .expect("empty update");

    assert_eq!(before.values, after.values);
    assert_eq!(service_recent_events(&fixture).await, 0);
}

#[tokio::test]
async fn patch_with_unchanged_values_does_not_record_event() {
    let fixture = fixture().await;
    let service = SettingsService::new(fixture.pool.clone());

    let current = service.read().await.expect("read").values;
    let patch = SettingsPatch {
        theme: Some(current.theme),
        locale: Some(current.locale),
        ..SettingsPatch::default()
    };

    let after = service.update(patch).await.expect("no-op update");
    assert_eq!(after.values, current);
    assert_eq!(
        service_recent_events(&fixture).await,
        0,
        "повторное значение не должно попадать в журнал"
    );
}

async fn service_recent_events(fixture: &Fixture) -> usize {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_events")
        .fetch_one(&fixture.pool)
        .await
        .expect("count events");
    usize::try_from(count).unwrap_or_default()
}

#[tokio::test]
async fn health_reports_live_database_state() {
    let fixture = fixture().await;
    let db_path = fixture._dir.path().join("studio.sqlite3");
    let service = SystemService::new(
        fixture.pool.clone(),
        descriptor(&db_path.display().to_string(), true),
    );

    let health = service.health().await.expect("health");
    assert_eq!(health.status, "ok");
    assert_eq!(health.db.journal_mode, "wal");
    assert!(health.db.migrations_applied >= 1);
    assert_eq!(health.db.events, 0);
    assert_eq!(health.version, pp_domain::APP_VERSION);
}

#[tokio::test]
async fn system_report_mirrors_descriptor() {
    let fixture = fixture().await;
    let service = SystemService::new(
        fixture.pool.clone(),
        descriptor("C:/data/studio.sqlite3", true),
    );

    let report = service.report();
    assert_eq!(report.app_name, pp_domain::APP_NAME);
    assert_eq!(report.api_version, "v1");
    assert!(report.is_desktop);
    assert_eq!(report.db_path, "C:/data/studio.sqlite3");
    assert_eq!(report.os, std::env::consts::OS);
}

#[tokio::test]
async fn events_are_recorded_and_limited() {
    let fixture = fixture().await;
    let service = SystemService::new(fixture.pool.clone(), descriptor("db", false));

    for index in 0..3 {
        service
            .record_event(
                pp_domain::EventLevel::Info,
                "test",
                &format!("событие {index}"),
                None,
            )
            .await
            .expect("record");
    }

    let recent = service.recent_events(2).await.expect("recent");
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].message, "событие 2", "порядок: сначала новые");

    let clamped = service.recent_events(10_000).await.expect("clamped");
    assert_eq!(clamped.len(), 3);
}
