//! План печати проекта: детали, пластины и связь с историей печати.
//!
//! История знает файл и пластину, но не детали на ней, поэтому состав
//! пластины задаёт пользователь. Здесь только расчёты: без базы и сети.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::error::DomainError;
use crate::history::{JobResult, PrintJob};
use crate::lab::{ProjectDetails, invalid, text};
use crate::recognize_material;
use crate::spool::{Currency, MaterialType, Money, Spool, now_rfc3339};

const MAX_ROWS: usize = 200;
const MAX_QTY: u32 = 9_999;

/// Деталь, которую нужно напечатать.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlanItem {
    /// Идентификатор внутри проекта.
    pub id: String,
    /// Название.
    pub name: String,
    /// Сколько нужно на один комплект.
    pub qty: u32,
    /// Сколько уже есть помимо печатей из истории.
    pub have: u32,
    /// Файл 3D-модели в папке проекта, пусто — модели нет. `None` присылает
    /// приложение 0.10.0, которое о поле не знает: остаётся прежнее значение.
    pub model: Option<String>,
}

/// Сколько штук одной детали.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ItemCount {
    /// Деталь (`PlanItem::id`).
    pub item: String,
    /// Штук.
    pub qty: u32,
}

/// Пластик на одну печать пластины.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlateFilament {
    /// Материал.
    pub material: Option<String>,
    /// Цвет `#RRGGBB`.
    pub color_hex: Option<String>,
    /// Граммы.
    pub grams: f64,
}

/// Одна печать: файл, номер пластины и что на ней лежит.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlanPlate {
    /// Идентификатор внутри проекта.
    pub id: String,
    /// Файл: путь в папке проекта или просто имя задания.
    pub file: String,
    /// Номер пластины, если он известен.
    pub plate: Option<u32>,
    /// Состав.
    pub items: Vec<ItemCount>,
    /// Катушка для расчёта стоимости, когда принтер её не сообщает.
    pub spool_id: Option<String>,
    /// Время печати, секунды.
    pub seconds: Option<i64>,
    /// Расход на одну печать.
    pub filaments: Vec<PlateFilament>,
    /// Когда добавлена (RFC 3339); ставит ядро.
    pub added_at: String,
}

/// План печати проекта.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrintPlan {
    /// Сколько комплектов собрать.
    pub sets: u32,
    /// Детали.
    pub items: Vec<PlanItem>,
    /// Пластины по порядку печати.
    pub plates: Vec<PlanPlate>,
}

impl Default for PrintPlan {
    fn default() -> Self {
        Self {
            sets: 1,
            items: Vec::new(),
            plates: Vec::new(),
        }
    }
}

fn quantity(value: u32, min: u32) -> Result<u32, DomainError> {
    if (min..=MAX_QTY).contains(&value) {
        Ok(value)
    } else {
        Err(invalid("plan", format!("количество от {min} до {MAX_QTY}")))
    }
}

fn unique<'a>(mut ids: impl Iterator<Item = &'a str>) -> Result<(), DomainError> {
    let mut seen = HashSet::new();
    if ids.all(|id| seen.insert(id)) {
        Ok(())
    } else {
        Err(invalid("plan", "повторяющийся идентификатор".into()))
    }
}

impl PrintPlan {
    /// Проверяет план; `previous` хранит время добавления прежних пластин.
    pub(crate) fn checked(self, previous: &Self) -> Result<Self, DomainError> {
        if self.items.len() > MAX_ROWS || self.plates.len() > MAX_ROWS {
            return Err(invalid("plan", "слишком длинный список".into()));
        }
        let items = self
            .items
            .into_iter()
            .map(|item| {
                let known = previous.items.iter().find(|old| old.id == item.id);
                let model = item
                    .model
                    .or_else(|| known?.model.clone())
                    .unwrap_or_default();
                Ok(PlanItem {
                    model: Some(text("plan", &model, 0, 500)?),
                    id: text("plan", &item.id, 1, 64)?,
                    name: text("plan", &item.name, 0, 200)?,
                    qty: quantity(item.qty, 1)?,
                    have: quantity(item.have, 0)?,
                })
            })
            .collect::<Result<Vec<_>, DomainError>>()?;
        unique(items.iter().map(|item| item.id.as_str()))?;
        let known: HashSet<&str> = items.iter().map(|item| item.id.as_str()).collect();
        let now = now_rfc3339();
        let plates = self
            .plates
            .into_iter()
            .map(|plate| {
                let id = text("plan", &plate.id, 1, 64)?;
                let file = text("plan", &plate.file, 1, 500)?;
                // Другой файл — другая пластина: прежние печати не её.
                let before = previous
                    .plates
                    .iter()
                    .find(|old| old.id == id && old.file == file && old.plate == plate.plate);
                let grams_ok = plate
                    .filaments
                    .iter()
                    .all(|filament| (0.0..=100_000.0).contains(&filament.grams));
                let seconds_ok = plate
                    .seconds
                    .is_none_or(|seconds| (1..=60 * 60 * 24 * 60).contains(&seconds));
                if !grams_ok || !seconds_ok || plate.filaments.len() > 32 {
                    return Err(invalid("plan", "неверный вес или время печати".into()));
                }
                // Деталь удалили — из состава она уходит сама.
                let items = counts(plate.items, |item| known.contains(item))?;
                Ok(PlanPlate {
                    added_at: before.map_or_else(|| now.clone(), |old| old.added_at.clone()),
                    id,
                    file,
                    items,
                    ..plate
                })
            })
            .collect::<Result<Vec<_>, DomainError>>()?;
        unique(plates.iter().map(|plate| plate.id.as_str()))?;
        Ok(Self {
            sets: quantity(self.sets, 1)?,
            items,
            plates,
        })
    }

    /// Чистый план для копии: печати и отметки «есть» остаются у оригинала.
    #[must_use]
    pub fn blank_copy(mut self) -> Self {
        for item in &mut self.items {
            item.have = 0;
        }
        self
    }
}

/// Убирает нули и чужие детали, проверяет количество.
fn counts(
    values: Vec<ItemCount>,
    known: impl Fn(&str) -> bool,
) -> Result<Vec<ItemCount>, DomainError> {
    let mut sum: BTreeMap<String, u32> = BTreeMap::new();
    for value in values {
        if value.qty > 0 && known(&value.item) {
            let entry = sum.entry(value.item).or_default();
            *entry = quantity(entry.saturating_add(value.qty), 1)?;
        }
    }
    Ok(sum
        .into_iter()
        .map(|(item, qty)| ItemCount { item, qty })
        .collect())
}

/// Чья печать.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    /// Относится к проекту.
    Linked,
    /// «Ничья»: так решил пользователь.
    Nobody,
    /// Подходит несколько вариантов, нужен ответ.
    Ask,
}

impl LinkState {
    /// Значение в базе.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Nobody => "nobody",
            Self::Ask => "ask",
        }
    }

    /// Разбор значения из базы.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Linked, Self::Nobody, Self::Ask]
            .into_iter()
            .find(|state| state.as_str() == value)
    }
}

/// Связь печати с проектом.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrintLink {
    /// Запись истории.
    pub job_id: String,
    /// Проект; `None` у «ничьей», спорной и после удаления проекта.
    pub project_id: Option<String>,
    /// Пластина проекта.
    pub plate_id: Option<String>,
    /// Решение.
    pub state: LinkState,
    /// Привязала программа, а не пользователь.
    pub auto: bool,
    /// Состав пластины на момент привязки.
    pub contents: Vec<ItemCount>,
    /// Сколько вышло годных; `None` — пользователь ещё не отвечал.
    pub good: Option<Vec<ItemCount>>,
    /// Когда изменена (RFC 3339).
    pub updated_at: String,
}

impl PrintLink {
    /// Привязка к пластине с её нынешним составом.
    #[must_use]
    pub fn to_plate(job_id: &str, project_id: &str, plate: &PlanPlate, auto: bool) -> Self {
        Self {
            job_id: job_id.to_owned(),
            project_id: Some(project_id.to_owned()),
            plate_id: Some(plate.id.clone()),
            state: LinkState::Linked,
            auto,
            contents: plate.items.clone(),
            good: None,
            updated_at: now_rfc3339(),
        }
    }

    /// Запись без проекта: «ничья» или «спросить».
    #[must_use]
    pub fn without_project(job_id: &str, state: LinkState) -> Self {
        Self {
            job_id: job_id.to_owned(),
            project_id: None,
            plate_id: None,
            state,
            auto: state == LinkState::Ask,
            contents: Vec::new(),
            good: None,
            updated_at: now_rfc3339(),
        }
    }

    /// Записывает ответ «сколько годных»; `None` — считать по результату.
    pub fn answer(
        &mut self,
        good: Option<Vec<ItemCount>>,
        plan: &PrintPlan,
    ) -> Result<(), DomainError> {
        self.good = good
            .map(|good| counts(good, |item| plan.items.iter().any(|known| known.id == item)))
            .transpose()?;
        self.updated_at = now_rfc3339();
        Ok(())
    }

    /// Годные детали: ответ пользователя, иначе — по результату печати.
    #[must_use]
    pub fn good_items(&self, result: JobResult) -> &[ItemCount] {
        match (&self.good, result) {
            (_, JobResult::Running) => &[],
            (Some(good), _) => good,
            (None, JobResult::Finished) => &self.contents,
            (None, _) => &[],
        }
    }

    /// Доля печати, ушедшая в брак.
    fn waste(&self, result: JobResult) -> f64 {
        if result == JobResult::Unknown && self.good.is_none() {
            // Чем кончилась печать, ещё не известно: об этом спрашивают.
            return 0.0;
        }
        let count = |items: &[ItemCount]| items.iter().map(|item| item.qty).sum::<u32>();
        let planned = count(&self.contents);
        if planned == 0 {
            return if result == JobResult::Finished {
                0.0
            } else {
                1.0
            };
        }
        // shortcut: штуки считаются равными по весу, веса деталей в файле нет.
        (1.0 - f64::from(count(self.good_items(result))) / f64::from(planned)).clamp(0.0, 1.0)
    }
}

/// Имя задания без пути и расширений и номер пластины из хвоста `_plate_2`.
#[must_use]
pub fn job_key(name: &str) -> (String, Option<u32>) {
    let mut key = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_lowercase();
    for suffix in [".gcode.3mf", ".3mf", ".gcode"] {
        if let Some(short) = key.strip_suffix(suffix) {
            key = short.trim_end().to_owned();
            break;
        }
    }
    let tail = key
        .rsplit_once("_plate_")
        .and_then(|(name, number)| Some((name.to_owned(), number.parse().ok()?)));
    match tail {
        Some((name, number)) if !name.is_empty() => (name, Some(number)),
        _ => (key, None),
    }
}

/// Пластина, с которой сравнивается печать.
#[derive(Debug, Clone)]
pub struct Target<'a> {
    /// Проект.
    pub project_id: &'a str,
    /// Пластина.
    pub plate: &'a PlanPlate,
    /// Имена заданий, которые пользователь сам привязал к этой пластине.
    pub aliases: Vec<&'a str>,
}

/// Пластины, на которые похожа печать.
///
/// Номер пластины сравнивается, только если он известен с обеих сторон:
/// Klipper его не сообщает никогда.
#[must_use]
pub fn candidates<'a, 't>(job: &PrintJob, targets: &'t [Target<'a>]) -> Vec<&'t Target<'a>> {
    let Some(name) = job.name.as_deref() else {
        return Vec::new();
    };
    let (key, tail) = job_key(name);
    let number = job.plate.or(tail);
    if key.is_empty() {
        return Vec::new();
    }
    targets
        .iter()
        .filter(|target| {
            let (file, tail) = job_key(&target.plate.file);
            let wanted = target.plate.plate.or(tail);
            (file == key || target.aliases.iter().any(|alias| job_key(alias).0 == key))
                && match (wanted, number) {
                    (Some(wanted), Some(number)) => wanted == number,
                    _ => true,
                }
        })
        .collect()
}

/// Печать проекта вместе со связью.
#[derive(Debug, Clone, Serialize)]
pub struct LinkedPrint {
    /// Запись истории.
    pub job: PrintJob,
    /// Связь.
    pub link: PrintLink,
}

/// Готовность детали.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ItemProgress {
    /// Деталь.
    pub id: String,
    /// Нужно на все комплекты.
    pub need: u32,
    /// Готово.
    pub done: u32,
    /// Есть хотя бы на одной пластине.
    pub planned: bool,
}

/// Готовность пластины.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlateProgress {
    /// Пластина.
    pub id: String,
    /// Удачных печатей.
    pub made: u32,
    /// Осталось печатей.
    pub left: u32,
    /// Время одной печати: из файла или среднее по удачным.
    pub seconds: Option<i64>,
    /// Вес одной печати.
    pub grams: Option<f64>,
    /// Прогресс идущей печати, %.
    pub running: Option<u8>,
}

/// Сколько пластика ещё нужно.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MaterialNeed {
    /// Материал; `None` — не распознан.
    pub material: Option<MaterialType>,
    /// Граммы на все оставшиеся печати.
    pub grams: f64,
    /// Граммы на самую тяжёлую из них.
    pub largest: f64,
}

/// Что сделано и что осталось.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Progress {
    /// Детали.
    pub items: Vec<ItemProgress>,
    /// Пластины.
    pub plates: Vec<PlateProgress>,
    /// Осталось печатей.
    pub prints_left: u32,
    /// Осталось времени, секунды; `None` — неизвестно ни для одной печати.
    pub seconds_left: Option<i64>,
    /// Вес или время части печатей неизвестны.
    pub partial: bool,
    /// Нужный пластик.
    pub needs: Vec<MaterialNeed>,
}

fn known_material(raw: Option<&str>) -> Option<MaterialType> {
    raw.map(recognize_material)
        .filter(|material| *material != MaterialType::Other)
}

/// Средние вес по материалам и время удачных печатей пластины.
fn averages(prints: &[&LinkedPrint]) -> (Vec<PlateFilament>, Option<i64>) {
    let finished: Vec<&PrintJob> = prints
        .iter()
        .map(|print| &print.job)
        .filter(|job| job.result == JobResult::Finished)
        .collect();
    let times: Vec<i64> = finished
        .iter()
        .map(|job| job.duration_s)
        .filter(|seconds| *seconds > 0)
        .collect();
    let weighed: Vec<&&PrintJob> = finished
        .iter()
        .filter(|job| {
            !job.filaments.is_empty() && job.filaments.iter().all(|used| used.grams.is_some())
        })
        .collect();
    let mut sums: BTreeMap<Option<String>, f64> = BTreeMap::new();
    for used in weighed.iter().flat_map(|job| &job.filaments) {
        *sums.entry(used.material.clone()).or_default() += used.grams.unwrap_or_default();
    }
    let filaments = sums
        .into_iter()
        .map(|(material, grams)| PlateFilament {
            material,
            color_hex: None,
            grams: grams / weighed.len() as f64,
        })
        .collect();
    let seconds = i64::try_from(times.len())
        .ok()
        .filter(|count| *count > 0)
        .map(|count| times.iter().sum::<i64>() / count);
    (filaments, seconds)
}

/// Считает готовое и оставшееся. `running` — пластина и прогресс идущей печати.
#[must_use]
pub fn progress(plan: &PrintPlan, prints: &[LinkedPrint], running: &[(String, u8)]) -> Progress {
    let mut good: HashMap<&str, u32> = HashMap::new();
    let mut by_plate: HashMap<&str, Vec<&LinkedPrint>> = HashMap::new();
    for print in prints {
        for item in print.link.good_items(print.job.result) {
            let entry = good.entry(&item.item).or_default();
            *entry = entry.saturating_add(item.qty);
        }
        if let Some(plate) = &print.link.plate_id {
            by_plate.entry(plate).or_default().push(print);
        }
    }
    let items: Vec<ItemProgress> = plan
        .items
        .iter()
        .map(|item| ItemProgress {
            id: item.id.clone(),
            need: item.qty.saturating_mul(plan.sets),
            done: item
                .have
                .saturating_add(good.get(item.id.as_str()).copied().unwrap_or_default()),
            planned: plan
                .plates
                .iter()
                .any(|plate| plate.items.iter().any(|on| on.item == item.id)),
        })
        .collect();
    let mut deficit: HashMap<&str, u32> = items
        .iter()
        .map(|item| (item.id.as_str(), item.need.saturating_sub(item.done)))
        .collect();

    let mut result = Progress::default();
    let mut needs: BTreeMap<Option<&'static str>, MaterialNeed> = BTreeMap::new();
    for plate in &plan.plates {
        let own = by_plate
            .get(plate.id.as_str())
            .map_or(&[][..], Vec::as_slice);
        let (mean, mean_seconds) = averages(own);
        let filaments = if plate.filaments.is_empty() {
            mean
        } else {
            plate.filaments.clone()
        };
        let seconds = plate.seconds.or(mean_seconds);
        let left = plate
            .items
            .iter()
            .filter(|on| on.qty > 0)
            .map(|on| {
                let missing = deficit.get(on.item.as_str()).copied().unwrap_or_default();
                missing.div_ceil(on.qty)
            })
            .max()
            .unwrap_or_default();
        for on in &plate.items {
            if let Some(missing) = deficit.get_mut(on.item.as_str()) {
                *missing = missing.saturating_sub(on.qty.saturating_mul(left));
            }
        }
        if left > 0 {
            result.prints_left = result.prints_left.saturating_add(left);
            match seconds {
                Some(seconds) => {
                    let total = seconds.saturating_mul(i64::from(left));
                    result.seconds_left = Some(
                        result
                            .seconds_left
                            .unwrap_or_default()
                            .saturating_add(total),
                    );
                }
                None => result.partial = true,
            }
            result.partial |= filaments.is_empty();
            for filament in &filaments {
                let material = known_material(filament.material.as_deref());
                let need =
                    needs
                        .entry(material.map(MaterialType::as_str))
                        .or_insert(MaterialNeed {
                            material,
                            grams: 0.0,
                            largest: 0.0,
                        });
                need.grams += filament.grams * f64::from(left);
                need.largest = need.largest.max(filament.grams);
            }
        }
        result.plates.push(PlateProgress {
            id: plate.id.clone(),
            made: own
                .iter()
                .filter(|print| !print.link.good_items(print.job.result).is_empty())
                .count()
                .try_into()
                .unwrap_or(u32::MAX),
            left,
            seconds,
            grams: (!filaments.is_empty()).then(|| filaments.iter().map(|f| f.grams).sum()),
            running: running
                .iter()
                .find(|(id, _)| *id == plate.id)
                .map(|(_, percent)| *percent),
        });
    }
    result.needs = needs.into_values().collect();
    result.items = items;
    result
}

/// Нужды другого активного проекта.
#[derive(Debug, Clone)]
pub struct Demand<'a> {
    /// Название проекта.
    pub name: &'a str,
    /// Его катушки.
    pub spool_ids: &'a [String],
    /// Нужный пластик.
    pub needs: &'a [MaterialNeed],
}

/// Хватает ли одного материала.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MaterialCheck {
    /// Материал; `None` — не распознан, ответа нет.
    pub material: Option<MaterialType>,
    /// Нужно, г.
    pub need_g: i64,
    /// Есть на подходящих катушках, г.
    pub have_g: i64,
    /// Не хватает, г.
    pub short_g: i64,
    /// Всего достаточно, но ни на одной катушке нет столько, сколько нужно
    /// на одну печать.
    pub split: bool,
    /// Проекты, с которыми пластика на всех не хватит.
    pub shared_with: Vec<String>,
}

/// Катушки проекта с этим материалом, а если таких нет — все на складе.
fn suitable<'a>(material: MaterialType, chosen: &[String], stock: &'a [Spool]) -> Vec<&'a Spool> {
    let all: Vec<&Spool> = stock
        .iter()
        .filter(|spool| spool.material == material)
        .collect();
    let own: Vec<&Spool> = all
        .iter()
        .copied()
        .filter(|spool| chosen.contains(&spool.id))
        .collect();
    if own.is_empty() { all } else { own }
}

/// Сравнивает нужный пластик со складом. Цвет не учитывается.
#[must_use]
pub fn check_materials(
    needs: &[MaterialNeed],
    chosen: &[String],
    stock: &[Spool],
    others: &[Demand<'_>],
) -> Vec<MaterialCheck> {
    needs
        .iter()
        .map(|need| {
            let need_g = need.grams.ceil() as i64;
            let Some(material) = need.material else {
                return MaterialCheck {
                    material: None,
                    need_g,
                    have_g: 0,
                    short_g: 0,
                    split: false,
                    shared_with: Vec::new(),
                };
            };
            let spools = suitable(material, chosen, stock);
            let have_g: i64 = spools.iter().map(|spool| spool.remaining_weight_g).sum();
            let short_g = (need_g - have_g).max(0);
            let ids: HashSet<&str> = spools.iter().map(|spool| spool.id.as_str()).collect();
            let rivals: Vec<(&str, f64)> = others
                .iter()
                .filter_map(|other| {
                    let wanted = other.needs.iter().find(|n| n.material == need.material)?;
                    suitable(material, other.spool_ids, stock)
                        .iter()
                        .any(|spool| ids.contains(spool.id.as_str()))
                        .then_some((other.name, wanted.grams))
                })
                .collect();
            let together = need.grams + rivals.iter().map(|(_, grams)| grams).sum::<f64>();
            let crowded = short_g == 0 && together.ceil() as i64 > have_g;
            MaterialCheck {
                material: Some(material),
                need_g,
                have_g,
                short_g,
                split: short_g == 0
                    && !spools
                        .iter()
                        .any(|spool| spool.remaining_weight_g as f64 >= need.largest),
                shared_with: if crowded {
                    rivals
                        .into_iter()
                        .map(|(name, _)| name.to_owned())
                        .collect()
                } else {
                    Vec::new()
                },
            }
        })
        .collect()
}

/// Пластик, время и деньги.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// Граммы.
    pub used_g: i64,
    /// Секунды.
    pub seconds: i64,
    /// Стоимость по валютам.
    pub spent: Vec<Money>,
}

/// Настоящий расход проекта: только привязанные печати.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ProjectTotals {
    /// Всего вместе с браком.
    #[serde(flatten)]
    pub all: Usage,
    /// Из них ушло в брак.
    pub waste: Usage,
    /// Остаток на привязанных катушках, г.
    pub remaining_g: i64,
    /// Закончившихся печатей.
    pub prints: usize,
    /// Часть веса или цены неизвестна: суммы меньше настоящих.
    pub partial: bool,
    /// Вес части печатей прикинут по доле прогресса.
    pub estimated: bool,
}

#[derive(Default)]
struct Sum {
    grams: f64,
    seconds: f64,
    money: BTreeMap<&'static str, (Currency, f64)>,
}

impl Sum {
    fn usage(self) -> Usage {
        Usage {
            used_g: self.grams.round() as i64,
            seconds: self.seconds.round() as i64,
            // Округление одно на всю сумму, а не на каждую печать.
            spent: self
                .money
                .into_values()
                .map(|(currency, amount)| Money {
                    amount_minor: amount.round() as i64,
                    currency,
                })
                .collect(),
        }
    }
}

/// Считает расход проекта по его печатям.
#[must_use]
pub fn totals(
    plan: &PrintPlan,
    prints: &[LinkedPrint],
    chosen: &[String],
    stock: &[Spool],
) -> ProjectTotals {
    let spools: HashMap<&str, &Spool> = stock
        .iter()
        .map(|spool| (spool.id.as_str(), spool))
        .collect();
    let (mut all, mut waste) = (Sum::default(), Sum::default());
    let mut totals = ProjectTotals {
        remaining_g: stock
            .iter()
            .filter(|spool| chosen.contains(&spool.id))
            .map(|spool| spool.remaining_weight_g)
            .sum(),
        ..ProjectTotals::default()
    };
    for LinkedPrint { job, link } in prints {
        if job.result == JobResult::Running {
            continue;
        }
        let share = link.waste(job.result);
        totals.prints += 1;
        totals.estimated |= job.estimated;
        totals.partial |= job.filaments.is_empty();
        all.seconds += job.duration_s as f64;
        waste.seconds += job.duration_s as f64 * share;
        // Одна катушка на пластину: при нескольких цветах неясно, чья она.
        let fallback = plan
            .plates
            .iter()
            .find(|plate| Some(&plate.id) == link.plate_id.as_ref())
            .and_then(|plate| plate.spool_id.as_deref())
            .filter(|_| job.filaments.len() == 1);
        for used in &job.filaments {
            let Some(grams) = used.grams else {
                totals.partial = true;
                continue;
            };
            all.grams += grams;
            waste.grams += grams * share;
            let priced = used
                .spool_id
                .as_deref()
                .or(fallback)
                .and_then(|id| spools.get(id))
                .filter(|spool| spool.nominal_weight_g > 0)
                .and_then(|spool| Some((spool.purchase_cost?, spool.nominal_weight_g)));
            let Some((cost, nominal)) = priced else {
                totals.partial = true;
                continue;
            };
            let amount = cost.amount_minor as f64 * grams / nominal as f64;
            for (sum, amount) in [(&mut all, amount), (&mut waste, amount * share)] {
                sum.money
                    .entry(cost.currency.as_str())
                    .or_insert((cost.currency, 0.0))
                    .1 += amount;
            }
        }
    }
    totals.all = all.usage();
    totals.waste = waste.usage();
    totals.waste.spent.retain(|money| money.amount_minor > 0);
    totals
}

/// Чего не хватает из покупного.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MissingPart {
    /// Название.
    pub name: String,
    /// Размер или уточнение.
    pub note: String,
    /// Ссылка на магазин.
    pub url: String,
    /// Сколько докупить.
    pub qty: u32,
}

/// Недостающие покупные детали на все комплекты.
#[must_use]
pub fn missing_parts(details: &ProjectDetails, sets: u32) -> Vec<MissingPart> {
    details
        .parts
        .iter()
        .filter_map(|part| {
            let qty = part
                .qty
                .saturating_mul(sets)
                .saturating_sub(part.owned(sets));
            (qty > 0).then(|| MissingPart {
                name: part.name.clone(),
                note: part.note.clone(),
                url: part.url.clone(),
                qty,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};

    use super::*;
    use crate::history::{JobFilament, JobTracking};
    use crate::spool::SpoolInput;

    fn count(item: &str, qty: u32) -> ItemCount {
        ItemCount {
            item: item.into(),
            qty,
        }
    }

    fn item(id: &str, qty: u32) -> PlanItem {
        PlanItem {
            id: id.into(),
            name: id.into(),
            qty,
            have: 0,
            model: None,
        }
    }

    #[test]
    fn a_client_without_models_keeps_them() {
        let mut before = lamp();
        before.items[0].model = Some("base.stl".into());
        let before = before.checked(&PrintPlan::default()).expect("plan");
        // Приложение 0.10.0 присылает деталь без поля `model`.
        let mut sent = serde_json::to_value(&before).expect("json");
        for item in sent["items"].as_array_mut().expect("items") {
            item.as_object_mut().expect("item").remove("model");
        }
        let sent: PrintPlan = serde_json::from_value(sent).expect("old client");
        let after = sent.checked(&before).expect("plan");
        assert_eq!(after.items[0].model.as_deref(), Some("base.stl"));

        let mut cleared = after.clone();
        cleared.items[0].model = Some(String::new());
        let cleared = cleared.checked(&after).expect("plan");
        assert_eq!(cleared.items[0].model.as_deref(), Some(""));
    }

    fn plate(id: &str, items: Vec<ItemCount>, grams: f64) -> PlanPlate {
        PlanPlate {
            id: id.into(),
            file: format!("{id}.gcode.3mf"),
            plate: Some(1),
            items,
            seconds: Some(600),
            filaments: vec![PlateFilament {
                material: Some("PETG".into()),
                color_hex: None,
                grams,
            }],
            ..PlanPlate::default()
        }
    }

    fn lamp() -> PrintPlan {
        PrintPlan {
            sets: 1,
            items: vec![item("base", 1), item("clip", 8)],
            plates: vec![
                plate("base", vec![count("base", 1)], 100.0),
                plate("clips", vec![count("clip", 4)], 40.0),
            ],
        }
    }

    fn job(id: &str, name: &str, result: JobResult, grams: f64, spool: Option<&str>) -> PrintJob {
        let started_at = Utc::now() - Duration::hours(1);
        PrintJob {
            id: id.into(),
            printer_id: None,
            printer_name: "P1S".into(),
            import_key: None,
            name: Some(name.into()),
            plate: Some(1),
            result,
            started_at,
            finished_at: Some(started_at + Duration::minutes(10)),
            duration_s: 600,
            progress: 100,
            filament_source: None,
            estimated: false,
            filaments: vec![JobFilament {
                spool_id: spool.map(str::to_owned),
                material: Some("PETG".into()),
                grams: Some(grams),
                ..JobFilament::default()
            }],
            tracking: JobTracking::default(),
        }
    }

    fn linked(plan: &PrintPlan, plate: usize, job: PrintJob) -> LinkedPrint {
        LinkedPrint {
            link: PrintLink::to_plate(&job.id, "p", &plan.plates[plate], true),
            job,
        }
    }

    fn spool(id: &str, remaining: i64, cost: Option<i64>) -> Spool {
        let mut spool = Spool::create(SpoolInput {
            manufacturer: "eSun".into(),
            name: "PETG".into(),
            material: MaterialType::Petg,
            color_hex: "#ffffff".into(),
            color_name: None,
            nominal_weight_g: 1_000,
            remaining_weight_g: remaining,
            purchase_cost: cost.map(|amount_minor| Money {
                amount_minor,
                currency: Currency::Rub,
            }),
            note: None,
        })
        .expect("spool");
        spool.id = id.into();
        spool
    }

    #[test]
    fn defective_piece_returns_to_the_queue() {
        let plan = lamp();
        let mut prints = vec![
            linked(&plan, 0, job("1", "base", JobResult::Finished, 100.0, None)),
            linked(&plan, 1, job("2", "clips", JobResult::Finished, 40.0, None)),
        ];
        let now = progress(&plan, &prints, &[]);
        assert_eq!((now.items[0].done, now.items[1].done), (1, 4));
        assert_eq!((now.prints_left, now.seconds_left), (1, Some(600)));
        assert_eq!(now.needs[0].grams, 40.0);

        prints.push(linked(
            &plan,
            1,
            job("3", "clips", JobResult::Finished, 40.0, None),
        ));
        assert_eq!(progress(&plan, &prints, &[]).prints_left, 0);
        prints[2]
            .link
            .answer(Some(vec![count("clip", 3)]), &plan)
            .expect("good");
        let now = progress(&plan, &prints, &[]);
        assert_eq!((now.items[1].done, now.prints_left), (7, 1));
    }

    #[test]
    fn failed_and_unknown_prints_give_nothing_until_answered() {
        let plan = lamp();
        for result in [JobResult::Failed, JobResult::Cancelled, JobResult::Unknown] {
            let mut print = linked(&plan, 1, job("1", "clips", result, 40.0, None));
            assert_eq!(progress(&plan, &[print.clone()], &[]).items[1].done, 0);
            print
                .link
                .answer(Some(vec![count("clip", 2)]), &plan)
                .expect("good");
            assert_eq!(progress(&plan, &[print], &[]).items[1].done, 2);
        }
        let running = linked(&plan, 1, job("1", "clips", JobResult::Running, 1.0, None));
        let now = progress(&plan, &[running], &[("clips".into(), 40)]);
        assert_eq!((now.items[1].done, now.plates[1].running), (0, Some(40)));
    }

    #[test]
    fn sets_and_shared_plates_are_covered_in_order() {
        let mut plan = lamp();
        plan.sets = 3;
        // Клипсы лежат и рядом с основанием: их печатей нужно меньше.
        plan.plates[0].items.push(count("clip", 4));
        plan.items.push(item("knob", 1));
        let now = progress(&plan, &[], &[]);
        assert_eq!(
            now.plates[0].left, 6,
            "24 клипсы по 4 закрывает первая пластина"
        );
        assert_eq!(now.plates[1].left, 0);
        assert!(!now.items[2].planned, "ручки нет ни на одной пластине");
    }

    #[test]
    fn missing_estimates_come_from_history_or_stay_unknown() {
        let mut plan = lamp();
        plan.plates[1].seconds = None;
        plan.plates[1].filaments.clear();
        let now = progress(&plan, &[], &[]);
        assert!(now.partial && now.plates[1].grams.is_none());
        let print = linked(&plan, 1, job("1", "clips", JobResult::Finished, 38.0, None));
        let now = progress(&plan, &[print], &[]);
        assert_eq!(now.plates[1].grams, Some(38.0));
        assert_eq!(now.plates[1].seconds, Some(600));
        assert!(!now.partial);
    }

    #[test]
    fn names_are_compared_without_path_and_extension() {
        assert_eq!(job_key("prints/Лампа.GCODE.3mf"), ("лампа".into(), None));
        assert_eq!(
            job_key("C:\\x\\clips_plate_2.gcode"),
            ("clips".into(), Some(2))
        );
        assert_eq!(job_key("_plate_2"), ("_plate_2".into(), None));
        let plan = lamp();
        let mut second = plan.plates[1].clone();
        second.plate = Some(2);
        let target = |plate| Target {
            project_id: "p",
            plate,
            aliases: Vec::new(),
        };
        let targets = [target(&plan.plates[1]), target(&second)];
        let mut print = job("1", "Clips", JobResult::Finished, 1.0, None);
        assert_eq!(candidates(&print, &targets).len(), 1);
        print.plate = None;
        assert_eq!(candidates(&print, &targets).len(), 2, "номер неизвестен");
        print.name = Some("untitled".into());
        assert!(candidates(&print, &targets).is_empty());
        let mut known = targets.to_vec();
        known[0].aliases.push("Untitled.3mf");
        assert_eq!(candidates(&print, &known).len(), 1, "имя привязали вручную");
    }

    #[test]
    fn money_follows_prints_and_unknown_is_never_zero() {
        let mut plan = lamp();
        let stock = [spool("s", 500, Some(200_000)), spool("free", 100, None)];
        let mut half = linked(
            &plan,
            1,
            job("2", "clips", JobResult::Finished, 40.0, Some("s")),
        );
        half.link
            .answer(Some(vec![count("clip", 2)]), &plan)
            .expect("good");
        let prints = vec![
            linked(
                &plan,
                0,
                job("1", "base", JobResult::Finished, 100.0, Some("s")),
            ),
            half,
        ];
        let sum = totals(&plan, &prints, &["s".into()], &stock);
        assert_eq!((sum.all.used_g, sum.waste.used_g), (140, 20));
        assert_eq!(sum.all.spent[0].amount_minor, 28_000);
        assert_eq!(sum.waste.spent[0].amount_minor, 4_000);
        assert_eq!((sum.remaining_g, sum.partial), (500, false));

        // Klipper катушку не сообщает: без подсказки цена неизвестна.
        let print = vec![linked(
            &plan,
            0,
            job("1", "base", JobResult::Finished, 100.0, None),
        )];
        let sum = totals(&plan, &print, &[], &stock);
        assert!(sum.partial && sum.all.spent.is_empty());
        plan.plates[0].spool_id = Some("s".into());
        let sum = totals(&plan, &print, &[], &stock);
        assert_eq!(
            (sum.all.spent[0].amount_minor, sum.partial),
            (20_000, false)
        );
        plan.plates[0].spool_id = Some("free".into());
        assert!(
            totals(&plan, &print, &[], &stock).partial,
            "у катушки нет цены"
        );
    }

    #[test]
    fn materials_warn_about_shortage_split_and_rivals() {
        let need = |grams, largest| MaterialNeed {
            material: Some(MaterialType::Petg),
            grams,
            largest,
        };
        let stock = [spool("a", 60, None), spool("b", 70, None)];
        let check = |needs: &[MaterialNeed], chosen: &[String], others: &[Demand<'_>]| {
            check_materials(needs, chosen, &stock, others).remove(0)
        };
        assert_eq!(check(&[need(150.0, 50.0)], &[], &[]).short_g, 20);
        assert_eq!(check(&[need(80.0, 50.0)], &["a".into()], &[]).short_g, 20);
        assert!(check(&[need(100.0, 100.0)], &[], &[]).split);
        let other = [need(90.0, 50.0)];
        let rival = Demand {
            name: "Полка",
            spool_ids: &[],
            needs: &other,
        };
        let crowded = check(&[need(60.0, 50.0)], &[], &[rival]);
        assert_eq!(
            (crowded.short_g, crowded.shared_with.as_slice()),
            (0, &["Полка".to_owned()][..])
        );
    }

    #[test]
    fn plan_is_checked_and_plate_date_is_kept() {
        let saved = lamp().checked(&PrintPlan::default()).expect("valid");
        assert!(!saved.plates[0].added_at.is_empty());
        let mut old = saved.clone();
        old.plates[0].added_at = "2026-01-01T00:00:00Z".into();
        let mut next = saved.clone();
        next.items.remove(0);
        let again = next.checked(&old).expect("valid");
        assert_eq!(again.plates[0].added_at, "2026-01-01T00:00:00Z");
        assert!(
            again.plates[0].items.is_empty(),
            "удалённая деталь ушла из состава"
        );

        let mut twice = saved.clone();
        twice.items.push(saved.items[0].clone());
        assert!(twice.checked(&saved).is_err());
        let mut zero = saved.clone();
        zero.sets = 0;
        assert!(zero.checked(&saved).is_err());
        let mut heavy = saved.clone();
        heavy.plates[0].filaments[0].grams = f64::NAN;
        assert!(heavy.checked(&saved).is_err());
    }
}
