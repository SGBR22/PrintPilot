//! Сценарии склада физических катушек.
//!
//! Сервис связывает доменную валидацию, репозиторий и журнал событий.
//! Наружу отдаются представления (`SpoolView`), в которых уже посчитан
//! процент остатка: фронтенд не должен повторять эту арифметику.

use pp_domain::{Spool, SpoolInput, percent_of};
use pp_store::spools;
use serde::Serialize;
use serde_json::json;
use sqlx::SqlitePool;
use tracing::info;

use crate::error::ServiceError;

/// Катушка вместе с расчётными полями для интерфейса.
#[derive(Debug, Clone, Serialize)]
pub struct SpoolView {
    /// Поля катушки как есть.
    #[serde(flatten)]
    pub spool: Spool,
    /// Остаток в процентах от номинальной массы пластика (0…100, десятые).
    pub remaining_percent: f64,
}

impl From<Spool> for SpoolView {
    fn from(spool: Spool) -> Self {
        let remaining_percent = spool.remaining_percent();
        Self {
            spool,
            remaining_percent,
        }
    }
}

/// Сводка по складу.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SpoolSummary {
    /// Количество катушек.
    pub count: i64,
    /// Суммарный остаток пластика, г.
    pub remaining_total_g: i64,
    /// Суммарная номинальная масса пластика, г.
    pub nominal_total_g: i64,
    /// Суммарный остаток в процентах от суммарного номинала.
    pub remaining_percent: f64,
}

/// Ответ списка катушек.
#[derive(Debug, Clone, Serialize)]
pub struct SpoolListView {
    /// Катушки: сначала недавно добавленные.
    pub items: Vec<SpoolView>,
    /// Сводка по всему складу (не зависит от фильтров интерфейса).
    pub summary: SpoolSummary,
}

/// Сервис склада.
#[derive(Debug, Clone)]
pub struct SpoolService {
    pool: SqlitePool,
}

impl SpoolService {
    /// Создаёт сервис поверх готового пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Все катушки и сводка по складу.
    pub async fn list(&self) -> Result<SpoolListView, ServiceError> {
        let items = spools::list(&self.pool)
            .await?
            .into_iter()
            .map(SpoolView::from)
            .collect();
        let totals = spools::totals(&self.pool).await?;

        Ok(SpoolListView {
            items,
            summary: SpoolSummary {
                count: totals.count,
                remaining_total_g: totals.remaining_weight_g,
                nominal_total_g: totals.nominal_weight_g,
                remaining_percent: percent_of(totals.remaining_weight_g, totals.nominal_weight_g),
            },
        })
    }

    /// Одна катушка; отсутствие — доменная ошибка `not_found`.
    pub async fn get(&self, id: &str) -> Result<SpoolView, ServiceError> {
        Ok(SpoolView::from(self.require(id).await?))
    }

    /// Добавляет катушку.
    pub async fn create(&self, input: SpoolInput) -> Result<SpoolView, ServiceError> {
        self.create_as(None, input).await
    }

    /// Добавляет катушку с идентификатором, который выбрал клиент.
    ///
    /// Повтор после обрыва связи возвращает уже созданную катушку, а не вторую.
    pub async fn create_as(
        &self,
        id: Option<String>,
        input: SpoolInput,
    ) -> Result<SpoolView, ServiceError> {
        let mut spool = Spool::create(input)?;
        if let Some(id) = id {
            if let Some(existing) = spools::get(&self.pool, &id).await? {
                return Ok(SpoolView::from(existing));
            }
            spool.id = id;
        }
        spools::insert(&self.pool, &spool).await?;

        let payload = json!({
            "id": spool.id,
            "manufacturer": spool.manufacturer,
            "name": spool.name,
            "material": spool.material.as_str(),
            "remaining_weight_g": spool.remaining_weight_g,
        });
        crate::record_soft(
            &self.pool,
            "spool_added",
            &format!(
                "катушка добавлена: {} {} ({} г)",
                spool.manufacturer, spool.name, spool.remaining_weight_g
            ),
            &payload,
        )
        .await;

        info!(id = %spool.id, "spool added");
        Ok(SpoolView::from(spool))
    }

    /// Полностью заменяет содержимое катушки, сохраняя id и дату добавления.
    ///
    /// `base` — `updated_at` записи, которую открыл клиент: если с тех пор её
    /// изменили, правка отклоняется, а не затирает чужую.
    pub async fn replace(
        &self,
        id: &str,
        input: SpoolInput,
        base: Option<&str>,
    ) -> Result<SpoolView, ServiceError> {
        let current = self.require(id).await?;
        let read_at = current.updated_at.clone();
        if base.is_some_and(|base| base != read_at) {
            return Err(pp_domain::DomainError::Conflict.into());
        }
        // Валидация выполняется до обращения к базе: некорректный ввод
        // не должен даже начинать транзакцию.
        let updated = current.with_input(input)?;

        if !spools::replace(&self.pool, &updated, &read_at).await? {
            // Между чтением и записью катушку удалили или её остаток обновил AMS.
            self.require(id).await?;
            return Err(pp_domain::DomainError::Conflict.into());
        }

        let payload = json!({
            "id": updated.id,
            "remaining_weight_g": updated.remaining_weight_g,
            "nominal_weight_g": updated.nominal_weight_g,
        });
        crate::record_soft(
            &self.pool,
            "spool_updated",
            &format!(
                "катушка изменена: {} {} ({} г)",
                updated.manufacturer, updated.name, updated.remaining_weight_g
            ),
            &payload,
        )
        .await;

        info!(id = %updated.id, "spool updated");
        Ok(SpoolView::from(updated))
    }

    /// Удаляет катушку.
    pub async fn delete(&self, id: &str) -> Result<(), ServiceError> {
        let current = self.require(id).await?;
        if !spools::delete(&self.pool, id).await? {
            return Err(ServiceError::Domain(
                pp_domain::DomainError::SpoolNotFound { id: id.to_owned() },
            ));
        }

        let payload = json!({ "id": current.id, "name": current.name });
        crate::record_soft(
            &self.pool,
            "spool_deleted",
            &format!("катушка удалена: {} {}", current.manufacturer, current.name),
            &payload,
        )
        .await;

        info!(id = %current.id, "spool deleted");
        Ok(())
    }

    async fn require(&self, id: &str) -> Result<Spool, ServiceError> {
        spools::get(&self.pool, id).await?.ok_or_else(|| {
            ServiceError::Domain(pp_domain::DomainError::SpoolNotFound { id: id.to_owned() })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::{Currency, MaterialType, Money};

    fn cost(amount_minor: i64) -> Option<Money> {
        Money::new(amount_minor, Currency::Rub).ok()
    }

    #[test]
    fn summary_percent_uses_nominal_total() {
        assert_eq!(percent_of(0, 0), 0.0);
        assert_eq!(percent_of(1_500, 2_000), 75.0);
    }

    #[test]
    fn view_reports_percent_from_domain() {
        let input = SpoolInput {
            manufacturer: "Bambu Lab".to_owned(),
            name: "PLA Basic".to_owned(),
            material: MaterialType::Pla,
            color_hex: "#ff8a00".to_owned(),
            color_name: None,
            nominal_weight_g: 1_000,
            remaining_weight_g: 250,
            purchase_cost: cost(2_490),
            note: None,
        };
        let view = SpoolView::from(Spool::create(input).expect("spool"));
        assert_eq!(view.remaining_percent, 25.0);
        assert_eq!(view.spool.remaining_weight_g, 250);
    }
}
