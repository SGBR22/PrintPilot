//! Склад физических катушек филамента.
//!
//! Модуль описывает одну физическую катушку: производителя, материал, цвет,
//! номинальную массу пластика (без тары) и текущий остаток. Здесь же живёт
//! вся валидация: слой хранения и API получают уже проверенные значения.
//!
//! Номинальная масса относится только к пластику. Масса пустой катушки в
//! расчётах не участвует, поэтому «номинал 1000 г» означает 1000 г полимера.

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Минимальная номинальная масса катушки, г.
pub const NOMINAL_MIN_G: i64 = 50;
/// Максимальная номинальная масса катушки, г.
pub const NOMINAL_MAX_G: i64 = 20_000;
/// Максимальная стоимость приобретения в минорных единицах валюты.
pub const COST_MAX_MINOR: i64 = 100_000_000;
/// Ограничение длины производителя, символов.
pub const MANUFACTURER_MAX_CHARS: usize = 80;
/// Ограничение длины наименования, символов.
pub const NAME_MAX_CHARS: usize = 120;
/// Ограничение длины названия цвета, символов.
pub const COLOR_NAME_MAX_CHARS: usize = 40;
/// Ограничение длины примечания, символов.
pub const NOTE_MAX_CHARS: usize = 500;

/// Тип материала катушки.
///
/// Список закрытый: интерфейс показывает для каждого типа понятную подпись,
/// а данные на складе нельзя развести опечатками вроде `PLA+` и `pla plus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MaterialType {
    /// Полилактид.
    Pla,
    /// Полиэтилентерефталат-гликоль.
    Petg,
    /// Акрилонитрилбутадиенстирол.
    Abs,
    /// Акрилонитрил-стирол-акрилат.
    Asa,
    /// Термополиуретан.
    Tpu,
    /// Полиамид (нейлон).
    Pa,
    /// Поликарбонат.
    Pc,
    /// Ударопрочный полистирол.
    Hips,
    /// Поддерживающий материал.
    Support,
    /// Прочее.
    Other,
}

impl MaterialType {
    /// Все типы в стабильном порядке (для фильтров интерфейса).
    pub const ALL: [Self; 10] = [
        Self::Pla,
        Self::Petg,
        Self::Abs,
        Self::Asa,
        Self::Tpu,
        Self::Pa,
        Self::Pc,
        Self::Hips,
        Self::Support,
        Self::Other,
    ];

    /// Строковое представление для хранения и передачи по API.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pla => "pla",
            Self::Petg => "petg",
            Self::Abs => "abs",
            Self::Asa => "asa",
            Self::Tpu => "tpu",
            Self::Pa => "pa",
            Self::Pc => "pc",
            Self::Hips => "hips",
            Self::Support => "support",
            Self::Other => "other",
        }
    }

    /// Разбор значения; `None` означает, что значение недопустимо.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pla" => Some(Self::Pla),
            "petg" => Some(Self::Petg),
            "abs" => Some(Self::Abs),
            "asa" => Some(Self::Asa),
            "tpu" => Some(Self::Tpu),
            "pa" => Some(Self::Pa),
            "pc" => Some(Self::Pc),
            "hips" => Some(Self::Hips),
            "support" => Some(Self::Support),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// Валюта стоимости приобретения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Currency {
    /// Российский рубль.
    Rub,
    /// Доллар США.
    Usd,
    /// Евро.
    Eur,
}

impl Currency {
    /// Все валюты в стабильном порядке.
    pub const ALL: [Self; 3] = [Self::Rub, Self::Usd, Self::Eur];

    /// Строковое представление для хранения и передачи по API.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rub => "rub",
            Self::Usd => "usd",
            Self::Eur => "eur",
        }
    }

    /// Разбор значения; `None` означает, что значение недопустимо.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "rub" => Some(Self::Rub),
            "usd" => Some(Self::Usd),
            "eur" => Some(Self::Eur),
            _ => None,
        }
    }
}

/// Стоимость приобретения.
///
/// Сумма хранится в минорных единицах (копейки, центы), чтобы цена не
/// «плыла» из-за двоичной арифметики с плавающей точкой.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Money {
    /// Сумма в минорных единицах валюты.
    pub amount_minor: i64,
    /// Валюта суммы.
    pub currency: Currency,
}

impl Money {
    /// Создаёт стоимость с проверкой диапазона.
    pub fn new(amount_minor: i64, currency: Currency) -> Result<Self, DomainError> {
        if !(0..=COST_MAX_MINOR).contains(&amount_minor) {
            return Err(invalid(
                "purchase_cost",
                format!("amount must be between 0 and {COST_MAX_MINOR}"),
            ));
        }
        Ok(Self {
            amount_minor,
            currency,
        })
    }

    /// Сумма в основных единицах валюты (для отображения).
    #[must_use]
    pub fn amount(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let amount = self.amount_minor as f64 / 100.0;
        amount
    }
}

/// Катушка, уже сохранённая на складе.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Spool {
    /// Уникальный идентификатор физической катушки (UUID v4).
    pub id: String,
    /// Производитель.
    pub manufacturer: String,
    /// Наименование (линейка или артикул).
    pub name: String,
    /// Тип материала.
    pub material: MaterialType,
    /// Цвет в нормализованном виде `#rrggbb`.
    pub color_hex: String,
    /// Название цвета, если пользователь его указал.
    pub color_name: Option<String>,
    /// Номинальная масса пластика, г (без тары).
    pub nominal_weight_g: i64,
    /// Текущий остаток пластика, г.
    pub remaining_weight_g: i64,
    /// Стоимость приобретения, если указана.
    pub purchase_cost: Option<Money>,
    /// Примечание, если указано.
    pub note: Option<String>,
    /// Момент добавления на склад (RFC 3339).
    pub added_at: String,
    /// Момент последнего изменения (RFC 3339).
    pub updated_at: String,
}

impl Spool {
    /// Создаёт новую катушку из проверенного ввода.
    pub fn create(input: SpoolInput) -> Result<Self, DomainError> {
        let input = input.validate()?;
        let now = now_rfc3339();
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            manufacturer: input.manufacturer,
            name: input.name,
            material: input.material,
            color_hex: input.color_hex,
            color_name: input.color_name,
            nominal_weight_g: input.nominal_weight_g,
            remaining_weight_g: input.remaining_weight_g,
            purchase_cost: input.purchase_cost,
            note: input.note,
            added_at: now.clone(),
            updated_at: now,
        })
    }

    /// Применяет новое содержимое, сохраняя идентификатор и дату добавления.
    pub fn with_input(&self, input: SpoolInput) -> Result<Self, DomainError> {
        let input = input.validate()?;
        Ok(Self {
            id: self.id.clone(),
            manufacturer: input.manufacturer,
            name: input.name,
            material: input.material,
            color_hex: input.color_hex,
            color_name: input.color_name,
            nominal_weight_g: input.nominal_weight_g,
            remaining_weight_g: input.remaining_weight_g,
            purchase_cost: input.purchase_cost,
            note: input.note,
            added_at: self.added_at.clone(),
            updated_at: now_rfc3339(),
        })
    }

    /// Остаток в процентах от номинальной массы пластика.
    ///
    /// Результат округлён до десятых и ограничен диапазоном 0…100.
    #[must_use]
    pub fn remaining_percent(&self) -> f64 {
        percent_of(self.remaining_weight_g, self.nominal_weight_g)
    }

    /// Свободный остаток в граммах (номинал минус остаток).
    #[must_use]
    pub fn consumed_weight_g(&self) -> i64 {
        (self.nominal_weight_g - self.remaining_weight_g).max(0)
    }
}

/// Данные, которые пользователь вводит и меняет у катушки.
///
/// Один и тот же набор используется и при создании, и при редактировании:
/// форма всегда отправляет документ целиком, поэтому «пустое значение» не
/// приходится отличать от «поле не передано».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpoolInput {
    /// Производитель.
    pub manufacturer: String,
    /// Наименование.
    pub name: String,
    /// Тип материала.
    pub material: MaterialType,
    /// Цвет в формате `#rrggbb`.
    pub color_hex: String,
    /// Название цвета (необязательно).
    #[serde(default)]
    pub color_name: Option<String>,
    /// Номинальная масса пластика, г.
    pub nominal_weight_g: i64,
    /// Текущий остаток пластика, г.
    pub remaining_weight_g: i64,
    /// Стоимость приобретения и валюта (необязательно).
    #[serde(default)]
    pub purchase_cost: Option<Money>,
    /// Примечание (необязательно).
    #[serde(default)]
    pub note: Option<String>,
}

impl SpoolInput {
    /// Нормализует и проверяет ввод.
    ///
    /// Нормализация: обрезка пробелов, нижний регистр цвета, пустые
    /// необязательные строки превращаются в `None`.
    pub fn validate(self) -> Result<Self, DomainError> {
        let manufacturer = self.manufacturer.trim();
        if manufacturer.is_empty() {
            return Err(invalid("manufacturer", "must not be empty".to_owned()));
        }
        if manufacturer.chars().count() > MANUFACTURER_MAX_CHARS {
            return Err(invalid(
                "manufacturer",
                format!("must be at most {MANUFACTURER_MAX_CHARS} characters"),
            ));
        }

        let name = self.name.trim();
        if name.is_empty() {
            return Err(invalid("name", "must not be empty".to_owned()));
        }
        if name.chars().count() > NAME_MAX_CHARS {
            return Err(invalid(
                "name",
                format!("must be at most {NAME_MAX_CHARS} characters"),
            ));
        }

        let color_hex = normalize_color_hex(&self.color_hex)?;

        let color_name = normalize_optional(self.color_name, COLOR_NAME_MAX_CHARS, "color_name")?;
        let note = normalize_optional(self.note, NOTE_MAX_CHARS, "note")?;

        if !(NOMINAL_MIN_G..=NOMINAL_MAX_G).contains(&self.nominal_weight_g) {
            return Err(invalid(
                "nominal_weight_g",
                format!("must be between {NOMINAL_MIN_G} and {NOMINAL_MAX_G} grams"),
            ));
        }
        if self.remaining_weight_g < 0 {
            return Err(invalid(
                "remaining_weight_g",
                "must not be negative".to_owned(),
            ));
        }
        if self.remaining_weight_g > self.nominal_weight_g {
            return Err(invalid(
                "remaining_weight_g",
                "must not exceed the nominal weight".to_owned(),
            ));
        }

        Ok(Self {
            manufacturer: manufacturer.to_owned(),
            name: name.to_owned(),
            material: self.material,
            color_hex,
            color_name,
            nominal_weight_g: self.nominal_weight_g,
            remaining_weight_g: self.remaining_weight_g,
            purchase_cost: self.purchase_cost,
            note,
        })
    }
}

/// Остаток в процентах от номинала: округление до десятых, диапазон 0…100.
#[must_use]
pub fn percent_of(remaining_weight_g: i64, nominal_weight_g: i64) -> f64 {
    if nominal_weight_g <= 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let ratio = (remaining_weight_g.max(0) as f64 / nominal_weight_g as f64) * 100.0;
    let clamped = ratio.clamp(0.0, 100.0);
    (clamped * 10.0).round() / 10.0
}

/// Приводит цвет к виду `#rrggbb` и проверяет формат.
pub fn normalize_color_hex(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    let mut chars = trimmed.chars();
    let valid = trimmed.len() == 7
        && chars.next() == Some('#')
        && chars.all(|character| character.is_ascii_hexdigit());
    if !valid {
        return Err(invalid(
            "color_hex",
            "expected a color in #rrggbb format".to_owned(),
        ));
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn normalize_optional(
    value: Option<String>,
    max_chars: usize,
    field: &'static str,
) -> Result<Option<String>, DomainError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars {
        return Err(invalid(
            field,
            format!("must be at most {max_chars} characters"),
        ));
    }
    Ok(Some(trimmed.to_owned()))
}

pub(crate) fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn invalid(field: &'static str, reason: String) -> DomainError {
    DomainError::InvalidSpool { field, reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> SpoolInput {
        SpoolInput {
            manufacturer: "  Bambu Lab ".to_owned(),
            name: "PLA Basic".to_owned(),
            material: MaterialType::Pla,
            color_hex: "#FF8A00".to_owned(),
            color_name: Some("  Orange ".to_owned()),
            nominal_weight_g: 1000,
            remaining_weight_g: 740,
            purchase_cost: Some(Money::new(2_490, Currency::Rub).expect("cost")),
            note: Some("  ".to_owned()),
        }
    }

    #[test]
    fn creates_spool_with_normalized_values() {
        let spool = Spool::create(input()).expect("valid input");
        assert_eq!(spool.manufacturer, "Bambu Lab");
        assert_eq!(spool.color_hex, "#ff8a00");
        assert_eq!(spool.color_name.as_deref(), Some("Orange"));
        assert_eq!(spool.note, None, "пустое примечание не сохраняется");
        assert_eq!(spool.id.len(), 36, "UUID v4 в каноническом виде");
        assert!(spool.added_at.ends_with('Z'));
        assert_eq!(spool.added_at, spool.updated_at);
    }

    #[test]
    fn every_spool_gets_its_own_id() {
        let first = Spool::create(input()).expect("first");
        let second = Spool::create(input()).expect("second");
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn percent_is_rounded_to_tenths() {
        let mut spool = Spool::create(input()).expect("spool");
        spool.remaining_weight_g = 1000;
        assert_eq!(spool.remaining_percent(), 100.0);
        spool.remaining_weight_g = 0;
        assert_eq!(spool.remaining_percent(), 0.0);
        spool.remaining_weight_g = 1;
        assert_eq!(spool.remaining_percent(), 0.1);
        spool.remaining_weight_g = 333;
        assert_eq!(spool.remaining_percent(), 33.3);
        spool.remaining_weight_g = 666;
        assert_eq!(spool.remaining_percent(), 66.6);
    }

    #[test]
    fn percent_of_handles_degenerate_nominal() {
        assert_eq!(percent_of(500, 0), 0.0);
        assert_eq!(percent_of(-10, 1000), 0.0);
        assert_eq!(percent_of(2000, 1000), 100.0);
    }

    #[test]
    fn update_keeps_id_and_added_at() {
        let spool = Spool::create(input()).expect("spool");
        let mut changed = input();
        changed.remaining_weight_g = 120;
        let updated = spool.clone().with_input(changed).expect("updated");
        assert_eq!(updated.id, spool.id);
        assert_eq!(updated.added_at, spool.added_at);
        assert_eq!(updated.remaining_weight_g, 120);
        assert_eq!(updated.remaining_percent(), 12.0);
    }

    #[test]
    fn rejects_empty_manufacturer() {
        let mut draft = input();
        draft.manufacturer = "   ".to_owned();
        let error = Spool::create(draft).expect_err("must reject");
        assert_eq!(error.code(), "validation_error");
        assert!(error.to_string().contains("manufacturer"));
    }

    #[test]
    fn rejects_remaining_above_nominal() {
        let mut draft = input();
        draft.remaining_weight_g = 1_001;
        let error = Spool::create(draft).expect_err("must reject");
        assert!(error.to_string().contains("remaining_weight_g"));
    }

    #[test]
    fn rejects_negative_remaining_and_tiny_nominal() {
        let mut negative = input();
        negative.remaining_weight_g = -1;
        assert!(Spool::create(negative).is_err());

        let mut tiny = input();
        tiny.nominal_weight_g = 10;
        tiny.remaining_weight_g = 10;
        assert!(Spool::create(tiny).is_err());
    }

    #[test]
    fn rejects_bad_colors() {
        for color in ["red", "#fff", "#gggggg", "ff8a00", "#ff8a000"] {
            let mut draft = input();
            draft.color_hex = color.to_owned();
            assert!(
                Spool::create(draft).is_err(),
                "цвет {color} должен быть отвергнут"
            );
        }
    }

    #[test]
    fn rejects_too_long_note() {
        let mut draft = input();
        draft.note = Some("x".repeat(NOTE_MAX_CHARS + 1));
        let error = Spool::create(draft).expect_err("must reject");
        assert!(error.to_string().contains("note"));
    }

    #[test]
    fn rejects_out_of_range_cost() {
        assert!(Money::new(-1, Currency::Rub).is_err());
        assert!(Money::new(COST_MAX_MINOR + 1, Currency::Eur).is_err());
        assert!(Money::new(COST_MAX_MINOR, Currency::Usd).is_ok());
    }

    #[test]
    fn material_round_trips_through_string() {
        for material in MaterialType::ALL {
            assert_eq!(MaterialType::parse(material.as_str()), Some(material));
        }
        assert_eq!(MaterialType::parse("pla+"), None);
    }

    #[test]
    fn currency_round_trips_through_string() {
        for currency in Currency::ALL {
            assert_eq!(Currency::parse(currency.as_str()), Some(currency));
        }
        assert_eq!(Currency::parse("gbp"), None);
    }

    #[test]
    fn input_rejects_unknown_field() {
        let error = serde_json::from_str::<SpoolInput>(
            r##"{"manufacturer":"a","name":"b","material":"pla","color_hex":"#000000",
                "nominal_weight_g":1000,"remaining_weight_g":1000,"weight":10}"##,
        )
        .expect_err("unknown field must fail");
        assert!(error.to_string().contains("weight"));
    }

    #[test]
    fn cost_is_optional_but_requires_currency() {
        let parsed = serde_json::from_str::<SpoolInput>(
            r##"{"manufacturer":"a","name":"b","material":"pla","color_hex":"#000000",
                "nominal_weight_g":1000,"remaining_weight_g":1000,"purchase_cost":null}"##,
        )
        .expect("null cost is allowed");
        assert_eq!(parsed.purchase_cost, None);

        assert!(
            serde_json::from_str::<SpoolInput>(
                r##"{"manufacturer":"a","name":"b","material":"pla","color_hex":"#000000",
                    "nominal_weight_g":1000,"remaining_weight_g":1000,
                    "purchase_cost":{"amount_minor":100}}"##,
            )
            .is_err()
        );
    }

    #[test]
    fn money_reports_major_units() {
        let money = Money::new(12_345, Currency::Rub).expect("money");
        assert!((money.amount() - 123.45).abs() < f64::EPSILON);
    }

    #[test]
    fn consumed_weight_is_never_negative() {
        let mut spool = Spool::create(input()).expect("spool");
        assert_eq!(spool.consumed_weight_g(), 260);
        spool.remaining_weight_g = 1000;
        assert_eq!(spool.consumed_weight_g(), 0);
    }
}
