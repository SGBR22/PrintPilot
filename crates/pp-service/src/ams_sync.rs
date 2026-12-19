//! Импорт катушек из AMS в склад с подтверждением пользователя.
//!
//! Сервис связывает снимок AMS (его передаёт слой API из подписки принтеров),
//! склад катушек и таблицу привязок. Правила дедупликации и валидации решений
//! живут в `pp-domain`, SQL — в `pp-store`; здесь только оркестрация сценария
//! и журнал событий.

use std::collections::HashSet;

use pp_domain::printers::AmsState;
use pp_domain::{
    AmsImportAction, AmsImportDecision, AmsSpoolLink, AmsTrayImport, DomainError, Spool,
    check_decision, linked_weight_updates, plan_ams_import, replaced_links,
};
use pp_store::{ams_links, spools};
use serde::Serialize;
use serde_json::json;
use sqlx::SqlitePool;
use tracing::info;

use crate::error::ServiceError;
use crate::spool_service::SpoolView;

/// План импорта из AMS для экрана подтверждения.
#[derive(Debug, Clone, Serialize)]
pub struct AmsImportView {
    /// Принтер, чей AMS разбирается.
    pub printer_id: String,
    /// Предложения по всем треям всех юнитов.
    pub trays: Vec<AmsTrayImport>,
    /// Сколько остатков привязанных катушек обновилось из телеметрии
    /// в этом запросе (только в сторону уменьшения).
    pub refreshed_weights: usize,
}

/// Итог подтверждённого импорта.
#[derive(Debug, Clone, Serialize)]
pub struct AmsImportResultView {
    /// Созданные катушки (действие `create_new`).
    pub created: Vec<SpoolView>,
    /// Новые привязки к существующим катушкам (действие `link_existing`).
    pub linked: Vec<AmsSpoolLink>,
    /// Сколько треев пропущено (действие `skip`).
    pub skipped: usize,
}

/// Сервис синхронизации AMS со складом.
#[derive(Debug, Clone)]
pub struct AmsSyncService {
    pool: SqlitePool,
}

impl AmsSyncService {
    /// Создаёт сервис поверх готового пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Строит план импорта по снимку AMS.
    ///
    /// Заодно обновляет остатки уже привязанных катушек из телеметрии:
    /// привязка подтверждена пользователем ранее, поэтому повторное
    /// подтверждение не требуется. Остаток только уменьшается.
    pub async fn plan(
        &self,
        printer_id: &str,
        ams: &AmsState,
    ) -> Result<AmsImportView, ServiceError> {
        let refreshed = self.refresh_weights(printer_id, ams).await?;
        let links = ams_links::list_for_printer(&self.pool, printer_id).await?;
        let elsewhere = self.linked_elsewhere(printer_id).await?;
        let mut all_spools = spools::list(&self.pool).await?;
        all_spools.retain(|spool| !elsewhere.contains(&spool.id));

        let trays = plan_ams_import(ams, &all_spools, &links);
        Ok(AmsImportView {
            printer_id: printer_id.to_owned(),
            trays,
            refreshed_weights: refreshed,
        })
    }

    /// Катушки, занятые слотами других принтеров.
    async fn linked_elsewhere(&self, printer_id: &str) -> Result<HashSet<String>, ServiceError> {
        Ok(ams_links::list(&self.pool)
            .await?
            .into_iter()
            .filter(|link| link.printer_id != printer_id)
            .map(|link| link.spool_id)
            .collect())
    }

    /// Списывает остаток привязанных катушек по телеметрии AMS.
    ///
    /// Привязку пользователь уже подтвердил, поэтому списание идёт само —
    /// при каждом изменении процента остатка в AMS. Остаток только уменьшается;
    /// каждое списание попадает в журнал.
    pub async fn refresh_weights(
        &self,
        printer_id: &str,
        ams: &AmsState,
    ) -> Result<usize, ServiceError> {
        let links = ams_links::list_for_printer(&self.pool, printer_id).await?;
        if links.is_empty() {
            return Ok(0);
        }
        let all_spools = spools::list(&self.pool).await?;
        // Заменённую в слоте катушку отвязываем, иначе её расход позже
        // спишется со старой записи склада.
        let replaced: Vec<AmsSpoolLink> = replaced_links(ams, &links, &all_spools)
            .into_iter()
            .cloned()
            .collect();
        for link in &replaced {
            if ams_links::delete_by_slot(&self.pool, printer_id, link.ams_unit, link.slot).await? {
                let payload = json!({
                    "printer_id": printer_id,
                    "spool_id": link.spool_id,
                    "ams_unit": link.ams_unit,
                    "slot": link.slot,
                });
                crate::record_soft(
                    &self.pool,
                    "ams_spool_replaced",
                    "катушка в слоте AMS заменена: привязка снята, подтвердите импорт",
                    &payload,
                )
                .await;
            }
        }
        let links: Vec<AmsSpoolLink> = links
            .into_iter()
            .filter(|link| !replaced.contains(link))
            .collect();
        let updates = linked_weight_updates(ams, &links, &all_spools);
        let mut applied = 0;
        for (spool_id, remaining) in &updates {
            // Пишет только тот, кто реально уменьшил остаток: повторный или
            // параллельный вызов с тем же снимком не удваивает списание.
            if !ams_links::update_remaining(&self.pool, spool_id, *remaining, &now_rfc3339())
                .await?
            {
                continue;
            }
            applied += 1;
            let before = all_spools
                .iter()
                .find(|spool| &spool.id == spool_id)
                .map_or(0, |spool| spool.remaining_weight_g);
            let payload = json!({
                "printer_id": printer_id,
                "spool_id": spool_id,
                "remaining_g": remaining,
                "spent_g": before - remaining,
            });
            crate::record_soft(
                &self.pool,
                "ams_usage",
                &format!(
                    "списано по AMS: {} г, осталось {remaining} г",
                    before - remaining
                ),
                &payload,
            )
            .await;
        }
        Ok(applied)
    }

    /// Применяет решения пользователя по предложенным треям.
    ///
    /// Каждое решение проверяется доменом против текущих привязок и склада;
    /// привязки, созданные в этом же вызове, видны следующим решениям —
    /// двойная привязка одной катушки внутри одного подтверждения отсекается.
    pub async fn confirm(
        &self,
        printer_id: &str,
        ams: &AmsState,
        decisions: Vec<AmsImportDecision>,
    ) -> Result<AmsImportResultView, ServiceError> {
        let mut links = ams_links::list_for_printer(&self.pool, printer_id).await?;
        let elsewhere = self.linked_elsewhere(printer_id).await?;
        // Всё подтверждение — одна транзакция: ошибка в любом решении
        // откатывает уже записанные катушки и привязки.
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(pp_store::StoreError::from)?;

        let mut created = Vec::new();
        let mut linked = Vec::new();
        let mut skipped = 0;

        for decision in &decisions {
            if decision.action == AmsImportAction::Skip {
                skipped += 1;
                continue;
            }

            // Решение обязано относиться к реальному непустому трею снимка:
            // иначе в базу попадёт привязка к слоту, которого нет.
            let tray_present = ams
                .units
                .iter()
                .find(|unit| unit.index == decision.ams_unit)
                .and_then(|unit| unit.trays.iter().find(|t| t.slot == decision.slot))
                .is_some_and(|tray| {
                    tray.material
                        .as_deref()
                        .is_some_and(|material| !material.trim().is_empty())
                });
            if !tray_present {
                return Err(ServiceError::Domain(DomainError::InvalidAmsLink {
                    field: "slot",
                    reason: format!(
                        "tray {} of unit {} is empty or absent in the current AMS snapshot",
                        decision.slot, decision.ams_unit
                    ),
                }));
            }

            match decision.action {
                AmsImportAction::Skip => {
                    // Отсекается выше; arm нужен только для полноты match.
                    skipped += 1;
                }
                AmsImportAction::CreateNew => {
                    check_decision(decision, &links, true)?;
                    let Some(input) = decision.spool.clone() else {
                        return Err(ServiceError::Domain(DomainError::InvalidAmsLink {
                            field: "spool",
                            reason: "is required for action `create_new`".to_owned(),
                        }));
                    };
                    let spool = Spool::create(input)?;
                    spools::insert(&mut *tx, &spool).await?;
                    let link = AmsSpoolLink::create(
                        printer_id,
                        decision.ams_unit,
                        decision.slot,
                        &spool.id,
                    );
                    ams_links::insert(&mut *tx, &link).await?;
                    created.push(SpoolView::from(spool));
                    links.push(link);
                }
                AmsImportAction::LinkExisting => {
                    let Some(spool_id) = decision.spool_id.clone() else {
                        return Err(ServiceError::Domain(DomainError::InvalidAmsLink {
                            field: "spool_id",
                            reason: "is required for action `link_existing`".to_owned(),
                        }));
                    };
                    if elsewhere.contains(&spool_id) {
                        return Err(ServiceError::Domain(DomainError::InvalidAmsLink {
                            field: "spool_id",
                            reason: format!(
                                "spool `{spool_id}` is already linked to another printer"
                            ),
                        }));
                    }
                    let exists = spools::get(&self.pool, &spool_id).await?.is_some();
                    check_decision(decision, &links, exists)?;
                    let link = AmsSpoolLink::create(
                        printer_id,
                        decision.ams_unit,
                        decision.slot,
                        &spool_id,
                    );
                    ams_links::insert(&mut *tx, &link).await?;
                    links.push(link.clone());
                    linked.push(link);
                }
            }
        }

        tx.commit().await.map_err(pp_store::StoreError::from)?;

        let payload = json!({
            "printer_id": printer_id,
            "created": created.len(),
            "linked": linked.len(),
            "skipped": skipped,
        });
        crate::record_soft(
            &self.pool,
            "ams_import",
            &format!(
                "импорт из AMS: создано {}, привязано {}, пропущено {}",
                created.len(),
                linked.len(),
                skipped
            ),
            &payload,
        )
        .await;

        info!(printer = %printer_id, created = created.len(), linked = linked.len(), "ams import confirmed");
        Ok(AmsImportResultView {
            created,
            linked,
            skipped,
        })
    }

    /// Снимает привязку слота, например после замены катушки в AMS.
    /// Катушка остаётся на складе. Возвращает `false`, если привязки не было.
    pub async fn unlink(
        &self,
        printer_id: &str,
        ams_unit: u8,
        slot: u8,
    ) -> Result<bool, ServiceError> {
        let removed = ams_links::delete_by_slot(&self.pool, printer_id, ams_unit, slot).await?;
        if removed {
            info!(printer = %printer_id, ams_unit, slot, "ams slot unlinked");
        }
        Ok(removed)
    }
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
