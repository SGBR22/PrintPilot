//! Модульная компоновка рабочего места принтера.
//!
//! Контракт раскладки такой же строгий, как у главного экрана: виджет не
//! выходит за границы сетки, виджеты не пересекаются, у каждого типа свои
//! допустимые размеры. Проверка выполняется и при сохранении из интерфейса,
//! и при чтении повреждённой записи из базы.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Число колонок сетки рабочего места принтера.
pub const PRINTER_GRID_COLUMNS: u16 = 12;

/// Максимальное число строк сетки: защита от «ползущей» раскладки.
pub const PRINTER_GRID_MAX_ROWS: u16 = 40;

/// Сколько экземпляров виджетов допускается на рабочем месте.
pub const PRINTER_WIDGETS_MAX: usize = 14;

/// Ограничение длины идентификатора экземпляра (UUID в каноническом виде).
const WIDGET_ID_MAX_CHARS: usize = 36;

/// Допустимые размеры типа виджета в единицах сетки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrinterWidgetLimits {
    pub min_width: u16,
    pub min_height: u16,
    pub max_width: u16,
    pub max_height: u16,
    pub default_width: u16,
    pub default_height: u16,
}

const fn limits(
    min_width: u16,
    min_height: u16,
    max_width: u16,
    max_height: u16,
    default_width: u16,
    default_height: u16,
) -> PrinterWidgetLimits {
    PrinterWidgetLimits {
        min_width,
        min_height,
        max_width,
        max_height,
        default_width,
        default_height,
    }
}

/// Тип виджета рабочего места принтера. Список закрытый.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrinterWidgetKind {
    /// Задание, состояние и прогресс.
    Job,
    /// Температуры сопла, стола и камеры.
    Temperatures,
    /// Система автоматической подачи материала.
    Ams,
    /// Кадр с камеры принтера.
    Camera,
    /// Графики температур и прогресса за сессию.
    Chart,
    /// Элементы управления печатью и механике.
    Controls,
    /// Вентиляторы, о которых сообщает принтер.
    Fans,
    /// Узлы подсветки, о которых сообщает принтер.
    Lights,
    /// Пресеты прогрева по материалам с редактированием.
    Presets,
    /// Макросы, объявленные в прошивке.
    Macros,
    /// Паспорт принтера: модель, прошивка, адрес, последний отчёт.
    Info,
}

impl PrinterWidgetKind {
    /// Все типы в порядке библиотеки.
    pub const ALL: [Self; 11] = [
        Self::Job,
        Self::Temperatures,
        Self::Ams,
        Self::Camera,
        Self::Chart,
        Self::Controls,
        Self::Fans,
        Self::Lights,
        Self::Presets,
        Self::Macros,
        Self::Info,
    ];

    /// Допустимые размеры типа.
    #[must_use]
    pub const fn limits(self) -> PrinterWidgetLimits {
        match self {
            Self::Job => limits(4, 3, 12, 6, 7, 3),
            Self::Temperatures => limits(3, 4, 8, 6, 4, 4),
            // Размер AMS закреплён: виджет повторяет корпус юнита и не растягивается.
            Self::Ams => limits(5, 3, 5, 3, 5, 3),
            Self::Camera => limits(3, 2, 8, 7, 6, 4),
            Self::Chart => limits(4, 3, 12, 7, 6, 4),
            Self::Controls => limits(3, 6, 8, 7, 5, 6),
            Self::Fans => limits(3, 3, 8, 6, 4, 3),
            Self::Lights => limits(3, 2, 6, 4, 4, 2),
            Self::Presets => limits(3, 3, 8, 6, 4, 3),
            Self::Macros => limits(3, 2, 8, 6, 4, 3),
            Self::Info => limits(3, 4, 8, 6, 3, 4),
        }
    }

    /// Стабильное строковое представление для API и базы.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Job => "job",
            Self::Temperatures => "temperatures",
            Self::Ams => "ams",
            Self::Camera => "camera",
            Self::Chart => "chart",
            Self::Controls => "controls",
            Self::Fans => "fans",
            Self::Lights => "lights",
            Self::Presets => "presets",
            Self::Macros => "macros",
            Self::Info => "info",
        }
    }
}

/// Индивидуальные настройки экземпляра виджета.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterWidgetSettings {
    /// Шаг джойстика и плашки стола, мм.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jog_step: Option<u16>,
    /// Выбранные серии графика; пусто — набор по умолчанию.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<String>,
}

impl PrinterWidgetSettings {
    fn is_empty(&self) -> bool {
        self.jog_step.is_none() && self.series.is_empty()
    }

    fn validate(&self, kind: PrinterWidgetKind) -> Result<(), DomainError> {
        match kind {
            PrinterWidgetKind::Controls => {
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
            PrinterWidgetKind::Chart => {
                if self.jog_step.is_some() {
                    return Err(unexpected_settings(kind));
                }
                if self.series.len() > 24 {
                    return Err(invalid(
                        "widgets.settings.series",
                        "на графике допустимо не более 24 серий".to_owned(),
                    ));
                }
                let mut seen = HashSet::new();
                for series in &self.series {
                    let valid = !series.is_empty()
                        && series.len() <= 64
                        && series.bytes().all(|byte| {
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
                    if !seen.insert(series.as_str()) {
                        return Err(invalid(
                            "widgets.settings.series",
                            "серия графика повторяется".to_owned(),
                        ));
                    }
                }
            }
            _ if !self.is_empty() => return Err(unexpected_settings(kind)),
            _ => {}
        }
        Ok(())
    }
}

fn unexpected_settings(kind: PrinterWidgetKind) -> DomainError {
    invalid(
        "widgets.settings",
        format!("виджет {} не принимает такие настройки", kind.as_str()),
    )
}

/// Экземпляр виджета на сетке.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterWidget {
    /// Уникальный идентификатор экземпляра (UUID v4).
    pub id: String,
    /// Тип виджета.
    pub kind: PrinterWidgetKind,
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
    pub settings: PrinterWidgetSettings,
}

impl PrinterWidget {
    /// Новый экземпляр в указанной точке с размерами по умолчанию.
    #[must_use]
    pub fn new(kind: PrinterWidgetKind, column: u16, row: u16) -> Self {
        let limits = kind.limits();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            column,
            row,
            width: limits.default_width,
            height: limits.default_height,
            hidden: false,
            settings: Default::default(),
        }
    }

    fn validate(&self) -> Result<(), DomainError> {
        self.settings.validate(self.kind)?;
        if self.id.is_empty()
            || self.id.len() > WIDGET_ID_MAX_CHARS
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(invalid(
                "widgets.id",
                "некорректный идентификатор виджета".to_owned(),
            ));
        }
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
        if self.column + self.width > PRINTER_GRID_COLUMNS {
            return Err(invalid(
                "widgets.column",
                "виджет выходит за правую границу сетки".to_owned(),
            ));
        }
        if self.row + self.height > PRINTER_GRID_MAX_ROWS {
            return Err(invalid(
                "widgets.row",
                "виджет выходит за нижнюю границу сетки".to_owned(),
            ));
        }
        Ok(())
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.column < other.column + other.width
            && other.column < self.column + self.width
            && self.row < other.row + other.height
            && other.row < self.row + self.height
    }
}

/// Текущая версия документа компоновки.
///
/// Версия 2 добавила вентиляторы и подсветку, версия 3 — настройки виджетов
/// (шаг джойстика, серии графиков). Старые документы дополняются сервисом.
pub const PRINTER_WORKSPACE_VERSION: u32 = 4;

/// Документ компоновки рабочего места.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterWorkspace {
    /// Версия документа; отсутствует в документах 0.2.3.
    #[serde(default = "legacy_version")]
    pub version: u32,
    pub widgets: Vec<PrinterWidget>,
}

/// Версия документа, сохранённого до появления поля.
const fn legacy_version() -> u32 {
    1
}

impl Default for PrinterWorkspace {
    fn default() -> Self {
        Self::default_layout()
    }
}

impl PrinterWorkspace {
    /// Компоновка по умолчанию: задание и управление сверху, камера и график
    /// в центре, температуры, AMS и паспорт ниже, вентиляторы и подсветка —
    /// отдельными блоками.
    #[must_use]
    pub fn default_layout() -> Self {
        let mut macros = PrinterWidget::new(PrinterWidgetKind::Macros, 8, 10);
        macros.hidden = true;
        Self {
            version: PRINTER_WORKSPACE_VERSION,
            widgets: vec![
                PrinterWidget::new(PrinterWidgetKind::Job, 0, 0),
                PrinterWidget::new(PrinterWidgetKind::Controls, 7, 0),
                PrinterWidget::new(PrinterWidgetKind::Camera, 0, 6),
                PrinterWidget::new(PrinterWidgetKind::Chart, 6, 6),
                PrinterWidget::new(PrinterWidgetKind::Temperatures, 0, 10),
                PrinterWidget::new(PrinterWidgetKind::Ams, 4, 10),
                PrinterWidget::new(PrinterWidgetKind::Info, 9, 10),
                PrinterWidget::new(PrinterWidgetKind::Fans, 0, 14),
                PrinterWidget::new(PrinterWidgetKind::Lights, 4, 13),
                PrinterWidget::new(PrinterWidgetKind::Presets, 8, 14),
                macros,
            ],
        }
    }

    /// Дополняет документ прошлой версии новыми виджетами.
    ///
    /// Позиции и скрытость существующих виджетов не меняются: новые блоки
    /// ставятся на свободные места. Возвращает `true`, если документ изменён.
    pub fn upgrade(&mut self) -> bool {
        let fitted = self.fit_limits();
        if self.version >= PRINTER_WORKSPACE_VERSION {
            return fitted;
        }
        // Новый тип добавляется только документам старше версии, в которой он
        // появился: удалённый пользователем виджет не возвращается.
        for (kind, since) in [
            (PrinterWidgetKind::Fans, 3),
            (PrinterWidgetKind::Lights, 3),
            (PrinterWidgetKind::Presets, 4),
        ] {
            if self.version >= since {
                continue;
            }
            if self.widgets.iter().any(|widget| widget.kind == kind) {
                continue;
            }
            if self.widgets.len() >= PRINTER_WIDGETS_MAX {
                break;
            }
            if let Some((column, row)) = self.free_position(kind.limits()) {
                self.widgets.push(PrinterWidget::new(kind, column, row));
            }
        }
        self.version = PRINTER_WORKSPACE_VERSION;
        true
    }

    /// Приводит размеры виджетов к текущим пределам их типов.
    ///
    /// Пределы меняются между версиями (например, AMS стал фиксированным).
    /// Виджет, которому новый размер не помещается на прежнем месте,
    /// переносится на свободное место, а если его нет — скрывается: старая
    /// раскладка не должна становиться недопустимой.
    fn fit_limits(&mut self) -> bool {
        let mut changed = false;
        for index in 0..self.widgets.len() {
            let widget = &self.widgets[index];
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
            let fits = |probe: &PrinterWidget, widgets: &[PrinterWidget]| {
                probe.column + probe.width <= PRINTER_GRID_COLUMNS
                    && probe.row + probe.height <= PRINTER_GRID_MAX_ROWS
                    && !widgets.iter().enumerate().any(|(other, widget)| {
                        other != index && !widget.hidden && probe.overlaps(widget)
                    })
            };
            if !probe.hidden && !fits(&probe, &self.widgets) {
                let mut placed = false;
                'search: for row in 0..=PRINTER_GRID_MAX_ROWS.saturating_sub(height) {
                    for column in 0..=PRINTER_GRID_COLUMNS.saturating_sub(width) {
                        probe.column = column;
                        probe.row = row;
                        if fits(&probe, &self.widgets) {
                            placed = true;
                            break 'search;
                        }
                    }
                }
                if !placed {
                    probe.hidden = true;
                }
            }
            self.widgets[index] = probe;
        }
        changed
    }

    /// Ищет свободный прямоугольник под виджет с заданными размерами.
    fn free_position(&self, limits: PrinterWidgetLimits) -> Option<(u16, u16)> {
        let mut probe = PrinterWidget::new(PrinterWidgetKind::Job, 0, 0);
        probe.width = limits.default_width;
        probe.height = limits.default_height;
        for row in 0..=PRINTER_GRID_MAX_ROWS.saturating_sub(probe.height) {
            for column in 0..=PRINTER_GRID_COLUMNS.saturating_sub(probe.width) {
                probe.column = column;
                probe.row = row;
                let conflicts = self
                    .widgets
                    .iter()
                    .filter(|widget| !widget.hidden)
                    .any(|widget| probe.overlaps(widget));
                if !conflicts {
                    return Some((column, row));
                }
            }
        }
        None
    }

    /// Проверяет документ целиком.
    ///
    /// # Errors
    ///
    /// Возвращает [`DomainError::InvalidPrinterWorkspace`], если виджетов
    /// слишком много, их идентификаторы повторяются или виджеты пересекаются.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.version == 0 || self.version > PRINTER_WORKSPACE_VERSION {
            return Err(invalid(
                "version",
                format!("поддерживается версия документа 1–{PRINTER_WORKSPACE_VERSION}"),
            ));
        }
        if self.widgets.is_empty() {
            return Err(invalid("widgets", "нужен хотя бы один виджет".to_owned()));
        }
        if self.widgets.len() > PRINTER_WIDGETS_MAX {
            return Err(invalid(
                "widgets",
                format!("допустимо не более {PRINTER_WIDGETS_MAX} виджетов"),
            ));
        }
        let mut ids = HashSet::with_capacity(self.widgets.len());
        let mut kinds = HashSet::with_capacity(self.widgets.len());
        for widget in &self.widgets {
            widget.validate()?;
            if !ids.insert(widget.id.as_str()) {
                return Err(invalid(
                    "widgets.id",
                    "идентификаторы виджетов повторяются".to_owned(),
                ));
            }
            if !kinds.insert(widget.kind) {
                return Err(invalid(
                    "widgets.kind",
                    format!("виджет {} уже добавлен", widget.kind.as_str()),
                ));
            }
        }
        let visible: Vec<&PrinterWidget> = self
            .widgets
            .iter()
            .filter(|widget| !widget.hidden)
            .collect();
        for (index, widget) in visible.iter().enumerate() {
            for other in &visible[index + 1..] {
                if widget.overlaps(other) {
                    return Err(invalid(
                        "widgets",
                        format!(
                            "виджеты {} и {} пересекаются",
                            widget.kind.as_str(),
                            other.kind.as_str()
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn invalid(field: &'static str, reason: String) -> DomainError {
    DomainError::InvalidPrinterWorkspace { field, reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_is_valid_and_covers_all_kinds() {
        let workspace = PrinterWorkspace::default_layout();
        workspace.validate().expect("default layout");
        assert_eq!(workspace.version, PRINTER_WORKSPACE_VERSION);
        assert_eq!(workspace.widgets.len(), PrinterWidgetKind::ALL.len());
        let present: HashSet<_> = workspace.widgets.iter().map(|widget| widget.kind).collect();
        for kind in PrinterWidgetKind::ALL {
            assert!(present.contains(&kind), "kind {kind:?} missing");
        }
    }

    #[test]
    fn legacy_document_reads_as_version_one() {
        let json = r#"{"widgets":[
            {"id":"a","kind":"job","column":0,"row":0,"width":7,"height":3},
            {"id":"b","kind":"controls","column":7,"row":0,"width":5,"height":3}
        ]}"#;
        let mut workspace: PrinterWorkspace = serde_json::from_str(json).expect("legacy layout");
        assert_eq!(workspace.version, 1);
        // Старые размеры меньше нынешних минимумов: чтение поднимает их.
        assert!(workspace.upgrade());
        workspace
            .validate()
            .expect("upgraded legacy layout is valid");
        let controls = workspace
            .widgets
            .iter()
            .find(|widget| widget.kind == PrinterWidgetKind::Controls)
            .expect("controls kept");
        assert_eq!(
            controls.height,
            PrinterWidgetKind::Controls.limits().min_height
        );
    }

    #[test]
    fn upgrade_fits_old_ams_size_without_overlap() {
        let mut ams = PrinterWidget::new(PrinterWidgetKind::Ams, 0, 0);
        ams.width = 3;
        ams.height = 2;
        let neighbour = PrinterWidget::new(PrinterWidgetKind::Info, 3, 0);
        let mut workspace = PrinterWorkspace {
            version: PRINTER_WORKSPACE_VERSION,
            widgets: vec![ams, neighbour],
        };
        assert!(workspace.upgrade());
        let ams = &workspace.widgets[0];
        assert_eq!((ams.width, ams.height), (5, 3));
        // На прежнем месте AMS задел бы соседа, поэтому он перенесён.
        assert!(!ams.overlaps(&workspace.widgets[1]));
        assert!(workspace.validate().is_ok());
        assert!(!workspace.upgrade());
    }

    #[test]
    fn upgrade_adds_new_widgets_once_and_keeps_existing_positions() {
        let mut workspace = PrinterWorkspace {
            version: 1,
            widgets: vec![PrinterWidget::new(PrinterWidgetKind::Job, 0, 0)],
        };
        assert!(workspace.upgrade());
        assert_eq!(workspace.version, PRINTER_WORKSPACE_VERSION);
        assert_eq!(workspace.widgets.len(), 4);
        assert_eq!(workspace.widgets[0].kind, PrinterWidgetKind::Job);
        assert_eq!(
            workspace
                .widgets
                .iter()
                .filter(|widget| widget.kind == PrinterWidgetKind::Fans)
                .count(),
            1
        );
        workspace.validate().expect("upgraded layout");
        assert!(!workspace.upgrade(), "upgrade is idempotent");
    }

    #[test]
    fn version_three_gets_presets_but_not_removed_fans() {
        let mut workspace = PrinterWorkspace {
            version: 3,
            widgets: vec![PrinterWidget::new(PrinterWidgetKind::Job, 0, 0)],
        };
        assert!(workspace.upgrade());
        let kinds: Vec<_> = workspace.widgets.iter().map(|widget| widget.kind).collect();
        assert_eq!(kinds, [PrinterWidgetKind::Job, PrinterWidgetKind::Presets]);
    }

    #[test]
    fn future_document_version_is_rejected() {
        let mut workspace = PrinterWorkspace::default_layout();
        workspace.version = PRINTER_WORKSPACE_VERSION + 1;
        assert!(workspace.validate().is_err());
    }

    #[test]
    fn overlapping_widgets_are_rejected() {
        let mut workspace = PrinterWorkspace::default_layout();
        let camera = workspace
            .widgets
            .iter_mut()
            .find(|widget| widget.kind == PrinterWidgetKind::Camera)
            .expect("camera");
        camera.column = 0;
        camera.row = 0;
        camera.width = 4;
        camera.height = 3;
        let error = workspace.validate().expect_err("overlap");
        assert_eq!(error.code(), "validation_error");
    }

    #[test]
    fn duplicate_kind_and_foreign_size_are_rejected() {
        let mut workspace = PrinterWorkspace::default_layout();
        let mut extra = PrinterWidget::new(PrinterWidgetKind::Job, 0, 20);
        extra.width = 12;
        workspace.widgets.push(extra);
        assert!(workspace.validate().is_err());

        let mut workspace = PrinterWorkspace::default_layout();
        workspace.widgets[0].width = 1;
        assert!(workspace.validate().is_err());
    }

    #[test]
    fn hidden_widgets_may_share_space_but_still_validate() {
        let mut workspace = PrinterWorkspace::default_layout();
        let macros = workspace
            .widgets
            .iter_mut()
            .find(|widget| widget.kind == PrinterWidgetKind::Macros)
            .expect("macros");
        macros.column = 0;
        macros.row = 0;
        macros.hidden = true;
        workspace
            .validate()
            .expect("hidden widget does not conflict");
    }

    #[test]
    fn widget_settings_are_validated_by_kind() {
        let mut controls = PrinterWidget::new(PrinterWidgetKind::Controls, 0, 0);
        assert!(controls.validate().is_ok(), "default step is optional");
        controls.settings.jog_step = Some(10);
        assert!(controls.validate().is_ok());
        controls.settings.jog_step = Some(7);
        assert!(controls.validate().is_err());
        controls.settings.jog_step = Some(10);
        controls.settings.series = vec!["progress".into()];
        assert!(controls.validate().is_err());

        let mut chart = PrinterWidget::new(PrinterWidgetKind::Chart, 0, 0);
        chart.settings.series = vec!["sensor:nozzle:actual".into(), "fan:part".into()];
        assert!(chart.validate().is_ok());
        chart.settings.series.push("sensor:nozzle:actual".into());
        assert!(chart.validate().is_err());
        chart.settings.series = vec!["BAD".into()];
        assert!(chart.validate().is_err());

        let mut job = PrinterWidget::new(PrinterWidgetKind::Job, 0, 0);
        job.settings.jog_step = Some(10);
        assert!(job.validate().is_err());
    }

    #[test]
    fn version_two_upgrade_only_bumps_version() {
        let mut workspace = PrinterWorkspace::default_layout();
        workspace.version = 2;
        assert!(workspace.upgrade());
        assert_eq!(workspace.version, PRINTER_WORKSPACE_VERSION);
        assert_eq!(workspace.widgets.len(), PrinterWidgetKind::ALL.len());
        workspace.validate().expect("upgraded v2");
        assert!(!workspace.upgrade());
    }
}
