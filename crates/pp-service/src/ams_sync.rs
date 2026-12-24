//! Импорт катушек из AMS в склад с подтверждением пользователя.
//!
//! Сервис связывает снимок AMS (его передаёт слой API из подписки принтеров),
//! склад катушек и таблицу привязок. Правила дедупликации и валидации решений
//! живут в `pp-domain`, SQL — в `pp-store`; здесь только оркестрация сценария
//! и журнал событий.

use std::collections::HashSet;
use std::sync::Arc;

use pp_domain::printers::AmsState;
use pp_domain::{
    AmsImportAction, AmsImportDecision, AmsLinkCandidate, AmsSlotState, AmsSpoolLink,
    AmsTrayImport, DomainError, Spool, check_decision, grams_from_percent, linked_weight_updates,
    plan_ams_import, replaced_links,
};
use pp_store::{ams_links, ams_slots, spools};
use serde::Serialize;
use serde_json::json;
use sqlx::SqlitePool;
use tracing::info;

use crate::error::ServiceError;
use crate::spool_service::SpoolView;

/// Расход катушки с прошлого отчёта AMS, граммы.
///
/// Считается по падению процента, а не по карточке склада: разница с карточкой
/// бывает и без печати — после привязки или правки остатка вручную.
fn spent_grams(
    spool_id: &str,
    remaining: i64,
    links: &[AmsSpoolLink],
    known: &[AmsSlotState],
    all_spools: &[Spool],
) -> i64 {
    let before = links
        .iter()
        .find(|link| link.spool_id == spool_id)
        .and_then(|link| {
            known
                .iter()
                .find(|state| state.ams_unit == link.ams_unit && state.slot == link.slot)
        })
        .and_then(|state| state.percent);
    let spool = all_spools.iter().find(|spool| spool.id == spool_id);
    let (Some(before), Some(spool)) = (before, spool) else {
        return 0;
    };
    let dropped = grams_from_percent(spool.nominal_weight_g, before) - remaining;
    dropped.clamp(0, (spool.remaining_weight_g - remaining).max(0))
}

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
    /// Все свободные катушки склада: можно привязать и ту, что не совпала.
    pub others: Vec<AmsLinkCandidate>,
    /// Слоты с новой катушкой, ждущие ответа.
    pub changes: Vec<AmsSlotChange>,
}

/// Новая катушка в слоте, про которую пользователь ещё не ответил.
#[derive(Debug, Clone, Serialize)]
pub struct AmsSlotChange {
    /// Идентификатор принтера.
    pub printer_id: String,
    /// Номер юнита AMS.
    pub ams_unit: u8,
    /// Номер слота внутри юнита.
    pub slot: u8,
    /// Материал, как его сообщил принтер.
    pub material: Option<String>,
    /// Цвет `#rrggbb`.
    pub color_hex: Option<String>,
    /// Остаток, %.
    pub remaining_percent: Option<u8>,
    /// Катушка склада, стоявшая в слоте раньше.
    pub previous: Option<AmsLinkCandidate>,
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
    /// Отчёт принтера и ответ пользователя меняют слоты по очереди.
    gate: Arc<tokio::sync::Mutex<()>>,
}

impl AmsSyncService {
    /// Создаёт сервис поверх готового пула.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            gate: Arc::default(),
        }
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
        let others = all_spools
            .iter()
            .filter(|spool| !links.iter().any(|link| link.spool_id == spool.id))
            .map(AmsLinkCandidate::from)
            .collect();
        let mut changes = self.changes().await?;
        changes.retain(|change| change.printer_id == printer_id);
        Ok(AmsImportView {
            printer_id: printer_id.to_owned(),
            trays,
            refreshed_weights: refreshed,
            others,
            changes,
        })
    }

    /// Слоты всех принтеров, в которых появилась новая катушка.
    pub async fn changes(&self) -> Result<Vec<AmsSlotChange>, ServiceError> {
        let mut slots = ams_slots::list(&self.pool, None).await?;
        slots.retain(|slot| slot.pending && slot.present);
        if slots.is_empty() {
            return Ok(Vec::new());
        }
        let all_spools = spools::list(&self.pool).await?;
        Ok(slots
            .into_iter()
            .map(|slot| AmsSlotChange {
                previous: all_spools
                    .iter()
                    .find(|spool| Some(&spool.id) == slot.previous_spool_id.as_ref())
                    .map(AmsLinkCandidate::from),
                printer_id: slot.printer_id,
                ams_unit: slot.ams_unit,
                slot: slot.slot,
                material: slot.material,
                color_hex: slot.color_hex,
                remaining_percent: slot.percent,
            })
            .collect())
    }

    /// Сверяет слоты с прошлым отчётом и возвращает привязки, чью катушку заменили.
    async fn track_slots(
        printer_id: &str,
        ams: &AmsState,
        links: &[AmsSpoolLink],
        all_spools: &[Spool],
        known: &[AmsSlotState],
        tx: &mut sqlx::SqliteConnection,
    ) -> Result<Vec<AmsSpoolLink>, ServiceError> {
        let find = |unit: u8, slot: u8| {
            known
                .iter()
                .find(|state| state.ams_unit == unit && state.slot == slot)
        };
        for (unit, slot) in &ams.empty_slots {
            if let Some(state) = find(*unit, *slot).filter(|state| state.present) {
                let mut state = state.clone();
                state.present = false;
                ams_slots::save(&mut *tx, &state).await?;
            }
        }
        // Слот, которого ещё нет в таблице, сверяется с остатком на складе.
        let by_stock = replaced_links(ams, links, all_spools);
        let mut replaced = Vec::new();
        for unit in &ams.units {
            for tray in &unit.trays {
                if tray
                    .material
                    .as_deref()
                    .is_none_or(|name| name.trim().is_empty())
                {
                    continue;
                }
                let before = find(unit.index, tray.slot);
                let link = links
                    .iter()
                    .find(|link| link.ams_unit == unit.index && link.slot == tray.slot);
                let mut now = AmsSlotState::observe(printer_id, unit.index, tray);
                let changed = match before {
                    Some(before) => !before.is_same_spool(&now),
                    None => link.is_some_and(|link| by_stock.contains(&link)),
                };
                if changed {
                    now.pending = true;
                    now.previous_spool_id = link.map(|link| link.spool_id.clone()).or_else(|| {
                        before
                            .filter(|state| state.pending)
                            .and_then(|state| state.previous_spool_id.clone())
                    });
                    replaced.extend(link.cloned());
                } else if let Some(before) = before {
                    now.uuid = now.uuid.or_else(|| before.uuid.clone());
                    now.color_hex = now.color_hex.or_else(|| before.color_hex.clone());
                    now.percent = now.percent.or(before.percent);
                    now.pending = before.pending;
                    now.skipped = before.skipped;
                    now.previous_spool_id = before.previous_spool_id.clone();
                }
                if before != Some(&now) {
                    ams_slots::save(&mut *tx, &now).await?;
                }
            }
        }
        Ok(replaced)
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
        let _gate = self.gate.lock().await;
        let links = ams_links::list_for_printer(&self.pool, printer_id).await?;
        let all_spools = spools::list(&self.pool).await?;
        let known = ams_slots::list(&self.pool, Some(printer_id)).await?;
        // Процент слота, остаток и расход пишутся вместе: расход считается от
        // сохранённого процента, и записанный отдельно он терял бы граммы.
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(pp_store::StoreError::from)?;
        // Заменённую в слоте катушку отвязываем, иначе её расход позже
        // спишется со старой записи склада.
        let replaced =
            Self::track_slots(printer_id, ams, &links, &all_spools, &known, &mut tx).await?;
        let mut unlinked = Vec::new();
        for link in &replaced {
            if ams_links::delete_by_slot(&mut *tx, printer_id, link.ams_unit, link.slot).await? {
                unlinked.push(link);
            }
        }
        let kept: Vec<AmsSpoolLink> = links
            .iter()
            .filter(|link| !replaced.contains(link))
            .cloned()
            .collect();
        let mut applied = 0;
        for (spool_id, remaining) in &linked_weight_updates(ams, &kept, &all_spools) {
            // Пишет только тот, кто реально уменьшил остаток: повторный или
            // параллельный вызов с тем же снимком не удваивает списание.
            if !ams_links::update_remaining(&mut *tx, spool_id, *remaining, &now_rfc3339()).await? {
                continue;
            }
            applied += 1;
            let spent = spent_grams(spool_id, *remaining, &kept, &known, &all_spools);
            if spent == 0 {
                continue;
            }
            let payload = json!({
                "printer_id": printer_id,
                "spool_id": spool_id,
                "remaining_g": remaining,
                "spent_g": spent,
            });
            pp_store::events::record(
                &mut *tx,
                pp_domain::EventLevel::Info,
                "ams_usage",
                &format!("списано по AMS: {spent} г, осталось {remaining} г"),
                Some(&payload),
            )
            .await?;
        }
        tx.commit().await.map_err(pp_store::StoreError::from)?;

        for link in unlinked {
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
        let _gate = self.gate.lock().await;
        let mut links = ams_links::list_for_printer(&self.pool, printer_id).await?;
        let known = ams_slots::list(&self.pool, Some(printer_id)).await?;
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
            let before = known
                .iter()
                .find(|state| state.ams_unit == decision.ams_unit && state.slot == decision.slot);
            let previous = before.and_then(|state| state.previous_spool_id.as_deref());
            if let Some(previous) = previous
                .filter(|id| decision.previous_empty && Some(*id) != decision.spool_id.as_deref())
            {
                ams_links::update_remaining(&mut *tx, previous, 0, &now_rfc3339()).await?;
            }
            let answered = ams
                .units
                .iter()
                .find(|unit| unit.index == decision.ams_unit)
                .and_then(|unit| unit.trays.iter().find(|tray| tray.slot == decision.slot))
                .map(|tray| AmsSlotState::observe(printer_id, decision.ams_unit, tray))
                .or_else(|| {
                    // Принтер не на связи: пропустить можно и по сохранённому слоту.
                    let saved = before.filter(|_| decision.action == AmsImportAction::Skip)?;
                    Some(AmsSlotState {
                        pending: false,
                        previous_spool_id: None,
                        ..saved.clone()
                    })
                });
            if let Some(mut state) = answered {
                state.uuid = state
                    .uuid
                    .or_else(|| before.and_then(|before| before.uuid.clone()));
                state.skipped = decision.action == AmsImportAction::Skip;
                // У привязанной катушки от этого процента считается расход:
                // новый запишет только сверка вместе со списанием.
                if let Some(before) = before.filter(|_| {
                    links.iter().any(|link| {
                        link.ams_unit == decision.ams_unit && link.slot == decision.slot
                    })
                }) {
                    state.percent = before.percent.or(state.percent);
                }
                ams_slots::save(&mut *tx, &state).await?;
            }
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
