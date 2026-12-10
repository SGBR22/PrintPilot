//! Интеграционные тесты сценариев рабочего пространства.

use pp_domain::{DashboardLayout, WidgetInstance, WidgetKind};
use pp_service::DashboardService;
use pp_store::{connect, migrate};
use sqlx::SqlitePool;

struct Fixture {
    _dir: tempfile::TempDir,
    pool: SqlitePool,
    service: DashboardService,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = connect(&dir.path().join("studio.sqlite3"))
        .await
        .expect("connect");
    migrate(&pool).await.expect("migrate");
    let service = DashboardService::new(pool.clone());
    Fixture {
        _dir: dir,
        pool,
        service,
    }
}

async fn event_kinds(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT kind FROM app_events ORDER BY id")
        .fetch_all(pool)
        .await
        .expect("events")
}

#[tokio::test]
async fn first_read_creates_default_layout_and_records_event() {
    let fixture = fixture().await;
    let view = fixture.service.read().await.expect("read");

    assert_eq!(view.profiles.len(), 1);
    assert_eq!(view.active_profile_id, view.profiles[0].id);
    assert_eq!(
        view.profiles[0].widgets.len(),
        pp_domain::default_widgets().len()
    );
    assert_eq!(view.kinds.len(), WidgetKind::ALL.len());

    let kinds = event_kinds(&fixture.pool).await;
    assert_eq!(kinds, vec!["dashboard_initialized".to_owned()]);

    // Повторное чтение не создаёт второй профиль и не пишет событие.
    let again = fixture.service.read().await.expect("read again");
    assert_eq!(again.profiles[0].id, view.profiles[0].id);
    assert_eq!(event_kinds(&fixture.pool).await.len(), 1);
}

#[tokio::test]
async fn printer_widgets_must_reference_an_existing_printer() {
    let fixture = fixture().await;
    let view = fixture.service.read().await.expect("read");
    let mut layout = DashboardLayout {
        active_profile_id: view_active(&view),
        profiles: view.profiles.clone(),
    };
    let mut widget = WidgetInstance::new(WidgetKind::PrinterJob, 0, 12);
    widget.settings.printer_id = Some(uuid::Uuid::new_v4().to_string());
    layout.profiles[0].widgets.push(widget.clone());

    assert!(
        fixture.service.save(layout.clone()).await.is_err(),
        "unknown printer is rejected"
    );

    // Регистрация принтера в хранилище делает привязку допустимой.
    let printer_id = widget.settings.printer_id.clone().expect("id");
    sqlx::query(
        "INSERT INTO printers (id, serial, registration, secret_ref, tls_pin) VALUES (?, ?, ?, NULL, NULL)",
    )
    .bind(&printer_id)
    .bind("TESTPRINTER")
    .bind(format!(
        r#"{{"id":"{printer_id}","name":"Test","serial":"TESTPRINTER","model":null,"connection":{{"type":"local","address":"127.0.0.1"}}}}"#
    ))
    .execute(&fixture.pool)
    .await
    .expect("insert printer");

    let saved = fixture.service.save(layout).await.expect("known printer");
    assert_eq!(
        saved.profiles[0].widgets.len(),
        pp_domain::default_widgets().len() + 1
    );
}

#[tokio::test]
async fn save_persists_layout_and_reports_it_back() {
    let fixture = fixture().await;
    let mut layout = fixture.service.read().await.expect("read");
    let mut stored = DashboardLayout {
        active_profile_id: view_active(&layout),
        profiles: layout.profiles.clone(),
    };
    stored.profiles[0].name = "Мастерская".to_owned();
    stored.profiles[0]
        .widgets
        .push(WidgetInstance::new(WidgetKind::StockSummary, 0, 12));

    let saved = fixture.service.save(stored.clone()).await.expect("save");
    assert_eq!(saved.profiles[0].name, "Мастерская");
    assert_eq!(
        saved.profiles[0].widgets.len(),
        pp_domain::default_widgets().len() + 1
    );

    let restored = fixture.service.read().await.expect("read");
    assert_eq!(restored.profiles[0].name, "Мастерская");
    assert_eq!(
        restored.profiles[0].widgets.len(),
        pp_domain::default_widgets().len() + 1
    );

    assert!(
        event_kinds(&fixture.pool)
            .await
            .contains(&"dashboard_layout_saved".to_owned())
    );
    layout.profiles.clear();
}

#[tokio::test]
async fn save_rejects_invalid_layout_without_touching_storage() {
    let fixture = fixture().await;
    let view = fixture.service.read().await.expect("read");
    let mut stored = DashboardLayout {
        active_profile_id: view_active(&view),
        profiles: view.profiles.clone(),
    };
    stored.profiles[0]
        .widgets
        .push(WidgetInstance::new(WidgetKind::QuickActions, 0, 0));

    let error = fixture.service.save(stored).await.expect_err("overlap");
    assert_eq!(error.code(), "validation_error");
    assert!(
        !error.is_recoverable(),
        "ввод пользователя — не повреждение базы"
    );

    let restored = fixture.service.read().await.expect("read");
    assert_eq!(
        restored.profiles[0].widgets.len(),
        pp_domain::default_widgets().len()
    );
}

#[tokio::test]
async fn reset_restores_default_widgets_of_active_profile_only() {
    let fixture = fixture().await;
    let view = fixture.service.read().await.expect("read");
    let mut layout = DashboardLayout {
        active_profile_id: view_active(&view),
        profiles: view.profiles.clone(),
    };
    let mut second = layout.profiles[0].clone();
    second.id = uuid::Uuid::new_v4().to_string();
    second.name = "Печать".to_owned();
    second.position = 1;
    second.widgets = vec![WidgetInstance::new(WidgetKind::QuickActions, 0, 0)];
    layout.profiles.push(second);
    layout.profiles[0].widgets.clear();
    fixture.service.save(layout).await.expect("save");

    let reset = fixture.service.reset_active().await.expect("reset");
    let default_widgets = reset
        .profiles
        .iter()
        .find(|profile| profile.id == reset.active_profile_id)
        .expect("active profile");
    assert_eq!(
        default_widgets.widgets.len(),
        pp_domain::default_widgets().len()
    );

    let untouched = reset
        .profiles
        .iter()
        .find(|profile| profile.name == "Печать")
        .expect("second profile");
    assert_eq!(
        untouched.widgets.len(),
        1,
        "сброс не трогает другие профили"
    );

    assert!(
        event_kinds(&fixture.pool)
            .await
            .contains(&"dashboard_layout_reset".to_owned())
    );
}

#[tokio::test]
async fn corrupted_layout_is_replaced_with_default_and_logged() {
    let fixture = fixture().await;
    fixture.service.read().await.expect("read");

    // Схема пропускает выход за сетку, доменные ограничения — нет. Размер вне
    // пределов ядро подгоняет само (fit_limits), поэтому портится позиция.
    sqlx::query("UPDATE dashboard_widgets SET column_index = 11 WHERE kind = 'stock_summary'")
        .execute(&fixture.pool)
        .await
        .expect("corrupt");

    let view = fixture.service.read().await.expect("recovered");
    assert_eq!(
        view.profiles[0].widgets.len(),
        pp_domain::default_widgets().len()
    );
    assert_eq!(
        view.profiles[0]
            .widgets
            .iter()
            .filter(|widget| widget.kind == WidgetKind::StockSummary)
            .count(),
        1
    );

    let kinds = event_kinds(&fixture.pool).await;
    assert!(
        kinds.contains(&"dashboard_layout_recovered".to_owned()),
        "журнал должен фиксировать восстановление: {kinds:?}"
    );

    // Восстановление сохранено: следующее чтение уже читает валидную раскладку.
    let again = fixture.service.read().await.expect("read");
    assert_eq!(
        again.profiles[0].widgets.len(),
        pp_domain::default_widgets().len()
    );
    assert_eq!(
        event_kinds(&fixture.pool)
            .await
            .into_iter()
            .filter(|kind| kind == "dashboard_layout_recovered")
            .count(),
        1
    );
}

#[tokio::test]
async fn save_requires_existing_active_profile() {
    let fixture = fixture().await;
    let view = fixture.service.read().await.expect("read");
    let mut layout = DashboardLayout {
        active_profile_id: uuid::Uuid::new_v4().to_string(),
        profiles: view.profiles,
    };
    layout.profiles[0].name = String::new();

    let error = fixture
        .service
        .save(layout)
        .await
        .expect_err("unknown profile");
    assert_eq!(error.code(), "validation_error");
}

fn view_active(view: &pp_service::DashboardView) -> String {
    view.active_profile_id.clone()
}
