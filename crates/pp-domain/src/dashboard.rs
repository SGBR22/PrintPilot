//! Персонализируемое рабочее пространство главной страницы.
//!
//! Здесь описан контракт раскладки: профили, экземпляры виджетов, их
//! положение в сетке и индивидуальные настройки. Домен отвечает за
//! инварианты, которые нельзя нарушить клиенту:
//!
//! - виджет не выходит за границы сетки;
//! - виджеты не пересекаются;
//! - у каждого типа виджета свои допустимые размеры;
//! - настройки виджета соответствуют его типу.
//!
//! Слой не знает про SQLite и HTTP: та же проверка выполняется и при
//! сохранении из интерфейса, и при чтении повреждённой записи из базы.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Число колонок рабочей сетки. Колонки фиксированы, а их ширина —
/// нет: раскладка не зависит от размера окна.
pub const GRID_COLUMNS: u16 = 12;

/// Максимальное число строк сетки: защита от бесконечной прокрутки
/// и от «ползущей» раскладки после серии перетаскиваний.
pub const GRID_MAX_ROWS: u16 = 48;

/// Сколько профилей может быть у пользователя.
pub const MAX_PROFILES: usize = 12;

/// Сколько экземпляров виджетов допускается в одном профиле.
pub const MAX_WIDGETS: usize = 24;

/// Ограничение длины имени профиля, символов.
pub const PROFILE_NAME_MAX_CHARS: usize = 40;

/// Ограничение длины идентификатора (UUID в каноническом виде).
pub const ID_MAX_CHARS: usize = 36;

/// Минимальный порог «заканчивающихся материалов» в граммах.
pub const LOW_STOCK_MAX_GRAMS: f64 = 20_000.0;

/// Тип виджета. Список закрытый: библиотека интерфейса строится по нему,
/// а база не примет неизвестный тип.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    /// Сводка по складу: количество, остаток, заполненность.
    StockSummary,
    /// Конкретная физическая катушка.
    SpoolDetail,
    /// Катушки ниже заданного порога.
    LowStock,
    /// Распределение фактических остатков по материалам.
    MaterialBreakdown,
    /// Быстрые действия со складом.
    QuickActions,
    /// Все принтеры карточками: состояние, задание, температуры.
    Fleet,
    /// Задания всех принтеров с прогрессом и временем окончания.
    ActiveJobs,
    /// Расход филамента по AMS за период.
    FilamentUsage,
    /// То, что требует внимания: ошибки, остаток, влажность, офлайн.
    Attention,
    /// Последние печати и расход за неделю.
    PrintHistory,
    /// Задание принтера.
    PrinterJob,
    /// Температуры принтера.
    PrinterTemperatures,
    /// AMS принтера.
    PrinterAms,
    /// Камера принтера.
    PrinterCamera,
    /// Графики принтера.
    PrinterChart,
    /// Управление принтером.
    PrinterControls,
    /// Вентиляторы принтера.
    PrinterFans,
    /// Подсветка принтера.
    PrinterLights,
    /// Пресеты прогрева принтера.
    PrinterPresets,
    /// Макросы принтера.
    PrinterMacros,
    /// Паспорт принтера.
    PrinterInfo,
}

/// Допустимые размеры типа виджета в единицах сетки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct WidgetLimits {
    /// Минимальная ширина в колонках.
    pub min_width: u16,
    /// Минимальная высота в строках.
    pub min_height: u16,
    /// Максимальная ширина в колонках.
    pub max_width: u16,
    /// Максимальная высота в строках.
    pub max_height: u16,
    /// Ширина по умолчанию для нового экземпляра.
    pub default_width: u16,
    /// Высота по умолчанию для нового экземпляра.
    pub default_height: u16,
}

impl WidgetLimits {
    const fn new(
        min_width: u16,
        min_height: u16,
        max_width: u16,
        max_height: u16,
        default_width: u16,
        default_height: u16,
    ) -> Self {
        Self {
            min_width,
            min_height,
            max_width,
            max_height,
            default_width,
            default_height,
        }
    }
}

impl WidgetKind {
    /// Все типы в порядке библиотеки виджетов.
    pub const ALL: [Self; 21] = [
        Self::StockSummary,
        Self::SpoolDetail,
        Self::LowStock,
        Self::MaterialBreakdown,
        Self::QuickActions,
        Self::Fleet,
        Self::ActiveJobs,
        Self::FilamentUsage,
        Self::Attention,
        Self::PrintHistory,
        Self::PrinterJob,
        Self::PrinterTemperatures,
        Self::PrinterAms,
        Self::PrinterCamera,
        Self::PrinterChart,
        Self::PrinterControls,
        Self::PrinterFans,
        Self::PrinterLights,
        Self::PrinterPresets,
        Self::PrinterMacros,
        Self::PrinterInfo,
    ];

    /// Виджет показывает данные конкретного принтера.
    #[must_use]
    pub const fn is_printer(self) -> bool {
        matches!(
            self,
            Self::PrinterJob
                | Self::PrinterTemperatures
                | Self::PrinterAms
                | Self::PrinterCamera
                | Self::PrinterChart
                | Self::PrinterControls
                | Self::PrinterFans
                | Self::PrinterLights
                | Self::PrinterPresets
                | Self::PrinterMacros
                | Self::PrinterInfo
        )
    }

    /// Стабильный строковый идентификатор для API и базы.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StockSummary => "stock_summary",
            Self::SpoolDetail => "spool_detail",
            Self::LowStock => "low_stock",
            Self::MaterialBreakdown => "material_breakdown",
            Self::QuickActions => "quick_actions",
            Self::Fleet => "fleet",
            Self::ActiveJobs => "active_jobs",
            Self::FilamentUsage => "filament_usage",
            Self::Attention => "attention",
            Self::PrintHistory => "print_history",
            Self::PrinterJob => "printer_job",
            Self::PrinterTemperatures => "printer_temperatures",
            Self::PrinterAms => "printer_ams",
            Self::PrinterCamera => "printer_camera",
            Self::PrinterChart => "printer_chart",
            Self::PrinterControls => "printer_controls",
            Self::PrinterFans => "printer_fans",
            Self::PrinterLights => "printer_lights",
            Self::PrinterPresets => "printer_presets",
            Self::PrinterMacros => "printer_macros",
            Self::PrinterInfo => "printer_info",
        }
    }

    /// Разбор значения; `None` означает неизвестный тип виджета.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "stock_summary" => Some(Self::StockSummary),
            "spool_detail" => Some(Self::SpoolDetail),
            "low_stock" => Some(Self::LowStock),
            "material_breakdown" => Some(Self::MaterialBreakdown),
            "quick_actions" => Some(Self::QuickActions),
            "fleet" => Some(Self::Fleet),
            "active_jobs" => Some(Self::ActiveJobs),
            "filament_usage" => Some(Self::FilamentUsage),
            "attention" => Some(Self::Attention),
            "print_history" => Some(Self::PrintHistory),
            "printer_job" => Some(Self::PrinterJob),
            "printer_temperatures" => Some(Self::PrinterTemperatures),
            "printer_ams" => Some(Self::PrinterAms),
            "printer_camera" => Some(Self::PrinterCamera),
            "printer_chart" => Some(Self::PrinterChart),
            "printer_controls" => Some(Self::PrinterControls),
            "printer_fans" => Some(Self::PrinterFans),
            "printer_lights" => Some(Self::PrinterLights),
            "printer_presets" => Some(Self::PrinterPresets),
            "printer_macros" => Some(Self::PrinterMacros),
            "printer_info" => Some(Self::PrinterInfo),
            _ => None,
        }
    }

    /// Допустимые размеры типа.
    ///
    /// Границы выбраны по содержимому: сводке нужен широкий числовой блок,
    /// катушке — круглая диаграмма, списку — вертикальный запас строк.
    #[must_use]
    pub const fn limits(self) -> WidgetLimits {
        match self {
            Self::StockSummary => WidgetLimits::new(4, 3, 9, 4, 4, 3),
            Self::SpoolDetail => WidgetLimits::new(3, 3, 6, 6, 4, 3),
            Self::LowStock => WidgetLimits::new(4, 3, 8, 6, 4, 3),
            Self::MaterialBreakdown => WidgetLimits::new(4, 3, 8, 6, 4, 3),
            Self::QuickActions => WidgetLimits::new(3, 2, 6, 3, 4, 2),
            Self::Fleet => WidgetLimits::new(4, 3, 12, 8, 6, 4),
            Self::ActiveJobs => WidgetLimits::new(4, 2, 12, 6, 6, 3),
            Self::FilamentUsage => WidgetLimits::new(4, 3, 8, 6, 4, 3),
            Self::Attention => WidgetLimits::new(4, 2, 8, 6, 4, 3),
            Self::PrintHistory => WidgetLimits::new(4, 3, 8, 6, 4, 3),
            Self::PrinterJob => WidgetLimits::new(4, 3, 12, 6, 7, 3),
            Self::PrinterTemperatures => WidgetLimits::new(3, 4, 8, 6, 4, 4),
            // Как и на экране принтера, размер AMS закреплён.
            Self::PrinterAms => WidgetLimits::new(5, 3, 5, 3, 5, 3),
            Self::PrinterCamera => WidgetLimits::new(3, 2, 8, 7, 6, 4),
            Self::PrinterChart => WidgetLimits::new(4, 3, 12, 7, 6, 4),
            Self::PrinterControls => WidgetLimits::new(3, 6, 8, 7, 5, 6),
            Self::PrinterFans => WidgetLimits::new(3, 3, 8, 6, 4, 3),
            Self::PrinterLights => WidgetLimits::new(3, 2, 6, 4, 4, 2),
            Self::PrinterPresets => WidgetLimits::new(3, 3, 8, 6, 4, 3),
            Self::PrinterMacros => WidgetLimits::new(3, 2, 8, 6, 4, 3),
            Self::PrinterInfo => WidgetLimits::new(3, 4, 8, 6, 3, 4),
        }
    }
}

/// Единица измерения порога «заканчивающихся материалов».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThresholdUnit {
    /// Порог в процентах от номинала катушки.
    Percent,
    /// Порог в граммах остатка.
    Grams,
}

impl ThresholdUnit {
    /// Стабильное строковое представление.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Percent => "percent",
            Self::Grams => "grams",
        }
    }

    /// Разбор значения; `None` означает недопустимую единицу.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "percent" => Some(Self::Percent),
            "grams" => Some(Self::Grams),
            _ => None,
        }
    }
}

/// Порог, ниже которого катушка считается заканчивающейся.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LowStockThreshold {
    /// Значение порога в единицах `unit`.
    pub value: f64,
    /// Единица измерения.
    pub unit: ThresholdUnit,
}

impl LowStockThreshold {
    /// Порог по умолчанию: 20 % остатка.
    pub const DEFAULT_PERCENT: f64 = 20.0;

    /// Заканчивается ли катушка с таким остатком.
    #[must_use]
    pub fn is_low(self, percent: f64, grams: i64) -> bool {
        match self.unit {
            ThresholdUnit::Percent => percent < self.value,
            #[allow(clippy::cast_precision_loss)]
            ThresholdUnit::Grams => (grams as f64) < self.value,
        }
    }

    fn validate(self) -> Result<(), DomainError> {
        if !self.value.is_finite() || self.value < 0.0 {
            return Err(invalid(
                "widgets.settings.threshold",
                "порог должен быть неотрицательным числом".to_owned(),
            ));
        }
        let max = match self.unit {
            ThresholdUnit::Percent => 100.0,
            ThresholdUnit::Grams => LOW_STOCK_MAX_GRAMS,
        };
        if self.value > max {
            return Err(invalid(
                "widgets.settings.threshold",
                format!("порог не может превышать {max}"),
            ));
        }
        Ok(())
    }
}

impl Default for LowStockThreshold {
    fn default() -> Self {
        Self {
            value: Self::DEFAULT_PERCENT,
            unit: ThresholdUnit::Percent,
        }
    }
}

/// Индивидуальные настройки экземпляра виджета.
///
/// Набор полей общий для всех типов: неиспользуемые поля обязаны быть пустыми,
/// поэтому опечатка или чужая настройка не превращается в тихо проигнорированное
/// значение.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetSettings {
    /// Выбранная катушка для виджета «Отдельная катушка».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_id: Option<String>,
    /// Порог виджета «Заканчивающиеся материалы».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<LowStockThreshold>,
    /// Принтер, к которому привязан виджет.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub printer_id: Option<String>,
    /// Выбранные серии графика принтера.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<String>,
    /// Шаг джойстика виджета управления, мм.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jog_step: Option<u16>,
}

impl WidgetSettings {
    fn is_empty(&self) -> bool {
        self.spool_id.is_none()
            && self.threshold.is_none()
            && self.printer_id.is_none()
            && self.series.is_empty()
            && self.jog_step.is_none()
    }

    fn validate(&self, kind: WidgetKind) -> Result<(), DomainError> {
        match kind {
            WidgetKind::SpoolDetail => {
                if let Some(id) = &self.spool_id {
                    validate_id(id, "widgets.settings.spool_id")?;
                }
                if self.threshold.is_some() || self.has_printer_settings() {
                    return Err(unexpected_settings(kind));
                }
            }
            WidgetKind::LowStock => {
                if self.spool_id.is_some() || self.has_printer_settings() {
                    return Err(unexpected_settings(kind));
                }
                let Some(threshold) = self.threshold else {
                    return Err(invalid(
                        "widgets.settings.threshold",
                        "для виджета заканчивающихся материалов нужен порог".to_owned(),
                    ));
                };
                threshold.validate()?;
            }
            WidgetKind::StockSummary
            | WidgetKind::MaterialBreakdown
            | WidgetKind::QuickActions
            | WidgetKind::Fleet
            | WidgetKind::ActiveJobs
            | WidgetKind::FilamentUsage
            | WidgetKind::Attention
            | WidgetKind::PrintHistory => {
                if !self.is_empty() {
                    return Err(unexpected_settings(kind));
                }
            }
            _ => {
                if self.spool_id.is_some() || self.threshold.is_some() {
                    return Err(unexpected_settings(kind));
                }
                if let Some(id) = &self.printer_id {
                    validate_id(id, "widgets.settings.printer_id")?;
                }
                match kind {
                    WidgetKind::PrinterChart => {
                        if self.jog_step.is_some() {
                            return Err(unexpected_settings(kind));
                        }
                        validate_series(&self.series)?;
                    }
                    WidgetKind::PrinterControls => {
                        if !self.series.is_empty() {
                            return Err(unexpected_settings(kind));
                        }
                        if let Some(step) = self.jog_step {
                            if !crate::printers::JOG_STEPS_MM.contains(&step) {
                                return Err(invalid(
                                    "widgets.settings.jog_step",
                                    "шаг джойстика: допустимы 1, 5, 10, 25 или 50 мм".to_owned(),
                                ));
                            }
                        }
                    }
                    _ => {
                        if !self.series.is_empty() || self.jog_step.is_some() {
                            return Err(unexpected_settings(kind));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn has_printer_settings(&self) -> bool {
        self.printer_id.is_some() || !self.series.is_empty() || self.jog_step.is_some()
    }
}

/// Проверяет ключи серий графика: строчные латинские буквы, цифры и `_.:-`.
fn validate_series(series: &[String]) -> Result<(), DomainError> {
    if series.len() > 24 {
        return Err(invalid(
            "widgets.settings.series",
            "на графике допустимо не более 24 серий".to_owned(),
        ));
    }
    let mut seen = HashSet::new();
    for key in series {
        let valid = !key.is_empty()
            && key.len() <= 64
            && key.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'_' | b'.' | b':' | b'-')
            });
        if !valid {
            return Err(invalid(
                "widgets.settings.series",
                "серия графика: недопустимые символы".to_owned(),
            ));
        }
        if !seen.insert(key.as_str()) {
            return Err(invalid(
                "widgets.settings.series",
                "серия графика повторяется".to_owned(),
            ));
        }
    }
    Ok(())
}

/// Экземпляр виджета на рабочей сетке.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetInstance {
    /// Уникальный идентификатор экземпляра (UUID v4).
    pub id: String,
    /// Тип виджета.
    pub kind: WidgetKind,
    /// Колонка левого верхнего угла, начиная с нуля.
    pub column: u16,
    /// Строка верхнего края, начиная с нуля.
    pub row: u16,
    /// Ширина в колонках.
    pub width: u16,
    /// Высота в строках.
    pub height: u16,
    /// Скрыт ли виджет. Скрытые виджеты не занимают место на сетке.
    #[serde(default)]
    pub hidden: bool,
    /// Индивидуальные настройки экземпляра.
    #[serde(default)]
    pub settings: WidgetSettings,
}

impl WidgetInstance {
    /// Новый экземпляр типа с настройками по умолчанию в указанной точке.
    #[must_use]
    pub fn new(kind: WidgetKind, column: u16, row: u16) -> Self {
        let limits = kind.limits();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            column,
            row,
            width: limits.default_width,
            height: limits.default_height,
            hidden: false,
            settings: match kind {
                WidgetKind::LowStock => WidgetSettings {
                    spool_id: None,
                    threshold: Some(LowStockThreshold {
                        value: LowStockThreshold::DEFAULT_PERCENT,
                        unit: ThresholdUnit::Percent,
                    }),
                    ..WidgetSettings::default()
                },
                WidgetKind::PrinterControls => WidgetSettings {
                    jog_step: Some(10),
                    ..WidgetSettings::default()
                },
                _ => WidgetSettings::default(),
            },
        }
    }

    /// Проверяет размеры, границы сетки и настройки.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_id(&self.id, "widgets.id")?;
        if self.width == 0 || self.height == 0 {
            return Err(invalid(
                "widgets.size",
                "ширина и высота виджета должны быть больше нуля".to_owned(),
            ));
        }

        let limits = self.kind.limits();
        if !(limits.min_width..=limits.max_width).contains(&self.width) {
            return Err(invalid(
                "widgets.width",
                format!(
                    "ширина виджета {}: допустимо от {} до {} колонок",
                    self.kind.as_str(),
                    limits.min_width,
                    limits.max_width
                ),
            ));
        }
        if !(limits.min_height..=limits.max_height).contains(&self.height) {
            return Err(invalid(
                "widgets.height",
                format!(
                    "высота виджета {}: допустимо от {} до {} строк",
                    self.kind.as_str(),
                    limits.min_height,
                    limits.max_height
                ),
            ));
        }
        if u32::from(self.column) + u32::from(self.width) > u32::from(GRID_COLUMNS) {
            return Err(invalid(
                "widgets.column",
                format!("виджет {} выходит за правую границу сетки", self.id),
            ));
        }
        if u32::from(self.row) + u32::from(self.height) > u32::from(GRID_MAX_ROWS) {
            return Err(invalid(
                "widgets.row",
                format!("виджет {} выходит за нижнюю границу сетки", self.id),
            ));
        }

        self.settings.validate(self.kind)?;
        Ok(())
    }

    /// Пересекается ли виджет с другим (в единицах сетки).
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        let right = u32::from(self.column) + u32::from(self.width);
        let bottom = u32::from(self.row) + u32::from(self.height);
        let other_right = u32::from(other.column) + u32::from(other.width);
        let other_bottom = u32::from(other.row) + u32::from(other.height);
        u32::from(self.column) < other_right
            && u32::from(other.column) < right
            && u32::from(self.row) < other_bottom
            && u32::from(other.row) < bottom
    }
}

/// Профиль рабочего пространства: имя и набор виджетов.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DashboardProfile {
    /// Уникальный идентификатор профиля (UUID v4).
    pub id: String,
    /// Имя профиля. Пустая строка означает имя по умолчанию на языке интерфейса.
    pub name: String,
    /// Порядок в списке профилей.
    #[serde(default)]
    pub position: i64,
    /// Виджеты профиля.
    #[serde(default)]
    pub widgets: Vec<WidgetInstance>,
}

impl DashboardProfile {
    /// Проверяет имя, идентификаторы виджетов и отсутствие пересечений.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_id(&self.id, "profiles.id")?;
        if self.name.chars().count() > PROFILE_NAME_MAX_CHARS {
            return Err(invalid(
                "profiles.name",
                format!("имя профиля длиннее {PROFILE_NAME_MAX_CHARS} символов"),
            ));
        }
        if self.name.trim() != self.name {
            return Err(invalid(
                "profiles.name",
                "имя профиля не должно начинаться или заканчиваться пробелом".to_owned(),
            ));
        }
        if self.position < 0 {
            return Err(invalid(
                "profiles.position",
                "позиция профиля не может быть отрицательной".to_owned(),
            ));
        }
        if self.widgets.len() > MAX_WIDGETS {
            return Err(invalid(
                "profiles.widgets",
                format!("в профиле не может быть больше {MAX_WIDGETS} виджетов"),
            ));
        }

        let mut ids: HashSet<&str> = HashSet::new();
        for widget in &self.widgets {
            widget.validate()?;
            if !ids.insert(widget.id.as_str()) {
                return Err(invalid(
                    "widgets.id",
                    format!("идентификатор виджета {} повторяется", widget.id),
                ));
            }
        }

        let visible: Vec<&WidgetInstance> = self
            .widgets
            .iter()
            .filter(|widget| !widget.hidden)
            .collect();
        for (index, left) in visible.iter().enumerate() {
            for right in &visible[index + 1..] {
                if left.overlaps(right) {
                    return Err(invalid(
                        "widgets",
                        format!("виджеты {} и {} пересекаются", left.id, right.id),
                    ));
                }
            }
        }

        Ok(())
    }
}

/// Полная раскладка рабочего пространства.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DashboardLayout {
    /// Идентификатор активного профиля.
    pub active_profile_id: String,
    /// Профили пользователя.
    pub profiles: Vec<DashboardProfile>,
}

impl DashboardLayout {
    /// Порог из виджета «Заканчивающиеся материалы» активного профиля или обычный.
    #[must_use]
    pub fn low_stock_threshold(&self) -> LowStockThreshold {
        self.profiles
            .iter()
            .filter(|profile| profile.id == self.active_profile_id)
            .flat_map(|profile| &profile.widgets)
            .filter(|widget| widget.kind == WidgetKind::LowStock && !widget.hidden)
            .find_map(|widget| widget.settings.threshold)
            .unwrap_or_default()
    }

    /// Приводит размеры виджетов к текущим пределам их типов.
    ///
    /// Виджет, которому новый размер не помещается на прежнем месте, переносится
    /// на свободное место профиля, а если его нет — скрывается. Возвращает
    /// `true`, если раскладка изменилась и её нужно сохранить.
    pub fn fit_limits(&mut self) -> bool {
        let mut changed = false;
        for profile in &mut self.profiles {
            for index in 0..profile.widgets.len() {
                let widget = &profile.widgets[index];
                let limits = widget.kind.limits();
                let width = widget.width.clamp(limits.min_width, limits.max_width);
                let height = widget.height.clamp(limits.min_height, limits.max_height);
                if width == widget.width && height == widget.height {
                    continue;
                }
                changed = true;
                let mut probe = widget.clone();
                probe.width = width;
                probe.height = height;
                let fits = |probe: &WidgetInstance, widgets: &[WidgetInstance]| {
                    probe.column + probe.width <= GRID_COLUMNS
                        && probe.row + probe.height <= GRID_MAX_ROWS
                        && !widgets.iter().enumerate().any(|(other, widget)| {
                            other != index && !widget.hidden && probe.overlaps(widget)
                        })
                };
                if !probe.hidden && !fits(&probe, &profile.widgets) {
                    let mut placed = false;
                    'search: for row in 0..=GRID_MAX_ROWS.saturating_sub(height) {
                        for column in 0..=GRID_COLUMNS.saturating_sub(width) {
                            probe.column = column;
                            probe.row = row;
                            if fits(&probe, &profile.widgets) {
                                placed = true;
                                break 'search;
                            }
                        }
                    }
                    if !placed {
                        probe.hidden = true;
                    }
                }
                profile.widgets[index] = probe;
            }
        }
        changed
    }

    /// Проверяет всю раскладку целиком.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.profiles.is_empty() {
            return Err(invalid(
                "profiles",
                "нужен хотя бы один профиль рабочего пространства".to_owned(),
            ));
        }
        if self.profiles.len() > MAX_PROFILES {
            return Err(invalid(
                "profiles",
                format!("профилей не может быть больше {MAX_PROFILES}"),
            ));
        }

        let mut ids: HashSet<&str> = HashSet::new();
        for profile in &self.profiles {
            profile.validate()?;
            if !ids.insert(profile.id.as_str()) {
                return Err(invalid(
                    "profiles.id",
                    format!("идентификатор профиля {} повторяется", profile.id),
                ));
            }
        }

        if !self
            .profiles
            .iter()
            .any(|profile| profile.id == self.active_profile_id)
        {
            return Err(invalid(
                "active_profile_id",
                format!("профиль {} не найден", self.active_profile_id),
            ));
        }

        Ok(())
    }

    /// Раскладка по умолчанию: один профиль с виджетами из [`default_widgets`].
    ///
    /// На первом запуске сразу видны принтеры, текущие печати, то, что требует
    /// внимания, расход филамента и склад.
    #[must_use]
    pub fn default_layout() -> Self {
        let profile_id = uuid::Uuid::new_v4().to_string();
        Self {
            active_profile_id: profile_id.clone(),
            profiles: vec![DashboardProfile {
                id: profile_id,
                name: String::new(),
                position: 0,
                widgets: default_widgets(),
            }],
        }
    }

    /// Заменяет виджеты активного профиля стандартным набором.
    pub fn reset_active(&mut self) -> Result<(), DomainError> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|profile| profile.id == self.active_profile_id)
            .ok_or_else(|| {
                invalid(
                    "active_profile_id",
                    format!("профиль {} не найден", self.active_profile_id),
                )
            })?;
        profile.widgets = default_widgets();
        Ok(())
    }
}

/// Стандартный набор виджетов для нового и сброшенного профиля.
///
/// Сверху — принтеры, текущие печати и «Внимание»; ниже — расход филамента
/// и склад. Компоновка заполняет ширину без наложений.
#[must_use]
pub fn default_widgets() -> Vec<WidgetInstance> {
    vec![
        WidgetInstance::new(WidgetKind::Fleet, 0, 0),
        WidgetInstance::new(WidgetKind::ActiveJobs, 6, 0),
        WidgetInstance::new(WidgetKind::Attention, 8, 3),
        WidgetInstance::new(WidgetKind::FilamentUsage, 0, 4),
        WidgetInstance::new(WidgetKind::StockSummary, 4, 4),
        WidgetInstance::new(WidgetKind::LowStock, 8, 6),
        WidgetInstance::new(WidgetKind::MaterialBreakdown, 0, 7),
        WidgetInstance::new(WidgetKind::QuickActions, 4, 7),
    ]
}

fn validate_id(id: &str, field: &'static str) -> Result<(), DomainError> {
    if id.chars().count() > ID_MAX_CHARS || uuid::Uuid::parse_str(id).is_err() {
        return Err(invalid(
            field,
            "идентификатор должен быть UUID в каноническом виде".to_owned(),
        ));
    }
    Ok(())
}

fn unexpected_settings(kind: WidgetKind) -> DomainError {
    invalid(
        "widgets.settings",
        format!(
            "виджет {} не принимает индивидуальные настройки",
            kind.as_str()
        ),
    )
}

fn invalid(field: &'static str, reason: String) -> DomainError {
    DomainError::InvalidDashboard { field, reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widget(kind: WidgetKind, column: u16, row: u16) -> WidgetInstance {
        WidgetInstance::new(kind, column, row)
    }

    #[test]
    fn fit_limits_resizes_old_ams_and_keeps_layout_valid() {
        let mut layout = DashboardLayout::default_layout();
        let mut ams = WidgetInstance::new(WidgetKind::PrinterAms, 0, 40);
        ams.width = 8;
        ams.height = 7;
        ams.row = 41;
        layout.profiles[0].widgets.push(ams);
        assert!(layout.fit_limits());
        let ams = layout.profiles[0].widgets.last().expect("ams");
        assert_eq!((ams.width, ams.height), (5, 3));
        assert!(layout.validate().is_ok());
        assert!(!layout.fit_limits());
    }

    #[test]
    fn every_kind_round_trips_through_string() {
        for kind in WidgetKind::ALL {
            assert_eq!(WidgetKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(WidgetKind::parse("printers"), None);
    }

    #[test]
    fn every_kind_limits_are_consistent() {
        for kind in WidgetKind::ALL {
            let limits = kind.limits();
            assert!(limits.min_width <= limits.default_width);
            assert!(limits.min_height <= limits.default_height);
            assert!(limits.default_width <= limits.max_width);
            assert!(limits.default_height <= limits.max_height);
            assert!(limits.max_width <= GRID_COLUMNS);
        }
    }

    #[test]
    fn default_layout_is_valid() {
        let layout = DashboardLayout::default_layout();
        layout.validate().expect("default layout must be valid");
        assert_eq!(layout.profiles.len(), 1);
        assert_eq!(layout.active_profile_id, layout.profiles[0].id);
        assert!(layout.profiles[0].name.is_empty());
        assert_eq!(layout.profiles[0].widgets.len(), default_widgets().len());
    }

    #[test]
    fn default_widgets_do_not_overlap() {
        let widgets = default_widgets();
        for (index, left) in widgets.iter().enumerate() {
            for right in &widgets[index + 1..] {
                assert!(
                    !left.overlaps(right),
                    "{} и {} пересекаются",
                    left.id,
                    right.id
                );
            }
        }
    }

    #[test]
    fn rejects_overlapping_widgets() {
        let mut layout = DashboardLayout::default_layout();
        layout.profiles[0]
            .widgets
            .push(widget(WidgetKind::QuickActions, 0, 0));
        let error = layout.validate().expect_err("overlap must fail");
        assert!(error.to_string().contains("пересекаются"));
    }

    #[test]
    fn hidden_widgets_may_overlap() {
        let mut layout = DashboardLayout::default_layout();
        let mut hidden = widget(WidgetKind::QuickActions, 0, 0);
        hidden.hidden = true;
        layout.profiles[0].widgets.push(hidden);
        layout
            .validate()
            .expect("hidden widgets do not occupy space");
    }

    #[test]
    fn rejects_widget_outside_grid() {
        let mut layout = DashboardLayout::default_layout();
        let mut edge = widget(WidgetKind::QuickActions, 10, 0);
        edge.width = 3;
        layout.profiles[0].widgets = vec![edge];
        let error = layout.validate().expect_err("out of bounds");
        assert!(error.to_string().contains("правую"));
    }

    #[test]
    fn rejects_size_outside_kind_limits() {
        let mut wide = widget(WidgetKind::SpoolDetail, 0, 0);
        wide.width = 12;
        let error = wide.validate().expect_err("too wide");
        assert!(error.to_string().contains("ширина"));

        let mut too_short = widget(WidgetKind::StockSummary, 0, 0);
        too_short.height = 1;
        assert!(too_short.validate().is_err());
    }

    #[test]
    fn rejects_zero_size() {
        let mut zero = widget(WidgetKind::QuickActions, 0, 0);
        zero.width = 0;
        assert!(zero.validate().is_err());
    }

    #[test]
    fn rejects_unknown_widget_kind_in_json() {
        let payload = serde_json::json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "kind": "printer_status",
            "column": 0,
            "row": 0,
            "width": 3,
            "height": 2,
        });
        assert!(serde_json::from_value::<WidgetInstance>(payload).is_err());
    }

    #[test]
    fn low_stock_settings_require_a_threshold() {
        let mut widget = widget(WidgetKind::LowStock, 0, 0);
        widget.settings.threshold = None;
        assert!(widget.validate().is_err());

        widget.settings.threshold = Some(LowStockThreshold {
            value: 20.0,
            unit: ThresholdUnit::Percent,
        });
        widget.validate().expect("valid threshold");
    }

    #[test]
    fn rejects_threshold_outside_units_range() {
        for (value, unit) in [
            (120.0, ThresholdUnit::Percent),
            (25_000.0, ThresholdUnit::Grams),
        ] {
            let mut widget = widget(WidgetKind::LowStock, 0, 0);
            widget.settings.threshold = Some(LowStockThreshold { value, unit });
            assert!(
                widget.validate().is_err(),
                "порог {value} должен быть отвергнут"
            );
        }

        let mut negative = widget(WidgetKind::LowStock, 0, 0);
        negative.settings.threshold = Some(LowStockThreshold {
            value: -1.0,
            unit: ThresholdUnit::Percent,
        });
        assert!(negative.validate().is_err());
    }

    #[test]
    fn rejects_foreign_settings_for_kind() {
        let mut widget = widget(WidgetKind::StockSummary, 0, 0);
        widget.settings.threshold = Some(LowStockThreshold {
            value: 10.0,
            unit: ThresholdUnit::Percent,
        });
        assert!(widget.validate().is_err());
    }

    #[test]
    fn spool_detail_accepts_selected_spool() {
        let mut widget = widget(WidgetKind::SpoolDetail, 0, 0);
        widget.settings.spool_id = Some(uuid::Uuid::new_v4().to_string());
        widget.validate().expect("selected spool");

        widget.settings.spool_id = Some("not-a-uuid".to_owned());
        assert!(widget.validate().is_err());
    }

    #[test]
    fn spool_detail_may_have_no_selection() {
        let widget = widget(WidgetKind::SpoolDetail, 0, 0);
        widget.validate().expect("empty selection is allowed");
    }

    #[test]
    fn rejects_duplicate_widget_ids() {
        let mut layout = DashboardLayout::default_layout();
        let first = layout.profiles[0].widgets[0].clone();
        layout.profiles[0].widgets.push(first);
        assert!(layout.validate().is_err());
    }

    #[test]
    fn rejects_unknown_active_profile() {
        let mut layout = DashboardLayout::default_layout();
        layout.active_profile_id = uuid::Uuid::new_v4().to_string();
        assert!(layout.validate().is_err());
    }

    #[test]
    fn rejects_empty_layout() {
        let layout = DashboardLayout {
            active_profile_id: uuid::Uuid::new_v4().to_string(),
            profiles: Vec::new(),
        };
        assert!(layout.validate().is_err());
    }

    #[test]
    fn rejects_profile_name_with_outer_spaces_and_overlong_names() {
        let mut layout = DashboardLayout::default_layout();
        layout.profiles[0].name = " Мастерская".to_owned();
        assert!(layout.validate().is_err());

        layout.profiles[0].name = "x".repeat(PROFILE_NAME_MAX_CHARS + 1);
        assert!(layout.validate().is_err());
    }

    #[test]
    fn reset_restores_default_widgets_for_active_profile() {
        let mut layout = DashboardLayout::default_layout();
        layout.profiles[0].widgets.clear();
        layout.reset_active().expect("reset");
        assert_eq!(layout.profiles[0].widgets.len(), default_widgets().len());
        layout.validate().expect("reset layout is valid");
    }

    #[test]
    fn limits_serialize_for_the_library() {
        let json = serde_json::to_value(WidgetKind::StockSummary.limits()).expect("serializable");
        assert_eq!(json["min_width"], 4);
        assert_eq!(json["default_width"], 4);
    }

    #[test]
    fn layout_round_trips_through_json() {
        let layout = DashboardLayout::default_layout();
        let encoded = serde_json::to_string(&layout).expect("serialize");
        let decoded: DashboardLayout = serde_json::from_str(&encoded).expect("deserialize");
        assert_eq!(decoded, layout);
        decoded.validate().expect("valid");
    }

    #[test]
    fn widget_json_rejects_unknown_fields() {
        let payload = serde_json::json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "kind": "quick_actions",
            "column": 0,
            "row": 0,
            "width": 3,
            "height": 2,
            "z_index": 4,
        });
        assert!(serde_json::from_value::<WidgetInstance>(payload).is_err());
    }

    #[test]
    fn printer_widgets_require_and_validate_their_binding() {
        assert!(WidgetKind::PrinterJob.is_printer());
        assert!(!WidgetKind::StockSummary.is_printer());
        assert_eq!(WidgetKind::ALL.len(), 21);

        let mut job = WidgetInstance::new(WidgetKind::PrinterJob, 0, 0);
        assert!(
            job.validate().is_ok(),
            "visible placeholder without printer"
        );
        job.settings.printer_id = Some("not-a-uuid".into());
        assert!(job.validate().is_err());

        let mut chart = WidgetInstance::new(WidgetKind::PrinterChart, 0, 0);
        chart.settings.printer_id = Some(uuid::Uuid::new_v4().to_string());
        chart.settings.series = vec!["sensor:nozzle:actual".into(), "fan:part".into()];
        assert!(chart.validate().is_ok());
        chart.settings.series.push("BAD SERIES".into());
        assert!(chart.validate().is_err());

        let mut controls = WidgetInstance::new(WidgetKind::PrinterControls, 0, 0);
        assert_eq!(controls.settings.jog_step, Some(10));
        controls.settings.jog_step = Some(7);
        assert!(controls.validate().is_err());
        controls.settings.jog_step = Some(25);
        assert!(controls.validate().is_ok());
        controls.settings.series = vec!["progress".into()];
        assert!(controls.validate().is_err());
    }

    #[test]
    fn stock_widgets_reject_printer_settings() {
        let mut widget = WidgetInstance::new(WidgetKind::StockSummary, 0, 0);
        widget.settings.printer_id = Some(uuid::Uuid::new_v4().to_string());
        assert!(widget.validate().is_err());
        widget.settings.printer_id = None;
        widget.settings.jog_step = Some(10);
        assert!(widget.validate().is_err());
    }
}
