//! Пользовательские настройки приложения.
//!
//! Настройки хранятся построчно (`ключ` → JSON-значение), а этот модуль
//! отвечает за их типизацию: единственное место, где ключи, значения по
//! умолчанию и валидация описаны явно. Хранилище и API работают только через
//! `Settings` / `SettingsPatch`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::DomainError;

/// Ключ настройки оформления.
pub const KEY_THEME: &str = "theme";
/// Ключ настройки языка интерфейса.
pub const KEY_LOCALE: &str = "locale";
/// Ключ состояния свёрнутости боковой навигации.
pub const KEY_SIDEBAR_COLLAPSED: &str = "sidebar_collapsed";
/// Ключ режима уменьшенной анимации.
pub const KEY_REDUCE_MOTION: &str = "reduce_motion";
/// Ключ диагностической телеметрии (по умолчанию выключена).
pub const KEY_TELEMETRY_ENABLED: &str = "telemetry_enabled";
/// Ключ автоматической проверки обновлений при запуске.
pub const KEY_AUTO_UPDATE_CHECK: &str = "auto_update_check";

/// Ключ палитры оформления.
pub const KEY_PALETTE: &str = "palette";
/// Ключ версии, для которой уже показано окно «Что нового».
pub const KEY_WHATS_NEW_SEEN: &str = "whats_new_seen";
/// Ключ пользовательских пресетов прогрева.
pub const KEY_HEAT_PRESETS: &str = "heat_presets";
/// Ключ тонкой настройки тем: отличия от стандартного вида по каждой палитре.
pub const KEY_THEME_EFFECTS: &str = "theme_effects";
/// Ключ поведения при закрытии окна, пока включён доступ с телефона.
pub const KEY_CLOSE_ACTION: &str = "close_action";

/// Все известные ключи настроек в стабильном порядке.
pub const ALL_KEYS: [&str; 11] = [
    KEY_THEME,
    KEY_PALETTE,
    KEY_LOCALE,
    KEY_SIDEBAR_COLLAPSED,
    KEY_REDUCE_MOTION,
    KEY_TELEMETRY_ENABLED,
    KEY_AUTO_UPDATE_CHECK,
    KEY_WHATS_NEW_SEEN,
    KEY_HEAT_PRESETS,
    KEY_THEME_EFFECTS,
    KEY_CLOSE_ACTION,
];

/// Пресет прогрева: материал и температуры, °C.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatPreset {
    pub material: String,
    pub nozzle: u16,
    pub bed: u16,
}

/// Не больше пресетов, чем помещается в виджет.
pub const HEAT_PRESETS_MAX: usize = 16;
/// Верхние границы, общие для всех моделей; при отправке значения ещё
/// ограничиваются лимитами конкретного принтера.
pub const HEAT_PRESET_NOZZLE_MAX: u16 = 350;
pub const HEAT_PRESET_BED_MAX: u16 = 130;

/// Пресеты пользователя; пустой список — стандартные пресеты интерфейса.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<HeatPreset>", into = "Vec<HeatPreset>")]
pub struct HeatPresets(Vec<HeatPreset>);

impl HeatPresets {
    #[must_use]
    pub fn as_slice(&self) -> &[HeatPreset] {
        &self.0
    }
}

impl TryFrom<Vec<HeatPreset>> for HeatPresets {
    type Error = String;

    fn try_from(presets: Vec<HeatPreset>) -> Result<Self, Self::Error> {
        if presets.len() > HEAT_PRESETS_MAX {
            return Err(format!("не больше {HEAT_PRESETS_MAX} пресетов"));
        }
        let mut clean = Vec::with_capacity(presets.len());
        for preset in presets {
            let material = preset.material.trim().to_owned();
            if material.is_empty() || material.chars().count() > 16 {
                return Err("название материала: 1–16 символов".to_owned());
            }
            if preset.nozzle > HEAT_PRESET_NOZZLE_MAX || preset.bed > HEAT_PRESET_BED_MAX {
                return Err(format!(
                    "сопло до {HEAT_PRESET_NOZZLE_MAX} °C, стол до {HEAT_PRESET_BED_MAX} °C"
                ));
            }
            clean.push(HeatPreset { material, ..preset });
        }
        Ok(Self(clean))
    }
}

impl From<HeatPresets> for Vec<HeatPreset> {
    fn from(presets: HeatPresets) -> Self {
        presets.0
    }
}

/// Выбранная пользователем тема оформления.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Следовать системной теме.
    #[default]
    System,
    /// Светлая тема.
    Light,
    /// Тёмная тема.
    Dark,
}

impl Theme {
    /// Строковое представление для хранения и передачи по API.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Разбор значения; `None` означает, что значение недопустимо.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Палитра оформления: набор цветов, шрифтов подписей и скруглений.
/// Не зависит от светлого/тёмного режима (`Theme`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Palette {
    /// Палитра «Атлас» (по умолчанию).
    #[default]
    Atlas,
    /// Фирменная палитра в стиле Nothing.
    Nothing,
    /// Матовое стекло в духе macOS.
    Glass,
    /// «Чертёж»: синька конструктора, инженерная сетка, лист в рамке.
    Blueprint,
    /// «Терминал»: янтарный люминофор, моноширинный шрифт, строки развёртки.
    Terminal,
    /// «Бетон»: необрутализм, толстые чёрные рамки, жёсткие тени.
    Concrete,
    /// «Карбон»: плетение углеволокна, скошенные формы, кислотный лайм.
    Carbon,
    /// «Пластилин»: мягкие объёмные формы, пастель, упругая анимация.
    Clay,
    /// «Тушь»: рисовая бумага, тонкий шрифт, киноварная печать.
    Sumi,
    /// «Мультик»: рисованный мультфильм 1930-х, покадровая анимация, герой-катушка.
    Toon,
    /// «Убежище»: подвал в духе Escape from Tarkov, фонарик за курсором.
    Hideout,
    /// Чёрная дыра с живым аккреционным диском.
    Horizon,
    /// Толща океана с медузами.
    Abyss,
    /// Запотевшее окно под дождём.
    Rain,
    /// Северное сияние над горным озером.
    Polar,
    /// Механизм наручных часов.
    Caliber,
}

impl Palette {
    /// Строковое представление для хранения и передачи по API.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Atlas => "atlas",
            Self::Nothing => "nothing",
            Self::Glass => "glass",
            Self::Blueprint => "blueprint",
            Self::Terminal => "terminal",
            Self::Concrete => "concrete",
            Self::Carbon => "carbon",
            Self::Clay => "clay",
            Self::Sumi => "sumi",
            Self::Toon => "toon",
            Self::Hideout => "hideout",
            Self::Horizon => "horizon",
            Self::Abyss => "abyss",
            Self::Rain => "rain",
            Self::Polar => "polar",
            Self::Caliber => "caliber",
        }
    }

    /// Разбор значения; `None` означает, что значение недопустимо.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "atlas" => Some(Self::Atlas),
            "nothing" => Some(Self::Nothing),
            "glass" => Some(Self::Glass),
            "blueprint" => Some(Self::Blueprint),
            "terminal" => Some(Self::Terminal),
            "concrete" => Some(Self::Concrete),
            "carbon" => Some(Self::Carbon),
            "clay" => Some(Self::Clay),
            "sumi" => Some(Self::Sumi),
            "toon" => Some(Self::Toon),
            "hideout" => Some(Self::Hideout),
            "horizon" => Some(Self::Horizon),
            "abyss" => Some(Self::Abyss),
            "rain" => Some(Self::Rain),
            "polar" => Some(Self::Polar),
            "caliber" => Some(Self::Caliber),
            _ => None,
        }
    }
}

/// Качество живых сцен.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffectQuality {
    /// Программа сама упрощает сцену, если окно теряет плавность.
    Auto,
    /// Всегда облегчённый вид.
    Eco,
    /// Полное качество без автоматического упрощения.
    Max,
}

/// Отличия темы от её стандартного вида; отсутствующее поле — «как задумано».
/// Проценты: яркость сцены, непрозрачность карточек, скорость движения.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeEffects {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transitions: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extras: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frost: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<EffectQuality>,
}

/// Настройки всех тем: палитра → отличия.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "BTreeMap<Palette, ThemeEffects>",
    into = "BTreeMap<Palette, ThemeEffects>"
)]
pub struct ThemeEffectsMap(BTreeMap<Palette, ThemeEffects>);

impl TryFrom<BTreeMap<Palette, ThemeEffects>> for ThemeEffectsMap {
    type Error = String;

    fn try_from(mut map: BTreeMap<Palette, ThemeEffects>) -> Result<Self, Self::Error> {
        for effects in map.values() {
            for (name, value, min, max) in [
                ("brightness", effects.brightness, 20, 100),
                ("panel", effects.panel, 40, 100),
                ("speed", effects.speed, 25, 200),
            ] {
                if value.is_some_and(|value| !(min..=max).contains(&value)) {
                    return Err(format!("{name}: от {min} до {max}"));
                }
            }
        }
        map.retain(|_, effects| *effects != ThemeEffects::default());
        Ok(Self(map))
    }
}

impl From<ThemeEffectsMap> for BTreeMap<Palette, ThemeEffects> {
    fn from(map: ThemeEffectsMap) -> Self {
        map.0
    }
}

/// Версия вида `MAJOR.MINOR.PATCH` (или пустая строка — «ещё не показывали»).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SeenVersion(String);

impl SeenVersion {
    /// Значение как строка.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SeenVersion {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let valid = value.is_empty()
            || (value.len() <= 32
                && value.split('.').count() == 3
                && value
                    .split('.')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())));
        if valid {
            Ok(Self(value))
        } else {
            Err("expected a version like 0.5.0".to_owned())
        }
    }
}

impl From<SeenVersion> for String {
    fn from(value: SeenVersion) -> Self {
        value.0
    }
}

/// Язык интерфейса. Список расширяется добавлением варианта и словаря во frontend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    /// Русский.
    #[default]
    Ru,
    /// Английский.
    En,
}

impl Locale {
    /// Строковое представление для хранения и передачи по API.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    /// Разбор значения; `None` означает, что значение недопустимо.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ru" => Some(Self::Ru),
            "en" => Some(Self::En),
            _ => None,
        }
    }
}

/// Что делать при закрытии окна, пока программа обслуживает телефон.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    /// Спросить и запомнить ответ.
    #[default]
    Ask,
    /// Остаться в трее.
    Tray,
    /// Завершить программу.
    Quit,
}

/// Полный набор настроек приложения.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Тема оформления.
    pub theme: Theme,
    /// Палитра оформления.
    pub palette: Palette,
    /// Язык интерфейса.
    pub locale: Locale,
    /// Свёрнута ли боковая навигация.
    pub sidebar_collapsed: bool,
    /// Уменьшать ли анимации (дублирует системную настройку, но управляется вручную).
    pub reduce_motion: bool,
    /// Разрешена ли диагностическая телеметрия в локальный журнал.
    pub telemetry_enabled: bool,
    /// Проверять ли обновления автоматически при запуске.
    ///
    /// Установка обновления в любом случае требует явного действия
    /// пользователя: настройка выключает только фоновую проверку канала.
    pub auto_update_check: bool,
    /// Версия, для которой пользователь уже видел окно «Что нового».
    pub whats_new_seen: SeenVersion,
    /// Пресеты прогрева; пустой список — стандартные.
    pub heat_presets: HeatPresets,
    /// Тонкая настройка тем; пусто — все темы как задуманы.
    pub theme_effects: ThemeEffectsMap,
    /// Поведение при закрытии окна.
    pub close_action: CloseAction,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            palette: Palette::Atlas,
            locale: Locale::Ru,
            sidebar_collapsed: false,
            reduce_motion: false,
            telemetry_enabled: false,
            auto_update_check: true,
            whats_new_seen: SeenVersion::default(),
            heat_presets: HeatPresets::default(),
            theme_effects: ThemeEffectsMap::default(),
            close_action: CloseAction::Ask,
        }
    }
}

impl Settings {
    /// Плоское представление для записи в хранилище: `ключ` → JSON-значение.
    #[must_use]
    pub fn entries(&self) -> BTreeMap<String, Value> {
        let mut entries = BTreeMap::new();
        entries.insert(KEY_THEME.to_owned(), Value::from(self.theme.as_str()));
        entries.insert(KEY_PALETTE.to_owned(), Value::from(self.palette.as_str()));
        entries.insert(KEY_LOCALE.to_owned(), Value::from(self.locale.as_str()));
        entries.insert(
            KEY_SIDEBAR_COLLAPSED.to_owned(),
            Value::from(self.sidebar_collapsed),
        );
        entries.insert(
            KEY_REDUCE_MOTION.to_owned(),
            Value::from(self.reduce_motion),
        );
        entries.insert(
            KEY_TELEMETRY_ENABLED.to_owned(),
            Value::from(self.telemetry_enabled),
        );
        entries.insert(
            KEY_AUTO_UPDATE_CHECK.to_owned(),
            Value::from(self.auto_update_check),
        );
        entries.insert(
            KEY_WHATS_NEW_SEEN.to_owned(),
            Value::from(self.whats_new_seen.as_str()),
        );
        entries.insert(
            KEY_HEAT_PRESETS.to_owned(),
            serde_json::to_value(&self.heat_presets).unwrap_or(Value::Array(Vec::new())),
        );
        entries.insert(
            KEY_THEME_EFFECTS.to_owned(),
            serde_json::to_value(&self.theme_effects).unwrap_or_default(),
        );
        entries.insert(
            KEY_CLOSE_ACTION.to_owned(),
            serde_json::to_value(self.close_action).unwrap_or_default(),
        );
        entries
    }

    /// Собирает настройки из плоского набора, подставляя значения по умолчанию
    /// для отсутствующих ключей. Неизвестный ключ или неверный тип — ошибка:
    /// так повреждённая запись в БД не превращается в молчаливо проигнорированное
    /// значение.
    pub fn from_entries(entries: &BTreeMap<String, Value>) -> Result<Self, DomainError> {
        let mut settings = Self::default();
        for (key, value) in entries {
            match key.as_str() {
                KEY_THEME => {
                    let raw = expect_str(key, value)?;
                    settings.theme = Theme::parse(raw).ok_or_else(|| {
                        invalid(key, "expected one of: system, light, dark".to_owned())
                    })?;
                }
                KEY_PALETTE => {
                    // Незнакомая тема (запись другой версии программы) не должна
                    // лишать пользователя всех остальных настроек.
                    settings.palette = Palette::parse(expect_str(key, value)?).unwrap_or_default();
                }
                KEY_WHATS_NEW_SEEN => {
                    let raw = expect_str(key, value)?;
                    settings.whats_new_seen = SeenVersion::try_from(raw.to_owned())
                        .map_err(|reason| invalid(key, reason))?;
                }
                KEY_LOCALE => {
                    let raw = expect_str(key, value)?;
                    settings.locale = Locale::parse(raw)
                        .ok_or_else(|| invalid(key, "expected one of: ru, en".to_owned()))?;
                }
                KEY_SIDEBAR_COLLAPSED => {
                    settings.sidebar_collapsed = expect_bool(key, value)?;
                }
                KEY_REDUCE_MOTION => {
                    settings.reduce_motion = expect_bool(key, value)?;
                }
                KEY_TELEMETRY_ENABLED => {
                    settings.telemetry_enabled = expect_bool(key, value)?;
                }
                KEY_AUTO_UPDATE_CHECK => {
                    settings.auto_update_check = expect_bool(key, value)?;
                }
                KEY_HEAT_PRESETS => {
                    settings.heat_presets = serde_json::from_value(value.clone())
                        .map_err(|error| invalid(key, error.to_string()))?;
                }
                KEY_THEME_EFFECTS => {
                    // Украшения не должны лишать пользователя остальных настроек.
                    settings.theme_effects =
                        serde_json::from_value(value.clone()).unwrap_or_default();
                }
                KEY_CLOSE_ACTION => {
                    settings.close_action = serde_json::from_value(value.clone())
                        .map_err(|error| invalid(key, error.to_string()))?;
                }
                other => {
                    return Err(DomainError::UnknownSetting {
                        key: other.to_owned(),
                    });
                }
            }
        }
        Ok(settings)
    }

    /// Применяет частичное обновление поверх текущих значений.
    pub fn apply_patch(&mut self, patch: &SettingsPatch) {
        if let Some(theme) = patch.theme {
            self.theme = theme;
        }
        if let Some(palette) = patch.palette {
            self.palette = palette;
        }
        if let Some(whats_new_seen) = &patch.whats_new_seen {
            self.whats_new_seen = whats_new_seen.clone();
        }
        if let Some(locale) = patch.locale {
            self.locale = locale;
        }
        if let Some(sidebar_collapsed) = patch.sidebar_collapsed {
            self.sidebar_collapsed = sidebar_collapsed;
        }
        if let Some(reduce_motion) = patch.reduce_motion {
            self.reduce_motion = reduce_motion;
        }
        if let Some(telemetry_enabled) = patch.telemetry_enabled {
            self.telemetry_enabled = telemetry_enabled;
        }
        if let Some(auto_update_check) = patch.auto_update_check {
            self.auto_update_check = auto_update_check;
        }
        if let Some(heat_presets) = &patch.heat_presets {
            self.heat_presets = heat_presets.clone();
        }
        if let Some(theme_effects) = &patch.theme_effects {
            self.theme_effects = theme_effects.clone();
        }
        if let Some(close_action) = patch.close_action {
            self.close_action = close_action;
        }
    }
}

/// Частичное обновление настроек: отсутствующие поля не меняются.
///
/// `deny_unknown_fields` включён намеренно: опечатка в имени поля должна
/// вернуть ошибку валидации, а не тихо ничего не сделать.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SettingsPatch {
    /// Новая тема оформления.
    pub theme: Option<Theme>,
    /// Новая палитра оформления.
    pub palette: Option<Palette>,
    /// Версия, для которой окно «Что нового» отмечено как просмотренное.
    pub whats_new_seen: Option<SeenVersion>,
    /// Новый язык интерфейса.
    pub locale: Option<Locale>,
    /// Новое состояние боковой навигации.
    pub sidebar_collapsed: Option<bool>,
    /// Новый режим уменьшенной анимации.
    pub reduce_motion: Option<bool>,
    /// Новое разрешение телеметрии.
    pub telemetry_enabled: Option<bool>,
    /// Новая настройка автоматической проверки обновлений.
    pub auto_update_check: Option<bool>,
    /// Новые пресеты прогрева (пустой список — вернуть стандартные).
    pub heat_presets: Option<HeatPresets>,
    /// Новая настройка тем целиком (пустой набор — вернуть стандартный вид).
    pub theme_effects: Option<ThemeEffectsMap>,
    /// Новое поведение при закрытии окна.
    pub close_action: Option<CloseAction>,
}

impl SettingsPatch {
    /// Пустой патч (нет изменений).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.theme.is_none()
            && self.palette.is_none()
            && self.whats_new_seen.is_none()
            && self.locale.is_none()
            && self.sidebar_collapsed.is_none()
            && self.reduce_motion.is_none()
            && self.telemetry_enabled.is_none()
            && self.auto_update_check.is_none()
            && self.heat_presets.is_none()
            && self.theme_effects.is_none()
            && self.close_action.is_none()
    }
}

fn invalid(key: &str, reason: String) -> DomainError {
    DomainError::InvalidSettingValue {
        key: key.to_owned(),
        reason,
    }
}

fn expect_str<'a>(key: &str, value: &'a Value) -> Result<&'a str, DomainError> {
    value
        .as_str()
        .ok_or_else(|| invalid(key, "expected a string".to_owned()))
}

fn expect_bool(key: &str, value: &Value) -> Result<bool, DomainError> {
    value
        .as_bool()
        .ok_or_else(|| invalid(key, "expected a boolean".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_with_only_heat_presets_is_not_empty() {
        // Регрессия #61: такой патч молча отбрасывался, пресеты не сохранялись.
        let patch: SettingsPatch =
            serde_json::from_str(r#"{"heat_presets":[{"material":"PLA","nozzle":215,"bed":60}]}"#)
                .expect("heat presets patch");
        assert!(!patch.is_empty());
    }

    #[test]
    fn theme_effects_are_strict_in_patches_and_lenient_in_storage() {
        let patch: SettingsPatch = serde_json::from_str(
            r#"{"theme_effects":{"abyss":{"brightness":60,"quality":"eco"},"rain":{}}}"#,
        )
        .expect("valid effects");
        assert!(!patch.is_empty());
        let mut settings = Settings::default();
        settings.apply_patch(&patch);
        assert_eq!(
            settings.entries()[KEY_THEME_EFFECTS],
            serde_json::json!({"abyss": {"brightness": 60, "quality": "eco"}}),
            "тема без отличий не хранится"
        );

        for bad in [
            r#"{"theme_effects":{"neon":{}}}"#,
            r#"{"theme_effects":{"rain":{"sparkle":true}}}"#,
            r#"{"theme_effects":{"rain":{"panel":5}}}"#,
            r#"{"theme_effects":{"rain":{"speed":201}}}"#,
        ] {
            assert!(serde_json::from_str::<SettingsPatch>(bad).is_err(), "{bad}");
        }

        let entries = BTreeMap::from([
            (KEY_THEME.to_owned(), Value::from("dark")),
            (
                KEY_THEME_EFFECTS.to_owned(),
                serde_json::json!({"neon": {"sparkle": 1}}),
            ),
        ]);
        let stored = Settings::from_entries(&entries).expect("damaged effects are ignored");
        assert_eq!(stored.theme, Theme::Dark);
        assert_eq!(stored.theme_effects, ThemeEffectsMap::default());
    }

    #[test]
    fn defaults_match_product_decisions() {
        let settings = Settings::default();
        assert_eq!(settings.theme, Theme::System);
        assert_eq!(settings.locale, Locale::Ru);
        assert!(!settings.sidebar_collapsed);
        assert!(!settings.reduce_motion);
        assert!(!settings.telemetry_enabled);
        assert!(
            settings.auto_update_check,
            "проверка обновлений при запуске включена по умолчанию"
        );
    }

    #[test]
    fn auto_update_check_round_trips_and_can_be_disabled() {
        let settings = Settings {
            auto_update_check: false,
            ..Settings::default()
        };

        let restored = Settings::from_entries(&settings.entries()).expect("valid entries");
        assert!(!restored.auto_update_check);

        let patch: SettingsPatch =
            serde_json::from_str(r#"{"auto_update_check": false}"#).expect("patch");
        let mut target = Settings::default();
        target.apply_patch(&patch);
        assert!(!target.auto_update_check);
    }

    #[test]
    fn missing_auto_update_key_falls_back_to_enabled() {
        // База, созданная до появления настройки, не содержит ключа:
        // поведение должно остаться прежним, без падения.
        let entries = Settings::default().entries();
        let mut without: BTreeMap<String, Value> = entries
            .into_iter()
            .filter(|(key, _)| key != KEY_AUTO_UPDATE_CHECK)
            .collect();
        without.insert(KEY_THEME.to_owned(), Value::from("dark"));

        let settings = Settings::from_entries(&without).expect("valid entries");
        assert!(settings.auto_update_check);
        assert_eq!(settings.theme, Theme::Dark);
    }

    #[test]
    fn entries_cover_every_key() {
        let entries = Settings::default().entries();
        assert_eq!(entries.len(), ALL_KEYS.len());
        for key in ALL_KEYS {
            assert!(entries.contains_key(key), "missing key {key}");
        }
    }

    #[test]
    fn round_trips_through_entries() {
        let settings = Settings {
            theme: Theme::Dark,
            palette: Palette::Nothing,
            locale: Locale::En,
            sidebar_collapsed: true,
            reduce_motion: true,
            telemetry_enabled: false,
            auto_update_check: false,
            whats_new_seen: SeenVersion::try_from("0.5.0".to_owned()).expect("valid version"),
            heat_presets: HeatPresets::default(),
            theme_effects: serde_json::from_str(r#"{"rain":{"motion":false,"speed":50}}"#)
                .expect("valid effects"),
            close_action: CloseAction::Tray,
        };
        let restored = Settings::from_entries(&settings.entries()).expect("valid entries");
        assert_eq!(restored, settings);
    }

    #[test]
    fn partial_entries_fall_back_to_defaults() {
        let mut entries = BTreeMap::new();
        entries.insert(KEY_THEME.to_owned(), Value::from("light"));
        let settings = Settings::from_entries(&entries).expect("valid entries");
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.locale, Locale::Ru);
    }

    #[test]
    fn rejects_unknown_key() {
        let mut entries = BTreeMap::new();
        entries.insert("mystery".to_owned(), Value::from(true));
        let error = Settings::from_entries(&entries).expect_err("must reject");
        assert_eq!(
            error,
            DomainError::UnknownSetting {
                key: "mystery".to_owned()
            }
        );
    }

    #[test]
    fn rejects_unknown_theme_value() {
        let mut entries = BTreeMap::new();
        entries.insert(KEY_THEME.to_owned(), Value::from("neon"));
        let error = Settings::from_entries(&entries).expect_err("must reject");
        assert!(error.to_string().contains("theme"));
    }

    #[test]
    fn palette_defaults_to_atlas_and_rejects_unknown() {
        assert_eq!(Settings::default().palette, Palette::Atlas);
        let mut entries = BTreeMap::new();
        entries.insert(KEY_PALETTE.to_owned(), Value::from("neon"));
        entries.insert(KEY_REDUCE_MOTION.to_owned(), Value::from(true));
        let stored = Settings::from_entries(&entries).expect("unknown palette falls back");
        assert_eq!(stored.palette, Palette::Atlas);
        assert!(stored.reduce_motion);
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"palette":"neon"}"#).is_err());
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"palette":"neutral"}"#).is_err());
        let patch: SettingsPatch =
            serde_json::from_str(r#"{"palette":"nothing"}"#).expect("valid patch");
        assert_eq!(patch.palette, Some(Palette::Nothing));
        let glass: SettingsPatch =
            serde_json::from_str(r#"{"palette":"glass"}"#).expect("glass patch");
        assert_eq!(glass.palette, Some(Palette::Glass));
        let blueprint: SettingsPatch =
            serde_json::from_str(r#"{"palette":"blueprint"}"#).expect("blueprint patch");
        assert_eq!(blueprint.palette, Some(Palette::Blueprint));
        for palette in [
            Palette::Terminal,
            Palette::Concrete,
            Palette::Carbon,
            Palette::Clay,
            Palette::Sumi,
            Palette::Toon,
            Palette::Hideout,
            Palette::Horizon,
            Palette::Abyss,
            Palette::Rain,
            Palette::Polar,
            Palette::Caliber,
        ] {
            let raw = format!(r#"{{"palette":"{}"}}"#, palette.as_str());
            let patch: SettingsPatch = serde_json::from_str(&raw).expect("palette patch");
            assert_eq!(patch.palette, Some(palette));
            assert_eq!(Palette::parse(palette.as_str()), Some(palette));
        }
        entries.insert(KEY_PALETTE.to_owned(), Value::from("neutral"));
        let stored = Settings::from_entries(&entries).expect("legacy value loads");
        assert_eq!(stored.palette, Palette::Atlas);
    }

    #[test]
    fn seen_version_accepts_only_semver() {
        for ok in ["", "0.5.0", "10.20.30"] {
            assert!(SeenVersion::try_from(ok.to_owned()).is_ok(), "{ok}");
        }
        for bad in [
            "0.5",
            "0.5.0-rc.1",
            "v0.5.0",
            "a.b.c",
            "0..1",
            &"9".repeat(40),
        ] {
            assert!(SeenVersion::try_from(bad.to_owned()).is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"whats_new_seen":"<script>"}"#).is_err());
    }

    #[test]
    fn rejects_wrong_type() {
        let mut entries = BTreeMap::new();
        entries.insert(KEY_SIDEBAR_COLLAPSED.to_owned(), Value::from("yes"));
        let error = Settings::from_entries(&entries).expect_err("must reject");
        assert!(error.to_string().contains("sidebar_collapsed"));
    }

    #[test]
    fn patch_updates_only_given_fields() {
        let mut settings = Settings::default();
        let patch = SettingsPatch {
            theme: Some(Theme::Light),
            ..SettingsPatch::default()
        };
        settings.apply_patch(&patch);
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.locale, Locale::Ru);
    }

    #[test]
    fn empty_patch_is_detected() {
        assert!(SettingsPatch::default().is_empty());
        assert!(
            !SettingsPatch {
                theme: Some(Theme::Dark),
                ..SettingsPatch::default()
            }
            .is_empty()
        );
    }

    #[test]
    fn patch_rejects_unknown_field() {
        let error = serde_json::from_str::<SettingsPatch>(r#"{"them":"dark"}"#)
            .expect_err("unknown field must fail");
        assert!(error.to_string().contains("them"));
    }

    #[test]
    fn settings_reject_unknown_field() {
        assert!(serde_json::from_str::<Settings>(r#"{"theme":"dark","extra":1}"#).is_err());
    }

    #[test]
    fn serializes_to_lowercase_strings() {
        let settings = Settings {
            theme: Theme::Dark,
            locale: Locale::En,
            ..Settings::default()
        };
        let json = serde_json::to_value(&settings).expect("serializable");
        assert_eq!(json["theme"], Value::from("dark"));
        assert_eq!(json["locale"], Value::from("en"));
    }
}

#[cfg(test)]
mod heat_preset_tests {
    use super::*;

    #[test]
    fn heat_presets_validate_and_roundtrip() {
        let ok: HeatPresets = serde_json::from_value(
            serde_json::json!([{"material": " PLA+ ", "nozzle": 215, "bed": 60}]),
        )
        .expect("valid");
        assert_eq!(ok.as_slice()[0].material, "PLA+");
        assert!(
            serde_json::from_value::<HeatPresets>(
                serde_json::json!([{"material": "X", "nozzle": 400, "bed": 60}])
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<HeatPresets>(
                serde_json::json!([{"material": "", "nozzle": 200, "bed": 60}])
            )
            .is_err()
        );
        let settings = Settings {
            heat_presets: ok,
            ..Settings::default()
        };
        let back = Settings::from_entries(&settings.entries()).expect("roundtrip");
        assert_eq!(back, settings);
    }
}
