//! Связка катушек AMS со складом и правила импорта.
//!
//! AMS знает о трее только материал, цвет и процент остатка, а склад ведёт
//! полные карточки физических катушек. Здесь живёт чистая логика, которая
//! строит предложения импорта и проверяет решения пользователя, не зная ни
//! про SQLite, ни про сеть. Дедупликация идёт по двум осям:
//!
//! - слот AMS (`printer_id` + `ams_unit` + `slot`) уже привязан — катушка
//!   учтена, повторный импорт не предлагается;
//! - материал и цвет совпадают с существующей катушкой — предлагается
//!   привязка к ней, чтобы не плодить одинаковые записи.

use serde::{Deserialize, Serialize};

use crate::DomainError;
use crate::printers::{AmsState, AmsTray};
use crate::spool::{MaterialType, Spool, SpoolInput, now_rfc3339};

/// Производитель по умолчанию для катушек, импортируемых из AMS Bambu Lab.
pub const AMS_DEFAULT_MANUFACTURER: &str = "Bambu Lab";

/// Номинальная масса пластика по умолчанию: AMS её не сообщает.
pub const AMS_DEFAULT_NOMINAL_G: i64 = 1_000;

/// Привязка слота AMS принтера к физической катушке склада.
///
/// Слот — естественный идентификатор: одна и та же физическая катушка не
/// может быть привязана к двум слотам, а два одинаковых по характеристикам
/// слота — это легально разные катушки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmsSpoolLink {
    /// Идентификатор принтера.
    pub printer_id: String,
    /// Номер юнита AMS.
    pub ams_unit: u8,
    /// Номер слота внутри юнита.
    pub slot: u8,
    /// Катушка склада.
    pub spool_id: String,
    /// Момент привязки (RFC 3339).
    pub linked_at: String,
    /// Момент последнего изменения привязки (RFC 3339).
    pub updated_at: String,
}

impl AmsSpoolLink {
    /// Создаёт новую привязку слота к катушке.
    #[must_use]
    pub fn create(printer_id: &str, ams_unit: u8, slot: u8, spool_id: &str) -> Self {
        let now = now_rfc3339();
        Self {
            printer_id: printer_id.to_owned(),
            ams_unit,
            slot,
            spool_id: spool_id.to_owned(),
            linked_at: now.clone(),
            updated_at: now,
        }
    }
}

/// Статус трея AMS относительно склада.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmsTrayImportStatus {
    /// Материал не сообщён: трей пуст, импортировать нечего.
    Empty,
    /// Слот уже привязан к катушке склада.
    Linked,
    /// Совпадений на складе нет: предлагается новая катушка.
    New,
    /// На складе есть совпадающие катушки: по умолчанию предлагается привязка.
    MatchesExisting,
}

/// Катушка склада, которую можно привязать к трею (кандидат дедупликации).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmsLinkCandidate {
    /// Идентификатор катушки.
    pub spool_id: String,
    /// Производитель.
    pub manufacturer: String,
    /// Наименование.
    pub name: String,
    /// Тип материала.
    pub material: MaterialType,
    /// Цвет `#rrggbb`.
    pub color_hex: String,
    /// Остаток пластика, г.
    pub remaining_weight_g: i64,
    /// Номинальная масса пластика, г.
    pub nominal_weight_g: i64,
}

impl From<&Spool> for AmsLinkCandidate {
    fn from(spool: &Spool) -> Self {
        Self {
            spool_id: spool.id.clone(),
            manufacturer: spool.manufacturer.clone(),
            name: spool.name.clone(),
            material: spool.material,
            color_hex: spool.color_hex.clone(),
            remaining_weight_g: spool.remaining_weight_g,
            nominal_weight_g: spool.nominal_weight_g,
        }
    }
}

/// Что стояло в слоте AMS при последнем отчёте и ждёт ли он ответа.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmsSlotState {
    /// Идентификатор принтера.
    pub printer_id: String,
    /// Номер юнита AMS.
    pub ams_unit: u8,
    /// Номер слота внутри юнита.
    pub slot: u8,
    /// Метка RFID, если она была.
    pub uuid: Option<String>,
    /// Материал, как его сообщил принтер.
    pub material: Option<String>,
    /// Нормализованный цвет.
    pub color_hex: Option<String>,
    /// Последний известный остаток, %.
    pub percent: Option<u8>,
    /// Катушка стоит в слоте.
    pub present: bool,
    /// Пользователя нужно спросить про новую катушку.
    pub pending: bool,
    /// На вопрос об этой катушке ответили «Пропустить».
    pub skipped: bool,
    /// Катушка склада, стоявшая в слоте раньше.
    pub previous_spool_id: Option<String>,
}

impl AmsSlotState {
    /// Состояние слота по трею, без вопросов к пользователю.
    #[must_use]
    pub fn observe(printer_id: &str, ams_unit: u8, tray: &AmsTray) -> Self {
        Self {
            printer_id: printer_id.to_owned(),
            ams_unit,
            slot: tray.slot,
            uuid: tray.uuid.clone(),
            material: tray.material.clone(),
            color_hex: tray.color.as_deref().and_then(normalize_ams_color),
            percent: tray.remaining_percent,
            present: true,
            pending: false,
            skipped: false,
            previous_spool_id: None,
        }
    }

    /// Та же ли катушка описана новым состоянием слота.
    ///
    /// Метка RFID решает однозначно. Без неё другой катушкой считается смена
    /// материала или цвета, рост остатка и установка в пустой слот.
    #[must_use]
    pub fn is_same_spool(&self, now: &Self) -> bool {
        if let (Some(before), Some(after)) = (&self.uuid, &now.uuid) {
            return before == after;
        }
        let same_color = match (&self.color_hex, &now.color_hex) {
            (Some(before), Some(after)) => before == after,
            _ => true,
        };
        if self.material != now.material || !same_color {
            return false;
        }
        if !self.present {
            // Вернули катушку, про которую уже ответили «Пропустить».
            return self.skipped && self.uuid.is_none() && now.uuid.is_none();
        }
        match (self.percent, now.percent) {
            (Some(before), Some(after)) => {
                i64::from(after) <= i64::from(before) + AMS_REPLACED_JUMP_PERCENT
            }
            _ => true,
        }
    }
}

/// Предложение по одному трею AMS.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AmsTrayImport {
    /// Номер юнита AMS.
    pub ams_unit: u8,
    /// Номер слота внутри юнита.
    pub slot: u8,
    /// Материал как его сообщил принтер; `None` — трей пуст.
    pub material_raw: Option<String>,
    /// Распознанный тип материала; неизвестный сводится к `Other`.
    pub material: MaterialType,
    /// Нормализованный цвет `#rrggbb`; `None`, если принтер его не сообщил
    /// или формат не распознан.
    pub color_hex: Option<String>,
    /// Остаток в процентах; `None`, если принтер его не сообщает.
    pub remaining_percent: Option<u8>,
    /// Трей выбран для следующей печати.
    pub active: bool,
    /// Статус относительно склада.
    pub status: AmsTrayImportStatus,
    /// Привязанная катушка, если слот уже связан со складом.
    pub linked_spool_id: Option<String>,
    /// Совпадающие по материалу и цвету катушки склада (дедупликация).
    pub candidates: Vec<AmsLinkCandidate>,
    /// Предзаполненный черновик новой катушки; заполнен, когда трей не пуст
    /// и не привязан.
    pub draft: Option<SpoolInput>,
}

/// Действие пользователя по трею при подтверждении импорта.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmsImportAction {
    /// Создать новую катушку и привязать её к слоту.
    CreateNew,
    /// Привязать к слоту существующую катушку склада.
    LinkExisting,
    /// Ничего не делать с этим треем.
    Skip,
}

/// Решение пользователя по одному трею.
///
/// Поля плоские, без вложенных перечислений: форма всегда присылает решение
/// целиком, а обязательность проверяется доменом по `action`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AmsImportDecision {
    /// Номер юнита AMS.
    pub ams_unit: u8,
    /// Номер слота внутри юнита.
    pub slot: u8,
    /// Выбранное действие.
    pub action: AmsImportAction,
    /// Данные новой катушки; обязательны для `create_new`.
    #[serde(default)]
    pub spool: Option<SpoolInput>,
    /// Катушка склада; обязательна для `link_existing`.
    #[serde(default)]
    pub spool_id: Option<String>,
    /// Прежняя катушка этого слота закончилась: обнулить её остаток.
    #[serde(default)]
    pub previous_empty: bool,
}

/// Распознаёт материал из строки AMS.
///
/// Принтеры сообщают варианты вроде `PLA-CF`, `PETG HF` или `PA6`: берётся
/// базовый токен до дефиса или пробела. Неизвестное значение сводится к
/// `Other`, чтобы не терять катушку, но и не выдумывать тип.
#[must_use]
pub fn recognize_material(raw: &str) -> MaterialType {
    let normalized = raw.trim().to_uppercase();
    let base = normalized.split(['-', ' ', '_']).next().unwrap_or_default();
    match base {
        "PLA" => MaterialType::Pla,
        "PETG" => MaterialType::Petg,
        "ABS" => MaterialType::Abs,
        "ASA" => MaterialType::Asa,
        "TPU" => MaterialType::Tpu,
        "PA" | "PA6" | "PA11" | "PA12" | "NYLON" => MaterialType::Pa,
        "PC" => MaterialType::Pc,
        "HIPS" => MaterialType::Hips,
        "PVA" | "BVOH" | "SUPPORT" => MaterialType::Support,
        _ => MaterialType::Other,
    }
}

/// Нормализует цвет AMS к `#rrggbb` в нижнем регистре.
///
/// Принимаются `#RRGGBB` и `#RRGGBBAA` (альфа отбрасывается). Любой другой
/// формат — `None`: неправдоподобный цвет хуже отсутствующего.
#[must_use]
pub fn normalize_ams_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#')?;
    if !(hex.len() == 6 || hex.len() == 8) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = &hex[..6];
    Some(format!("#{rgb}").to_lowercase())
}

/// Переводит процент остатка AMS в граммы от номинальной массы.
///
/// Округление к ближайшему грамму; процент выше 100 трактуется как 100.
#[must_use]
pub fn grams_from_percent(nominal_weight_g: i64, percent: u8) -> i64 {
    let percent = i64::from(percent.min(100));
    let grams = (nominal_weight_g * percent + 50) / 100;
    grams.clamp(0, nominal_weight_g)
}

/// Строит предложения импорта по снимку AMS.
///
/// Правила:
/// - трей без материала считается пустым и в импорт не попадает;
/// - привязанный слот помечается `linked` и повторно не предлагается;
/// - если материал и цвет совпадают с катушками склада, они попадают в
///   `candidates` — пользователю предлагается привязка вместо дубликата;
/// - иначе предлагается новая катушка с предзаполненным черновиком.
#[must_use]
pub fn plan_ams_import(
    ams: &AmsState,
    spools: &[Spool],
    links: &[AmsSpoolLink],
) -> Vec<AmsTrayImport> {
    let mut plan = Vec::new();
    for unit in &ams.units {
        for tray in &unit.trays {
            let material_raw = tray
                .material
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            let color_hex = tray.color.as_deref().and_then(normalize_ams_color);
            let Some(raw) = material_raw else {
                plan.push(AmsTrayImport {
                    ams_unit: unit.index,
                    slot: tray.slot,
                    material_raw: None,
                    material: MaterialType::Other,
                    color_hex,
                    remaining_percent: tray.remaining_percent,
                    active: tray.active,
                    status: AmsTrayImportStatus::Empty,
                    linked_spool_id: None,
                    candidates: Vec::new(),
                    draft: None,
                });
                continue;
            };
            let material = recognize_material(&raw);

            let linked = links
                .iter()
                .find(|link| link.ams_unit == unit.index && link.slot == tray.slot);

            if let Some(link) = linked {
                plan.push(AmsTrayImport {
                    ams_unit: unit.index,
                    slot: tray.slot,
                    material_raw: Some(raw),
                    material,
                    color_hex,
                    remaining_percent: tray.remaining_percent,
                    active: tray.active,
                    status: AmsTrayImportStatus::Linked,
                    linked_spool_id: Some(link.spool_id.clone()),
                    candidates: Vec::new(),
                    draft: None,
                });
                continue;
            }

            let candidates = spools
                .iter()
                .filter(|spool| spool.material == material)
                .filter(|spool| match &color_hex {
                    Some(color) => &spool.color_hex == color,
                    // Цвет неизвестен: совпадение по цвету не проверяем,
                    // любой катушка того же материала — кандидат.
                    None => true,
                })
                // Кандидатом не может быть катушка, уже привязанная к слоту
                // этого или другого принтера.
                .filter(|spool| !links.iter().any(|link| link.spool_id == spool.id))
                .map(AmsLinkCandidate::from)
                .collect::<Vec<_>>();

            let draft = SpoolInput {
                manufacturer: AMS_DEFAULT_MANUFACTURER.to_owned(),
                name: draft_name(&raw, color_hex.as_deref()),
                material,
                color_hex: color_hex.clone().unwrap_or_else(|| "#000000".to_owned()),
                color_name: None,
                nominal_weight_g: AMS_DEFAULT_NOMINAL_G,
                remaining_weight_g: tray
                    .remaining_percent
                    .map_or(AMS_DEFAULT_NOMINAL_G, |percent| {
                        grams_from_percent(AMS_DEFAULT_NOMINAL_G, percent)
                    }),
                purchase_cost: None,
                note: None,
            };

            plan.push(AmsTrayImport {
                ams_unit: unit.index,
                slot: tray.slot,
                material_raw: Some(raw),
                material,
                color_hex,
                remaining_percent: tray.remaining_percent,
                active: tray.active,
                status: if candidates.is_empty() {
                    AmsTrayImportStatus::New
                } else {
                    AmsTrayImportStatus::MatchesExisting
                },
                linked_spool_id: None,
                candidates,
                draft: Some(draft),
            });
        }
    }
    plan
}

/// Имя черновика: как сообщил принтер, плюс цвет, если он известен.
fn draft_name(raw_material: &str, color_hex: Option<&str>) -> String {
    match color_hex {
        Some(color) => format!("{raw_material} {color}"),
        None => raw_material.to_owned(),
    }
}

/// Проверяет решение пользователя против текущих привязок и склада.
///
/// `spool_exists` — факт наличия катушки `spool_id` на складе. Ошибки:
/// - действие без обязательных данных (`create_new` без карточки,
///   `link_existing` без `spool_id`);
/// - слот уже привязан к другой катушке (повторный импорт = дубликат);
/// - `link_existing` на несуществующую или уже привязанную к другому слоту
///   катушку.
pub fn check_decision(
    decision: &AmsImportDecision,
    links: &[AmsSpoolLink],
    spool_exists: bool,
) -> Result<(), DomainError> {
    fn invalid(field: &'static str, reason: String) -> DomainError {
        DomainError::InvalidAmsLink { field, reason }
    }

    match decision.action {
        AmsImportAction::Skip => return Ok(()),
        AmsImportAction::CreateNew => {
            if decision.spool.is_none() {
                return Err(invalid(
                    "spool",
                    "is required for action `create_new`".to_owned(),
                ));
            }
        }
        AmsImportAction::LinkExisting => {
            let Some(spool_id) = decision.spool_id.as_deref() else {
                return Err(invalid(
                    "spool_id",
                    "is required for action `link_existing`".to_owned(),
                ));
            };
            if !spool_exists {
                return Err(invalid(
                    "spool_id",
                    format!("spool `{spool_id}` does not exist"),
                ));
            }
            if links.iter().any(|link| link.spool_id == spool_id) {
                return Err(invalid(
                    "spool_id",
                    format!("spool `{spool_id}` is already linked to another slot"),
                ));
            }
        }
    }

    if links
        .iter()
        .any(|link| link.ams_unit == decision.ams_unit && link.slot == decision.slot)
    {
        return Err(invalid(
            "slot",
            format!(
                "slot {} of unit {} is already linked",
                decision.slot, decision.ams_unit
            ),
        ));
    }

    Ok(())
}

/// Может ли в трее стоять эта катушка. Неизвестные материал и цвет не спорят.
fn tray_holds(tray: &AmsTray, spool: &Spool) -> bool {
    let material = tray
        .material
        .as_deref()
        .map_or(MaterialType::Other, recognize_material);
    let color = tray.color.as_deref().and_then(normalize_ams_color);
    (material == MaterialType::Other || material == spool.material)
        && color.is_none_or(|color| similar_color(&color, &spool.color_hex))
}

/// Близки ли цвета `#rrggbb`. Оттенок в карточке человек выбирает на глаз,
/// поэтому небольшая разница ещё не означает другую катушку.
fn similar_color(left: &str, right: &str) -> bool {
    const MAX_CHANNEL_DIFF: u8 = 64;
    let channel = |hex: &str, at: usize| {
        hex.get(at..at + 2)
            .and_then(|part| u8::from_str_radix(part, 16).ok())
    };
    [1, 3, 5]
        .into_iter()
        .all(|at| match (channel(left, at), channel(right, at)) {
            (Some(a), Some(b)) => a.abs_diff(b) <= MAX_CHANNEL_DIFF,
            _ => true,
        })
}

/// На сколько процентных пунктов AMS должен показать больше учтённого
/// остатка, чтобы считать катушку в слоте заменённой: RFID-оценка шумит на
/// несколько пунктов, свежая катушка даёт скачок вверх на десятки.
pub const AMS_REPLACED_JUMP_PERCENT: i64 = 10;

/// Привязки, чей слот теперь держит другую катушку того же материала и цвета.
///
/// Остаток привязанной катушки только уменьшается, поэтому новую катушку
/// автоматика не видит, пока её процент не опустится ниже старого остатка, —
/// а затем списывает со старой записи. Резкий рост процента — признак замены.
#[must_use]
pub fn replaced_links<'a>(
    ams: &AmsState,
    links: &'a [AmsSpoolLink],
    spools: &[Spool],
) -> Vec<&'a AmsSpoolLink> {
    links
        .iter()
        .filter(|link| {
            let Some(tray) = ams
                .units
                .iter()
                .find(|unit| unit.index == link.ams_unit)
                .and_then(|unit| unit.trays.iter().find(|t| t.slot == link.slot))
            else {
                return false;
            };
            let (Some(percent), Some(spool)) = (
                tray.remaining_percent,
                spools.iter().find(|spool| spool.id == link.spool_id),
            ) else {
                return false;
            };
            let jump = spool.nominal_weight_g * AMS_REPLACED_JUMP_PERCENT / 100;
            tray_holds(tray, spool)
                && grams_from_percent(spool.nominal_weight_g, percent)
                    > spool.remaining_weight_g + jump
        })
        .collect()
}

/// Обновления остатков привязанных катушек по снимку AMS.
///
/// Возвращает пары `(spool_id, новый остаток в граммах)`. Остаток только
/// уменьшается: автоматика не накручивает пластик, который не учтён
/// человеком. Треи без процента остатка пропускаются, как и треи, где
/// материал или цвет не совпали с привязанной катушкой: её заменили.
#[must_use]
pub fn linked_weight_updates(
    ams: &AmsState,
    links: &[AmsSpoolLink],
    spools: &[Spool],
) -> Vec<(String, i64)> {
    links
        .iter()
        .filter_map(|link| {
            let tray = ams
                .units
                .iter()
                .find(|unit| unit.index == link.ams_unit)
                .and_then(|unit| unit.trays.iter().find(|t| t.slot == link.slot))?;
            let percent = tray.remaining_percent?;
            let spool = spools.iter().find(|spool| spool.id == link.spool_id)?;
            if !tray_holds(tray, spool) {
                return None;
            }
            let target = grams_from_percent(spool.nominal_weight_g, percent);
            if target < spool.remaining_weight_g {
                Some((spool.id.clone(), target))
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::AmsUnit;

    fn tray(slot: u8, material: Option<&str>, color: Option<&str>, percent: Option<u8>) -> AmsTray {
        AmsTray {
            slot,
            material: material.map(str::to_owned),
            color: color.map(str::to_owned),
            remaining_percent: percent,
            active: false,
            uuid: None,
        }
    }

    fn ams(units: Vec<AmsUnit>) -> AmsState {
        AmsState {
            units,
            empty_slots: Vec::new(),
        }
    }

    fn unit(index: u8, trays: Vec<AmsTray>) -> AmsUnit {
        AmsUnit {
            index,
            humidity: None,
            temperature: None,
            trays,
        }
    }

    fn spool(id: &str, material: MaterialType, color_hex: &str, remaining: i64) -> Spool {
        let mut spool = Spool::create(SpoolInput {
            manufacturer: "Bambu Lab".to_owned(),
            name: format!("{id} spool"),
            material,
            color_hex: color_hex.to_owned(),
            color_name: None,
            nominal_weight_g: 1_000,
            remaining_weight_g: remaining,
            purchase_cost: None,
            note: None,
        })
        .expect("spool");
        spool.id = id.to_owned();
        spool
    }

    #[test]
    fn recognize_material_maps_known_and_unknown() {
        assert_eq!(recognize_material("PLA"), MaterialType::Pla);
        assert_eq!(recognize_material("pla-cf"), MaterialType::Pla);
        assert_eq!(recognize_material("PETG HF"), MaterialType::Petg);
        assert_eq!(recognize_material("PA6"), MaterialType::Pa);
        assert_eq!(recognize_material("PVA"), MaterialType::Support);
        assert_eq!(recognize_material("TPC-9000"), MaterialType::Other);
    }

    #[test]
    fn normalize_color_accepts_rgb_and_rgba() {
        assert_eq!(normalize_ams_color("#FF8A00"), Some("#ff8a00".to_owned()));
        assert_eq!(normalize_ams_color("#FF8A00FF"), Some("#ff8a00".to_owned()));
        assert_eq!(normalize_ams_color("ff8a00"), None);
        assert_eq!(normalize_ams_color("#GG0000"), None);
        assert_eq!(normalize_ams_color("#123"), None);
    }

    #[test]
    fn grams_from_percent_rounds_and_clamps() {
        assert_eq!(grams_from_percent(1_000, 100), 1_000);
        assert_eq!(grams_from_percent(1_000, 25), 250);
        assert_eq!(grams_from_percent(333, 50), 167);
        assert_eq!(grams_from_percent(1_000, 200), 1_000);
        assert_eq!(grams_from_percent(1_000, 0), 0);
    }

    #[test]
    fn plan_skips_empty_and_marks_linked() {
        let link = AmsSpoolLink::create("p1", 0, 1, "spool-1");
        let state = ams(vec![unit(
            0,
            vec![
                tray(0, None, None, None),
                tray(1, Some("PLA"), Some("#FF0000"), Some(80)),
                tray(2, Some("PETG"), None, None),
            ],
        )]);

        let plan = plan_ams_import(&state, &[], std::slice::from_ref(&link));
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].status, AmsTrayImportStatus::Empty);
        assert_eq!(plan[1].status, AmsTrayImportStatus::Linked);
        assert_eq!(plan[1].linked_spool_id.as_deref(), Some("spool-1"));
        assert_eq!(plan[2].status, AmsTrayImportStatus::New);
        assert!(plan[2].draft.is_some());
    }

    #[test]
    fn plan_suggests_candidates_and_prefills_draft() {
        let existing = spool("s1", MaterialType::Pla, "#ff0000", 500);
        let state = ams(vec![unit(
            0,
            vec![tray(0, Some("PLA"), Some("#FF0000"), Some(80))],
        )]);

        let plan = plan_ams_import(&state, std::slice::from_ref(&existing), &[]);
        let item = &plan[0];
        assert_eq!(item.status, AmsTrayImportStatus::MatchesExisting);
        assert_eq!(item.candidates.len(), 1);
        assert_eq!(item.candidates[0].spool_id, "s1");

        let draft = item.draft.as_ref().expect("draft");
        assert_eq!(draft.manufacturer, AMS_DEFAULT_MANUFACTURER);
        assert_eq!(draft.material, MaterialType::Pla);
        assert_eq!(draft.nominal_weight_g, AMS_DEFAULT_NOMINAL_G);
        assert_eq!(draft.remaining_weight_g, 800);
        assert_eq!(draft.color_hex, "#ff0000");
    }

    #[test]
    fn plan_does_not_offer_already_linked_spool_as_candidate() {
        let existing = spool("s1", MaterialType::Pla, "#ff0000", 500);
        let other_link = AmsSpoolLink::create("p2", 0, 3, "s1");
        let state = ams(vec![unit(
            0,
            vec![tray(0, Some("PLA"), Some("#FF0000"), None)],
        )]);

        let plan = plan_ams_import(&state, std::slice::from_ref(&existing), &[other_link]);
        assert_eq!(plan[0].status, AmsTrayImportStatus::New);
        assert!(plan[0].candidates.is_empty());
    }

    #[test]
    fn check_decision_rejects_duplicates_and_missing_data() {
        let links = [AmsSpoolLink::create("p1", 0, 0, "s1")];

        // create_new без карточки.
        let decision = AmsImportDecision {
            ams_unit: 0,
            slot: 1,
            action: AmsImportAction::CreateNew,
            spool: None,
            spool_id: None,
            previous_empty: false,
        };
        assert!(check_decision(&decision, &links, false).is_err());

        // link_existing без spool_id.
        let decision = AmsImportDecision {
            ams_unit: 0,
            slot: 1,
            action: AmsImportAction::LinkExisting,
            spool: None,
            spool_id: None,
            previous_empty: false,
        };
        assert!(check_decision(&decision, &links, false).is_err());

        // link_existing на несуществующую катушку.
        let decision = AmsImportDecision {
            ams_unit: 0,
            slot: 1,
            action: AmsImportAction::LinkExisting,
            spool: None,
            spool_id: Some("missing".to_owned()),
            previous_empty: false,
        };
        assert!(check_decision(&decision, &links, false).is_err());

        // link_existing на уже привязанную катушку.
        let decision = AmsImportDecision {
            ams_unit: 0,
            slot: 1,
            action: AmsImportAction::LinkExisting,
            spool: None,
            spool_id: Some("s1".to_owned()),
            previous_empty: false,
        };
        assert!(check_decision(&decision, &links, true).is_err());

        // слот уже привязан — повторный импорт запрещён.
        let decision = AmsImportDecision {
            ams_unit: 0,
            slot: 0,
            action: AmsImportAction::LinkExisting,
            spool: None,
            spool_id: Some("s2".to_owned()),
            previous_empty: false,
        };
        assert!(check_decision(&decision, &links, true).is_err());

        // корректные решения проходят.
        let decision = AmsImportDecision {
            ams_unit: 0,
            slot: 0,
            action: AmsImportAction::Skip,
            spool: None,
            spool_id: None,
            previous_empty: false,
        };
        assert!(check_decision(&decision, &links, true).is_ok());

        let decision = AmsImportDecision {
            ams_unit: 0,
            slot: 1,
            action: AmsImportAction::LinkExisting,
            spool: None,
            spool_id: Some("s2".to_owned()),
            previous_empty: false,
        };
        assert!(check_decision(&decision, &links, true).is_ok());
    }

    #[test]
    fn replaced_spool_does_not_drain_the_linked_one() {
        let red = spool("s1", MaterialType::Pla, "#ff0000", 900);
        let links = [AmsSpoolLink::create("p1", 0, 0, "s1")];
        let updates = |material, color| {
            let state = ams(vec![unit(
                0,
                vec![tray(0, Some(material), color, Some(20))],
            )]);
            linked_weight_updates(&state, &links, std::slice::from_ref(&red))
        };
        assert!(updates("PLA", Some("#0000FF")).is_empty());
        assert!(updates("PETG", Some("#FF0000")).is_empty());
        assert_eq!(
            updates("PLA", Some("#FF0000")),
            vec![("s1".to_owned(), 200)]
        );
    }

    #[test]
    fn slightly_different_card_color_keeps_deducting() {
        let black = spool("s1", MaterialType::Pla, "#1a1a1a", 900);
        let links = [AmsSpoolLink::create("p1", 0, 0, "s1")];
        let state = ams(vec![unit(
            0,
            vec![tray(0, Some("PLA"), Some("#000000"), Some(20))],
        )]);
        assert_eq!(
            linked_weight_updates(&state, &links, &[black]),
            vec![("s1".to_owned(), 200)]
        );
    }

    #[test]
    fn linked_weight_updates_only_decrease() {
        let spool_full = spool("s1", MaterialType::Pla, "#ff0000", 1_000);
        let spool_half = spool("s2", MaterialType::Pla, "#ff0000", 500);
        let links = [
            AmsSpoolLink::create("p1", 0, 0, "s1"),
            AmsSpoolLink::create("p1", 0, 1, "s2"),
        ];
        let state = ams(vec![unit(
            0,
            vec![
                tray(0, Some("PLA"), None, Some(100)),
                tray(1, Some("PLA"), None, Some(40)),
                tray(2, Some("PLA"), None, None),
            ],
        )]);

        let updates = linked_weight_updates(&state, &links, &[spool_full, spool_half]);
        assert_eq!(updates, vec![("s2".to_owned(), 400)]);
    }

    #[test]
    fn replaced_links_detect_jump_up_only() {
        let low = spool("s1", MaterialType::Pla, "#ff0000", 200);
        let near = spool("s2", MaterialType::Pla, "#ff0000", 500);
        let links = [
            AmsSpoolLink::create("p1", 0, 0, "s1"),
            AmsSpoolLink::create("p1", 0, 1, "s2"),
        ];
        let state = ams(vec![unit(
            0,
            vec![
                tray(0, Some("PLA"), None, Some(100)),
                tray(1, Some("PLA"), None, Some(55)),
            ],
        )]);

        let replaced = replaced_links(&state, &links, &[low, near]);
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].spool_id, "s1");
    }

    #[test]
    fn replacement_is_seen_by_rfid_percent_kind_and_empty_slot() {
        let state = |uuid: Option<&str>, material: &str, color: &str, percent| {
            let mut tray = tray(0, Some(material), Some(color), percent);
            tray.uuid = uuid.map(str::to_owned);
            AmsSlotState::observe("p1", 0, &tray)
        };
        let old = state(Some("A1"), "PLA", "#FF0000FF", Some(40));
        // Метка решает, даже если остаток вырос или катушку вынимали.
        let mut removed = old.clone();
        removed.present = false;
        let back = state(Some("A1"), "PLA", "#FF0000FF", Some(90));
        assert!(old.is_same_spool(&back) && removed.is_same_spool(&back));
        assert!(!old.is_same_spool(&state(Some("B2"), "PLA", "#FF0000FF", Some(40))));

        let plain = state(None, "PLA", "#FF0000FF", Some(40));
        assert!(plain.is_same_spool(&state(None, "PLA", "#ff0000", Some(50))));
        assert!(!plain.is_same_spool(&state(None, "PLA", "#FF0000FF", Some(51))));
        assert!(!plain.is_same_spool(&state(None, "PLA-CF", "#FF0000FF", Some(40))));
        assert!(!plain.is_same_spool(&state(None, "PLA", "#00FF00FF", Some(40))));

        let mut empty = plain.clone();
        empty.present = false;
        assert!(!empty.is_same_spool(&plain));
        empty.skipped = true;
        assert!(
            empty.is_same_spool(&plain),
            "«Пропустить» не повторяет вопрос"
        );
    }
}
