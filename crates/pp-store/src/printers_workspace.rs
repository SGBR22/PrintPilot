//! Репозиторий компоновки рабочего места принтера.
//!
//! Единственное место, где выполняется SQL по таблице `printer_workspace`.
//! Документ пишется целиком (`INSERT … ON CONFLICT DO UPDATE`), поэтому
//! частично применённой раскладки не бывает.

use pp_domain::printer_workspace::PrinterWorkspace;
use sqlx::SqlitePool;

use crate::StoreError;

const SELECT_LAYOUT: &str = "SELECT layout FROM printer_workspace WHERE singleton = 1";

const UPSERT_LAYOUT: &str = "\
INSERT INTO printer_workspace (singleton, layout, updated_at) VALUES (1, ?1, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
ON CONFLICT(singleton) DO UPDATE SET layout = excluded.layout, updated_at = excluded.updated_at";

/// Загрузка компоновки; `None`, если пользователь ещё её не сохранял.
///
/// # Errors
///
/// Возвращает [`StoreError::InvalidJson`], если запись в базе повреждена.
pub async fn load(pool: &SqlitePool) -> Result<Option<PrinterWorkspace>, StoreError> {
    let row: Option<(String,)> = sqlx::query_as(SELECT_LAYOUT).fetch_optional(pool).await?;
    let Some((layout,)) = row else {
        return Ok(None);
    };
    let workspace = serde_json::from_str(&layout).map_err(|source| StoreError::InvalidJson {
        key: "printer_workspace.layout".to_owned(),
        source,
    })?;
    Ok(Some(workspace))
}

/// Сохраняет компоновку; доменная проверка выполняется до записи.
///
/// # Errors
///
/// Возвращает ошибку домена, если документ нарушает инварианты сетки, и
/// ошибку базы, если запись не удалась.
pub async fn save(pool: &SqlitePool, workspace: &PrinterWorkspace) -> Result<(), StoreError> {
    workspace.validate()?;
    let layout = serde_json::to_string(workspace).map_err(|source| StoreError::InvalidJson {
        key: "printer_workspace.layout".to_owned(),
        source,
    })?;
    sqlx::query(UPSERT_LAYOUT)
        .bind(layout)
        .execute(pool)
        .await?;
    Ok(())
}

/// Удаляет сохранённую компоновку, возвращая интерфейс к раскладке по умолчанию.
///
/// # Errors
///
/// Возвращает ошибку базы, если удаление не удалось.
pub async fn reset(pool: &SqlitePool) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM printer_workspace")
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::printer_workspace::{PrinterWidget, PrinterWidgetKind};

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

    #[tokio::test]
    async fn empty_database_has_no_workspace() {
        let fixture = fixture().await;
        assert!(load(&fixture.pool).await.expect("load").is_none());
    }

    #[tokio::test]
    async fn workspace_round_trips_and_replaces() {
        let fixture = fixture().await;
        let workspace = PrinterWorkspace::default_layout();
        save(&fixture.pool, &workspace).await.expect("save");

        let stored = load(&fixture.pool)
            .await
            .expect("load")
            .expect("workspace exists");
        assert_eq!(stored, workspace);

        let mut changed = workspace;
        changed
            .widgets
            .retain(|widget| widget.kind != PrinterWidgetKind::Ams);
        save(&fixture.pool, &changed).await.expect("replace");
        let stored = load(&fixture.pool)
            .await
            .expect("load")
            .expect("workspace exists");
        assert_eq!(stored.widgets.len(), changed.widgets.len());
    }

    #[tokio::test]
    async fn reset_returns_to_defaults() {
        let fixture = fixture().await;
        save(&fixture.pool, &PrinterWorkspace::default_layout())
            .await
            .expect("save");
        reset(&fixture.pool).await.expect("reset");
        assert!(load(&fixture.pool).await.expect("load").is_none());
    }

    #[tokio::test]
    async fn invalid_layout_is_rejected_before_write() {
        let fixture = fixture().await;
        let mut workspace = PrinterWorkspace::default_layout();
        workspace
            .widgets
            .push(PrinterWidget::new(PrinterWidgetKind::Chart, 11, 20));
        assert!(matches!(
            save(&fixture.pool, &workspace).await,
            Err(StoreError::Domain(_))
        ));
        assert!(load(&fixture.pool).await.expect("load").is_none());
    }

    #[tokio::test]
    async fn corrupt_document_is_reported() {
        let fixture = fixture().await;
        sqlx::query(
            "INSERT INTO printer_workspace (singleton, layout, updated_at) VALUES (1, '{}', 'now')",
        )
        .execute(&fixture.pool)
        .await
        .expect("insert");
        assert!(matches!(
            load(&fixture.pool).await,
            Err(StoreError::InvalidJson { .. })
        ));
    }
}
