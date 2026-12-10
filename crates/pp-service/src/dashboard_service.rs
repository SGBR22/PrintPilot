//! Сценарии персонализируемого рабочего пространства.
//!
//! Сервис держит три операции: чтение раскладки, её полное сохранение и сброс
//! активного профиля к стандартной компоновке. Любая запись — один документ
//! целиком, поэтому «полупустое» рабочее пространство не появляется даже при
//! сбое посреди сохранения.
//!
//! Повреждённая или устаревшая раскладка не блокирует приложение: сервис
//! фиксирует событие и заменяет её стандартной. Это единственное место, где
//! допустима потеря пользовательских настроек, и она всегда видна в журнале.

use pp_domain::{DashboardLayout, DashboardProfile, DomainError, WidgetKind};
use pp_store::{dashboard, events};
use serde::Serialize;
use serde_json::json;
use sqlx::SqlitePool;
use tracing::{info, warn};

use crate::error::ServiceError;

/// Метаданные типа виджета: по ним строится библиотека в интерфейсе.
///
/// Размеры приходят из домена, а не дублируются во frontend: новая граница
/// размера сразу видна и валидации, и панели «Добавить виджет».
#[derive(Debug, Clone, Serialize)]
pub struct WidgetKindInfo {
    /// Стабильный идентификатор типа.
    pub kind: &'static str,
    /// Минимальная ширина в колонках.
    pub min_width: u16,
    /// Минимальная высота в строках.
    pub min_height: u16,
    /// Максимальная ширина в колонках.
    pub max_width: u16,
    /// Максимальная высота в строках.
    pub max_height: u16,
    /// Ширина нового экземпляра.
    pub default_width: u16,
    /// Высота нового экземпляра.
    pub default_height: u16,
}

impl WidgetKindInfo {
    fn for_kind(kind: WidgetKind) -> Self {
        let limits = kind.limits();
        Self {
            kind: kind.as_str(),
            min_width: limits.min_width,
            min_height: limits.min_height,
            max_width: limits.max_width,
            max_height: limits.max_height,
            default_width: limits.default_width,
            default_height: limits.default_height,
        }
    }

    /// Все известные типы виджетов в порядке библиотеки.
    #[must_use]
    pub fn all() -> Vec<Self> {
        WidgetKind::ALL
            .iter()
            .copied()
            .map(Self::for_kind)
            .collect()
    }
}

/// Раскладка и метаданные, которые нужны главной странице.
#[derive(Debug, Clone, Serialize)]
pub struct DashboardView {
    /// Идентификатор профиля, который показан пользователю.
    pub active_profile_id: String,
    /// Профили рабочего пространства.
    pub profiles: Vec<DashboardProfile>,
    /// Доступные типы виджетов и их размеры.
    pub kinds: Vec<WidgetKindInfo>,
}

/// Сервис рабочего пространства.
#[derive(Debug, Clone)]
pub struct DashboardService {
    pool: SqlitePool,
}

impl DashboardService {
    /// Создаёт сервис поверх готового пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Читает раскладку, создавая стандартную при первом обращении.
    pub async fn read(&self) -> Result<DashboardView, ServiceError> {
        match self.load().await {
            Ok(Some(layout)) => Ok(view(layout)),
            Ok(None) => {
                let layout = DashboardLayout::default_layout();
                self.store(&layout).await?;
                self.record(
                    "dashboard_initialized",
                    "рабочее пространство создано",
                    json!({ "profiles": 1, "composed": "default" }),
                )
                .await?;
                Ok(view(layout))
            }
            Err(error) if error.is_recoverable() => {
                warn!(error = %error, "dashboard layout is corrupt, restoring default");
                let layout = DashboardLayout::default_layout();
                self.store(&layout).await?;
                self.record(
                    "dashboard_layout_recovered",
                    "раскладка рабочего пространства восстановлена по умолчанию",
                    json!({ "reason": error.to_string() }),
                )
                .await?;
                Ok(view(layout))
            }
            Err(error) => Err(error),
        }
    }

    /// Сохраняет присланную раскладку целиком.
    pub async fn save(&self, layout: DashboardLayout) -> Result<DashboardView, ServiceError> {
        layout.validate()?;
        self.validate_printer_bindings(&layout).await?;
        let widgets = total_widgets(&layout);
        self.store(&layout).await?;
        self.record(
            "dashboard_layout_saved",
            &format!(
                "рабочее пространство сохранено: профилей {}, виджетов {widgets}",
                layout.profiles.len()
            ),
            json!({ "profiles": layout.profiles.len(), "widgets": widgets }),
        )
        .await?;
        Ok(view(layout))
    }

    /// Проверяет, что все виджеты привязаны к существующим принтерам.
    async fn validate_printer_bindings(
        &self,
        layout: &DashboardLayout,
    ) -> Result<(), ServiceError> {
        let referenced: Vec<&str> = layout
            .profiles
            .iter()
            .flat_map(|profile| profile.widgets.iter())
            .filter_map(|widget| widget.settings.printer_id.as_deref())
            .collect();
        if referenced.is_empty() {
            return Ok(());
        }
        let known: std::collections::HashSet<String> = pp_store::printers::list(&self.pool)
            .await?
            .into_iter()
            .map(|row| row.printer.id)
            .collect();
        for id in referenced {
            if !known.contains(id) {
                return Err(DomainError::InvalidDashboard {
                    field: "widgets.settings.printer_id",
                    reason: "принтер не найден".to_owned(),
                }
                .into());
            }
        }
        Ok(())
    }

    /// Возвращает активному профилю стандартный набор виджетов.
    pub async fn reset_active(&self) -> Result<DashboardView, ServiceError> {
        let mut layout = match self.load().await {
            Ok(Some(layout)) => layout,
            Ok(None) => DashboardLayout::default_layout(),
            Err(error) if error.is_recoverable() => DashboardLayout::default_layout(),
            Err(error) => return Err(error),
        };
        layout.reset_active()?;
        self.store(&layout).await?;
        self.record(
            "dashboard_layout_reset",
            "стандартная компоновка восстановлена",
            json!({ "profile_id": layout.active_profile_id }),
        )
        .await?;
        Ok(view(layout))
    }

    async fn load(&self) -> Result<Option<DashboardLayout>, ServiceError> {
        let Some(mut layout) = dashboard::load(&self.pool).await? else {
            return Ok(None);
        };
        // Пределы размеров могли измениться между версиями (AMS закреплён):
        // старая раскладка подгоняется и сохраняется, а не сбрасывается целиком.
        if layout.fit_limits() && layout.validate().is_ok() {
            self.store(&layout).await?;
        }
        // Сохранённая раскладка тоже проверяется: база могла быть изменена
        // в обход ядра. Ошибка помечается как повреждение хранилища, чтобы
        // `read` восстановил стандартную компоновку, а не вернул 422.
        match layout.validate() {
            Ok(()) => Ok(Some(layout)),
            Err(error) => Err(ServiceError::Store(pp_store::StoreError::Domain(error))),
        }
    }

    async fn store(&self, layout: &DashboardLayout) -> Result<(), ServiceError> {
        dashboard::replace(&self.pool, layout).await?;
        Ok(())
    }

    async fn record(
        &self,
        kind: &str,
        message: &str,
        payload: serde_json::Value,
    ) -> Result<(), ServiceError> {
        events::record(
            &self.pool,
            pp_domain::EventLevel::Info,
            kind,
            message,
            Some(&payload),
        )
        .await?;
        info!(kind, "dashboard layout updated");
        Ok(())
    }
}

fn view(layout: DashboardLayout) -> DashboardView {
    DashboardView {
        active_profile_id: layout.active_profile_id,
        profiles: layout.profiles,
        kinds: WidgetKindInfo::all(),
    }
}

fn total_widgets(layout: &DashboardLayout) -> usize {
    layout
        .profiles
        .iter()
        .map(|profile| profile.widgets.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::{ThresholdUnit, WidgetInstance};

    #[test]
    fn kind_info_covers_every_type() {
        let kinds = WidgetKindInfo::all();
        assert_eq!(kinds.len(), WidgetKind::ALL.len());
        assert_eq!(kinds[0].kind, "stock_summary");
        for info in &kinds {
            assert!(info.min_width <= info.default_width);
            assert!(info.default_height <= info.max_height);
        }
        assert!(
            serde_json::to_value(&kinds[0])
                .expect("serializable")
                .get("max_height")
                .is_some()
        );
    }

    #[test]
    fn default_threshold_uses_percent() {
        let layout = DashboardLayout::default_layout();
        let widget = layout.profiles[0]
            .widgets
            .iter()
            .find(|widget| widget.kind == WidgetKind::LowStock)
            .expect("low stock");
        let threshold = widget.settings.threshold.expect("threshold");
        assert_eq!(threshold.unit, ThresholdUnit::Percent);
        assert!((threshold.value - 20.0).abs() < f64::EPSILON);
    }

    #[test]
    fn total_widgets_sums_profiles() {
        let mut layout = DashboardLayout::default_layout();
        let mut second = layout.profiles[0].clone();
        second.id = uuid::Uuid::new_v4().to_string();
        second.widgets = vec![WidgetInstance::new(WidgetKind::StockSummary, 0, 0)];
        layout.profiles.push(second);
        assert_eq!(
            total_widgets(&layout),
            pp_domain::default_widgets().len() + 1
        );
    }
}
