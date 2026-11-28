//! Сценарии работы с пользовательскими настройками.

use pp_domain::{SETTINGS_SCHEMA_VERSION, Settings, SettingsPatch};
use pp_store::{events, settings};
use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;
use tracing::info;

use crate::error::ServiceError;

/// Текущее состояние настроек вместе со сведениями о хранилище.
#[derive(Debug, Clone, Serialize)]
pub struct SettingsView {
    /// Версия схемы настроек, известная ядру.
    pub schema_version: i64,
    /// Полный набор значений.
    pub values: Settings,
    /// Время последнего изменения (RFC 3339), если настройки уже записывались.
    pub updated_at: Option<String>,
}

/// Сервис настроек.
#[derive(Debug, Clone)]
pub struct SettingsService {
    pool: SqlitePool,
}

impl SettingsService {
    /// Создаёт сервис поверх готового пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Читает настройки; отсутствующие ключи заменяются значениями по умолчанию.
    pub async fn read(&self) -> Result<SettingsView, ServiceError> {
        let values = settings::load(&self.pool).await?;
        let updated_at = settings::last_updated_at(&self.pool).await?;
        Ok(SettingsView {
            schema_version: SETTINGS_SCHEMA_VERSION,
            values,
            updated_at,
        })
    }

    /// Применяет частичное обновление и фиксирует событие в журнале.
    ///
    /// Если патч не меняет значений, запись в БД и журнал не выполняются:
    /// иначе повторное применение того же значения засоряло бы историю.
    pub async fn update(&self, patch: SettingsPatch) -> Result<SettingsView, ServiceError> {
        if patch.is_empty() {
            return self.read().await;
        }

        let before = settings::load(&self.pool).await?;
        let mut after = before.clone();
        after.apply_patch(&patch);

        let changed = changed_keys(&before, &after);
        if changed.is_empty() {
            return self.read().await;
        }

        settings::save(&self.pool, &after).await?;

        let payload = Value::from(changed.clone());
        let message = format!("настройки обновлены: {}", changed.join(", "));
        events::record(
            &self.pool,
            pp_domain::EventLevel::Info,
            "settings_updated",
            &message,
            Some(&payload),
        )
        .await?;

        info!(keys = ?changed, "settings updated");
        self.read().await
    }
}

fn changed_keys(before: &Settings, after: &Settings) -> Vec<String> {
    let before_entries = before.entries();
    let after_entries = after.entries();
    after_entries
        .into_iter()
        .filter(|(key, value)| before_entries.get(key) != Some(value))
        .map(|(key, _)| key)
        .collect()
}
