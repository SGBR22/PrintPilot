//! Интеграционные тесты склада катушек: миграция, CRUD, сводка, обновление БД.

use pp_domain::{Currency, MaterialType, Money, Spool, SpoolInput, Theme};
use pp_store::{connect, events, meta, migrate, pool, settings, spools};
use sqlx::SqlitePool;

struct Fixture {
    dir: tempfile::TempDir,
    db_path: std::path::PathBuf,
    pool: SqlitePool,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("studio.sqlite3");
    let pool = connect(&db_path).await.expect("connect");
    migrate(&pool).await.expect("migrate");
    Fixture { dir, db_path, pool }
}

fn input(manufacturer: &str, name: &str, color: &str) -> SpoolInput {
    SpoolInput {
        manufacturer: manufacturer.to_owned(),
        name: name.to_owned(),
        material: MaterialType::Pla,
        color_hex: color.to_owned(),
        color_name: Some("Sunset".to_owned()),
        nominal_weight_g: 1_000,
        remaining_weight_g: 600,
        purchase_cost: Some(Money::new(1_990, Currency::Rub).expect("cost")),
        note: Some("полка A".to_owned()),
    }
}

#[tokio::test]
async fn migration_creates_empty_spool_table() {
    let fixture = fixture().await;
    assert_eq!(
        spools::totals(&fixture.pool).await.expect("totals"),
        pp_store::SpoolTotals {
            count: 0,
            remaining_weight_g: 0,
            nominal_weight_g: 0,
        }
    );
    assert!(spools::list(&fixture.pool).await.expect("list").is_empty());
}

#[tokio::test]
async fn insert_read_and_totals_roundtrip() {
    let fixture = fixture().await;
    let spool = Spool::create(input("Bambu Lab", "PLA Basic", "#ff8a00")).expect("spool");
    spools::insert(&fixture.pool, &spool).await.expect("insert");

    let loaded = spools::get(&fixture.pool, &spool.id)
        .await
        .expect("get")
        .expect("row");
    assert_eq!(loaded, spool, "сохранённая катушка не должна меняться");
    assert_eq!(loaded.remaining_percent(), 60.0);

    let totals = spools::totals(&fixture.pool).await.expect("totals");
    assert_eq!(totals.count, 1);
    assert_eq!(totals.remaining_weight_g, 600);
    assert_eq!(totals.nominal_weight_g, 1_000);
}

#[tokio::test]
async fn identical_spools_get_separate_rows() {
    let fixture = fixture().await;
    let first = Spool::create(input("Bambu Lab", "PLA Basic", "#ffffff")).expect("first");
    let second = Spool::create(input("Bambu Lab", "PLA Basic", "#ffffff")).expect("second");

    spools::insert(&fixture.pool, &first)
        .await
        .expect("insert 1");
    spools::insert(&fixture.pool, &second)
        .await
        .expect("insert 2");

    let all = spools::list(&fixture.pool).await.expect("list");
    assert_eq!(all.len(), 2, "одинаковые катушки не склеиваются");

    let totals = spools::totals(&fixture.pool).await.expect("totals");
    assert_eq!(totals.count, 2);
    assert_eq!(totals.remaining_weight_g, 1_200);
}

#[tokio::test]
async fn list_returns_newest_first() {
    let fixture = fixture().await;
    let mut first = Spool::create(input("A", "Old", "#111111")).expect("first");
    first.added_at = "2026-01-01T00:00:00.000Z".to_owned();
    let mut second = Spool::create(input("B", "New", "#222222")).expect("second");
    second.added_at = "2026-06-01T00:00:00.000Z".to_owned();

    spools::insert(&fixture.pool, &first)
        .await
        .expect("insert 1");
    spools::insert(&fixture.pool, &second)
        .await
        .expect("insert 2");

    let all = spools::list(&fixture.pool).await.expect("list");
    assert_eq!(all[0].id, second.id);
    assert_eq!(all[1].id, first.id);
}

#[tokio::test]
async fn replace_updates_row_and_reports_missing() {
    let fixture = fixture().await;
    let spool = Spool::create(input("Bambu Lab", "PLA Basic", "#ff8a00")).expect("spool");
    spools::insert(&fixture.pool, &spool).await.expect("insert");

    let mut changed = input("Bambu Lab", "PLA Matte", "#00ff00");
    changed.remaining_weight_g = 120;
    changed.purchase_cost = None;
    changed.note = None;
    let updated = spool.clone().with_input(changed).expect("updated");

    assert!(
        spools::replace(&fixture.pool, &updated, &spool.updated_at)
            .await
            .expect("replace")
    );

    let loaded = spools::get(&fixture.pool, &spool.id)
        .await
        .expect("get")
        .expect("row");
    assert_eq!(loaded.name, "PLA Matte");
    assert_eq!(loaded.color_hex, "#00ff00");
    assert_eq!(loaded.remaining_weight_g, 120);
    assert_eq!(loaded.purchase_cost, None);
    assert_eq!(loaded.note, None);
    assert_eq!(loaded.added_at, spool.added_at);

    let mut ghost = loaded.clone();
    ghost.id = "missing".to_owned();
    assert!(
        !spools::replace(&fixture.pool, &ghost, &loaded.updated_at)
            .await
            .expect("replace missing")
    );
}

#[tokio::test]
async fn delete_removes_row_and_reports_missing() {
    let fixture = fixture().await;
    let spool = Spool::create(input("Bambu Lab", "PLA Basic", "#ff8a00")).expect("spool");
    spools::insert(&fixture.pool, &spool).await.expect("insert");

    assert!(
        spools::delete(&fixture.pool, &spool.id)
            .await
            .expect("delete")
    );
    assert!(
        !spools::delete(&fixture.pool, &spool.id)
            .await
            .expect("delete twice")
    );
    assert_eq!(spools::list(&fixture.pool).await.expect("list").len(), 0);
}

#[tokio::test]
async fn data_survives_reconnect() {
    let fixture = fixture().await;
    let spool = Spool::create(input("Bambu Lab", "PLA Basic", "#ff8a00")).expect("spool");
    spools::insert(&fixture.pool, &spool).await.expect("insert");
    fixture.pool.close().await;

    let reopened = connect(&fixture.db_path).await.expect("reconnect");
    migrate(&reopened).await.expect("migrate again");
    let all = spools::list(&reopened).await.expect("list");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0], spool);
    reopened.close().await;
    drop(fixture.dir);
}

#[tokio::test]
async fn schema_rejects_invalid_rows() {
    let fixture = fixture().await;
    let base = "INSERT INTO spools (id, manufacturer, name, material, color_hex, \
                nominal_weight_g, remaining_weight_g, added_at, updated_at) \
                VALUES ('id-1', 'A', 'B', 'pla', '#000000', 1000, %REMAINING%, 'now', 'now')";

    let too_much = sqlx::query(&base.replace("%REMAINING%", "1500"))
        .execute(&fixture.pool)
        .await;
    assert!(too_much.is_err(), "остаток больше номинала запрещён");

    let bad_color = sqlx::query(
        "INSERT INTO spools (id, manufacturer, name, material, color_hex, \
         nominal_weight_g, remaining_weight_g, added_at, updated_at) \
         VALUES ('id-2', 'A', 'B', 'pla', '#FFFFFF', 1000, 500, 'now', 'now')",
    )
    .execute(&fixture.pool)
    .await;
    assert!(
        bad_color.is_err(),
        "цвет должен храниться в нижнем регистре"
    );

    let bad_material = sqlx::query(
        "INSERT INTO spools (id, manufacturer, name, material, color_hex, \
         nominal_weight_g, remaining_weight_g, added_at, updated_at) \
         VALUES ('id-3', 'A', 'B', 'pla+', '#ffffff', 1000, 500, 'now', 'now')",
    )
    .execute(&fixture.pool)
    .await;
    assert!(bad_material.is_err(), "тип материала ограничен списком");

    let partial_cost = sqlx::query(
        "INSERT INTO spools (id, manufacturer, name, material, color_hex, \
         nominal_weight_g, remaining_weight_g, purchase_cost_minor, added_at, updated_at) \
         VALUES ('id-4', 'A', 'B', 'pla', '#ffffff', 1000, 500, 1990, 'now', 'now')",
    )
    .execute(&fixture.pool)
    .await;
    assert!(partial_cost.is_err(), "стоимость без валюты запрещена");
}

/// Обновление уже существующей базы: миграция 0001 применена и содержит
/// пользовательские данные. После старта ядро должно докатить 0002, не
/// потеряв ни настройки, ни журнал.
#[tokio::test]
async fn upgrade_from_v1_keeps_user_data() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("studio.sqlite3");
    let pool = connect(&db_path).await.expect("connect");

    let first = pool::MIGRATIONS
        .iter()
        .next()
        .expect("встроенная миграция 0001");
    assert_eq!(first.version, 1, "порядок миграций фиксирован");

    sqlx::raw_sql(first.sql.as_ref())
        .execute(&pool)
        .await
        .expect("применить 0001 как в старой версии");

    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS _sqlx_migrations (\
            version BIGINT PRIMARY KEY, \
            description TEXT NOT NULL, \
            installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP, \
            success BOOLEAN NOT NULL, \
            checksum BLOB NOT NULL, \
            execution_time BIGINT NOT NULL)",
    )
    .execute(&pool)
    .await
    .expect("таблица миграций");

    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (1, ?1, TRUE, ?2, 1000)",
    )
    .bind(first.description.as_ref())
    .bind(&*first.checksum)
    .execute(&pool)
    .await
    .expect("отметка о применённой миграции");

    // Пользовательские данные старой версии.
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES ('theme', '\"dark\"', '2026-01-01T00:00:00.000Z')",
    )
    .execute(&pool)
    .await
    .expect("настройка");
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES ('locale', '\"en\"', '2026-01-01T00:00:00.000Z')",
    )
    .execute(&pool)
    .await
    .expect("настройка");
    sqlx::query(
        "INSERT INTO app_events (level, kind, message, created_at) \
         VALUES ('info', 'core_started', 'ядро запущено', '2026-01-01T00:00:00.000Z')",
    )
    .execute(&pool)
    .await
    .expect("событие");

    let report = migrate(&pool).await.expect("докатить миграции");
    assert!(report.total >= 2);
    assert_eq!(
        report.applied_now,
        report.total - 1,
        "применяется только новая миграция"
    );

    let loaded = settings::load(&pool).await.expect("настройки на месте");
    assert_eq!(loaded.theme, Theme::Dark);
    assert_eq!(loaded.locale, pp_domain::Locale::En);
    assert_eq!(events::count(&pool).await.expect("события"), 1);
    assert!(
        meta::get(&pool, meta::KEY_INSTALL_ID)
            .await
            .expect("meta")
            .is_none(),
        "установка ещё не инициализирована"
    );

    // Новая таблица создана и готова к работе.
    let spool = Spool::create(input("Bambu Lab", "PLA Basic", "#ff8a00")).expect("spool");
    spools::insert(&pool, &spool)
        .await
        .expect("insert into new table");
    assert_eq!(spools::totals(&pool).await.expect("totals").count, 1);

    // Повторный запуск ничего не меняет.
    let again = migrate(&pool).await.expect("повторный старт");
    assert_eq!(again.applied_now, 0);
    assert_eq!(
        pool::applied_migrations(&pool).await.expect("count"),
        again.total
    );
}
