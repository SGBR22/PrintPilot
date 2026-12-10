//! Репозиторий раскладки рабочего пространства.
//!
//! Единственное место, где выполняется SQL по таблицам `dashboard_*`.
//! Раскладка сохраняется целиком в одной транзакции: интерфейс присылает
//! готовый документ, и частично применённого состояния «половина виджетов
//! новая, половина старая» быть не может.
//!
//! Порядок удаления важен: активный профиль ссылается на профили с
//! `ON DELETE RESTRICT`, поэтому сначала сбрасывается синглтон активного
//! профиля, затем удаляются профили (виджеты уходят каскадом).

use pp_domain::{DashboardLayout, DashboardProfile, WidgetInstance, WidgetKind, WidgetSettings};
use sqlx::SqlitePool;

use crate::error::StoreError;

const SELECT_PROFILES: &str = "SELECT id, name, position FROM dashboard_profiles ORDER BY position ASC, created_at ASC, id ASC";

const SELECT_WIDGETS: &str = "\
SELECT id, profile_id, kind, column_index, row_index, width, height, hidden, settings \
FROM dashboard_widgets ORDER BY profile_id, row_index, column_index, id";

const INSERT_PROFILE: &str = "\
INSERT INTO dashboard_profiles (id, name, position, created_at, updated_at) \
VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const INSERT_WIDGET: &str = "\
INSERT INTO dashboard_widgets \
    (id, profile_id, kind, column_index, row_index, width, height, hidden, settings) \
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";

const SELECT_ACTIVE: &str = "SELECT profile_id FROM dashboard_active WHERE singleton = 1";

/// Строка виджета до сборки в профиль.
struct WidgetRow {
    profile_id: String,
    widget: WidgetInstance,
}

/// Строка таблицы `dashboard_widgets` в том виде, в котором её отдаёт SQLite.
type WidgetRowTuple = (String, String, String, i64, i64, i64, i64, i64, String);

/// Загрузка раскладки; `None`, если пользователь ещё ничего не настраивал.
pub async fn load(pool: &SqlitePool) -> Result<Option<DashboardLayout>, StoreError> {
    let profiles: Vec<(String, String, i64)> =
        sqlx::query_as(SELECT_PROFILES).fetch_all(pool).await?;
    if profiles.is_empty() {
        return Ok(None);
    }

    let mut profile_rows: Vec<DashboardProfile> = profiles
        .into_iter()
        .map(|(id, name, position)| DashboardProfile {
            id,
            name,
            position,
            widgets: Vec::new(),
        })
        .collect();

    let rows: Vec<WidgetRowTuple> = sqlx::query_as(SELECT_WIDGETS).fetch_all(pool).await?;
    for row in rows {
        let row = to_widget(row)?;
        // Профиль виджета существует из-за внешнего ключа; если строки всё же
        // разошлись, это повреждённая база, а не повод молча потерять виджет.
        let Some(profile) = profile_rows
            .iter_mut()
            .find(|profile| profile.id == row.profile_id)
        else {
            return Err(StoreError::InvalidColumn {
                column: "dashboard_widgets.profile_id",
                value: row.profile_id,
            });
        };
        profile.widgets.push(row.widget);
    }

    let active: Option<String> = sqlx::query_scalar(SELECT_ACTIVE)
        .fetch_optional(pool)
        .await?;
    // Активный профиль мог быть потерян при ручной правке базы: показываем
    // первый профиль, а ссылку восстанавливает следующее сохранение.
    let active_profile_id = active
        .filter(|id| profile_rows.iter().any(|profile| &profile.id == id))
        .or_else(|| profile_rows.first().map(|profile| profile.id.clone()))
        .unwrap_or_default();

    Ok(Some(DashboardLayout {
        active_profile_id,
        profiles: profile_rows,
    }))
}

/// Полная замена раскладки в одной транзакции.
pub async fn replace(pool: &SqlitePool, layout: &DashboardLayout) -> Result<(), StoreError> {
    let mut transaction = pool.begin().await?;

    sqlx::query("DELETE FROM dashboard_active")
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM dashboard_widgets")
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM dashboard_profiles")
        .execute(&mut *transaction)
        .await?;

    for profile in &layout.profiles {
        sqlx::query(INSERT_PROFILE)
            .bind(&profile.id)
            .bind(&profile.name)
            .bind(profile.position)
            .execute(&mut *transaction)
            .await?;

        for widget in &profile.widgets {
            sqlx::query(INSERT_WIDGET)
                .bind(&widget.id)
                .bind(&profile.id)
                .bind(widget.kind.as_str())
                .bind(i64::from(widget.column))
                .bind(i64::from(widget.row))
                .bind(i64::from(widget.width))
                .bind(i64::from(widget.height))
                .bind(i64::from(u8::from(widget.hidden)))
                .bind(encode_settings(&widget.settings)?)
                .execute(&mut *transaction)
                .await?;
        }
    }

    sqlx::query("INSERT INTO dashboard_active (singleton, profile_id) VALUES (1, ?1)")
        .bind(&layout.active_profile_id)
        .execute(&mut *transaction)
        .await?;

    transaction.commit().await?;
    Ok(())
}

#[allow(clippy::type_complexity)]
fn to_widget(row: WidgetRowTuple) -> Result<WidgetRow, StoreError> {
    let (id, profile_id, kind, column, row_index, width, height, hidden, settings) = row;

    let kind = WidgetKind::parse(&kind).ok_or_else(|| StoreError::InvalidColumn {
        column: "dashboard_widgets.kind",
        value: kind.clone(),
    })?;

    let settings: WidgetSettings =
        serde_json::from_str(&settings).map_err(|source| StoreError::InvalidJson {
            key: format!("dashboard_widgets.settings[{id}]"),
            source,
        })?;

    Ok(WidgetRow {
        profile_id,
        widget: WidgetInstance {
            id,
            kind,
            column: to_u16(column, "dashboard_widgets.column_index")?,
            row: to_u16(row_index, "dashboard_widgets.row_index")?,
            width: to_u16(width, "dashboard_widgets.width")?,
            height: to_u16(height, "dashboard_widgets.height")?,
            hidden: hidden != 0,
            settings,
        },
    })
}

fn to_u16(value: i64, column: &'static str) -> Result<u16, StoreError> {
    u16::try_from(value).map_err(|_| StoreError::InvalidColumn {
        column,
        value: value.to_string(),
    })
}

fn encode_settings(settings: &WidgetSettings) -> Result<String, StoreError> {
    serde_json::to_string(settings).map_err(|source| StoreError::InvalidJson {
        key: "widgets.settings".to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::{DashboardLayout, LowStockThreshold, ThresholdUnit};
    use sqlx::SqlitePool;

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

    async fn widget_count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM dashboard_widgets")
            .fetch_one(pool)
            .await
            .expect("count")
    }

    fn default_threshold() -> Option<LowStockThreshold> {
        Some(LowStockThreshold {
            value: 20.0,
            unit: ThresholdUnit::Percent,
        })
    }

    #[tokio::test]
    async fn empty_database_has_no_layout() {
        let fixture = fixture().await;
        assert!(load(&fixture.pool).await.expect("load").is_none());
    }

    #[tokio::test]
    async fn layout_round_trips_through_database() {
        let fixture = fixture().await;
        let layout = DashboardLayout::default_layout();
        replace(&fixture.pool, &layout).await.expect("replace");

        let stored = load(&fixture.pool)
            .await
            .expect("load")
            .expect("layout exists");
        assert_eq!(stored.active_profile_id, layout.active_profile_id);
        assert_eq!(stored.profiles.len(), 1);
        let n = pp_domain::default_widgets().len();
        assert_eq!(stored.profiles[0].widgets.len(), n);
        assert_eq!(widget_count(&fixture.pool).await, n as i64);

        let low_stock = stored.profiles[0]
            .widgets
            .iter()
            .find(|widget| widget.kind == WidgetKind::LowStock)
            .expect("low stock widget");
        assert_eq!(low_stock.settings.threshold, default_threshold());
    }

    #[tokio::test]
    async fn replace_removes_stale_profiles_and_widgets() {
        let fixture = fixture().await;
        let mut layout = DashboardLayout::default_layout();
        let mut second = layout.profiles[0].clone();
        second.id = uuid::Uuid::new_v4().to_string();
        second.name = "Печать".to_owned();
        second.position = 1;
        // Копия профиля должна получить собственные идентификаторы виджетов.
        for widget in &mut second.widgets {
            widget.id = uuid::Uuid::new_v4().to_string();
        }
        layout.profiles.push(second);
        replace(&fixture.pool, &layout).await.expect("replace two");
        let n = pp_domain::default_widgets().len() as i64;
        assert_eq!(widget_count(&fixture.pool).await, 2 * n);

        let mut single = layout.clone();
        single.profiles.truncate(1);
        single.active_profile_id = single.profiles[0].id.clone();
        replace(&fixture.pool, &single).await.expect("replace one");

        let stored = load(&fixture.pool).await.expect("load").expect("layout");
        assert_eq!(stored.profiles.len(), 1);
        assert_eq!(widget_count(&fixture.pool).await, n);
    }

    #[tokio::test]
    async fn active_profile_falls_back_when_missing() {
        let fixture = fixture().await;
        let layout = DashboardLayout::default_layout();
        replace(&fixture.pool, &layout).await.expect("replace");

        // Имитируем ручную правку базы: строка активного профиля удалена.
        sqlx::query("DELETE FROM dashboard_active")
            .execute(&fixture.pool)
            .await
            .expect("delete active");

        let stored = load(&fixture.pool).await.expect("load").expect("layout");
        assert_eq!(stored.active_profile_id, stored.profiles[0].id);
    }

    #[tokio::test]
    async fn unknown_widget_kind_is_reported_not_ignored() {
        let fixture = fixture().await;
        replace(&fixture.pool, &DashboardLayout::default_layout())
            .await
            .expect("replace");
        // Схема защищает столбец CHECK-ом, поэтому недопустимый тип можно
        // записать только в обход неё — так и имитируем повреждённую базу.
        // PRAGMA действует на соединение, поэтому оба запроса идут через одно.
        let mut connection = fixture.pool.acquire().await.expect("connection");
        sqlx::query("PRAGMA ignore_check_constraints = ON")
            .execute(&mut *connection)
            .await
            .expect("ignore checks");
        sqlx::query("UPDATE dashboard_widgets SET kind = 'printer_status'")
            .execute(&mut *connection)
            .await
            .expect("update");
        drop(connection);

        let error = load(&fixture.pool).await.expect_err("corrupt kind");
        assert!(matches!(
            error,
            StoreError::InvalidColumn {
                column: "dashboard_widgets.kind",
                ..
            }
        ));
    }

    #[tokio::test]
    async fn broken_settings_json_is_reported() {
        let fixture = fixture().await;
        replace(&fixture.pool, &DashboardLayout::default_layout())
            .await
            .expect("replace");
        sqlx::query("UPDATE dashboard_widgets SET settings = '{oops'")
            .execute(&fixture.pool)
            .await
            .expect("update");

        let error = load(&fixture.pool).await.expect_err("corrupt json");
        assert!(matches!(error, StoreError::InvalidJson { .. }));
    }

    #[tokio::test]
    async fn widget_settings_survive_replace() {
        let fixture = fixture().await;
        let mut layout = DashboardLayout::default_layout();
        let spool_id = uuid::Uuid::new_v4().to_string();
        let widget_id = {
            let mut widget = WidgetInstance::new(WidgetKind::SpoolDetail, 0, 12);
            widget.settings.spool_id = Some(spool_id.clone());
            widget.hidden = true;
            let id = widget.id.clone();
            layout.profiles[0].widgets.push(widget);
            id
        };

        replace(&fixture.pool, &layout).await.expect("replace");
        let stored = load(&fixture.pool).await.expect("load").expect("layout");
        let stored_widget = stored.profiles[0]
            .widgets
            .iter()
            .find(|widget| widget.id == widget_id)
            .expect("widget");
        assert!(stored_widget.hidden);
        assert_eq!(
            stored_widget.settings.spool_id.as_deref(),
            Some(spool_id.as_str())
        );
    }

    #[test]
    fn settings_encoding_omits_empty_fields() {
        let encoded = encode_settings(&WidgetSettings::default()).expect("encode");
        assert_eq!(encoded, "{}");

        let settings = WidgetSettings {
            spool_id: Some(uuid::Uuid::new_v4().to_string()),
            threshold: default_threshold(),
            ..WidgetSettings::default()
        };
        let encoded = encode_settings(&settings).expect("encode");
        let decoded: WidgetSettings = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(decoded, settings);
    }
}
