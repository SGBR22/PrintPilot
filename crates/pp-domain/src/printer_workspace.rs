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
    /// Макросы, объявленные в прошивке.
    Macros,
    /// Паспорт принтера: модель, прошивка, адрес, последний отчёт.
    Info,
}

impl PrinterWidgetKind {
    /// Все типы в порядке библиотеки.
    pub const ALL: [Self; 10] = [
        Self::Job,
        Self::Temperatures,
        Self::Ams,
        Self::Camera,
        Self::Chart,
        Self::Controls,
        Self::Fans,
        Self::Lights,
        Self::Macros,
        Self::Info,
    ];

    /// Допустимые размеры типа.
    #[must_use]
    pub const fn limits(self) -> PrinterWidgetLimits {
        match self {
            Self::Job => limits(4, 2, 12, 6, 7, 3),
            Self::Temperatures => limits(3, 2, 8, 5, 4, 3),
            Self::Ams => limits(3, 2, 8, 7, 5, 3),
            Self::Camera => limits(3, 2, 8, 7, 6, 4),
            Self::Chart => limits(4, 3, 12, 7, 6, 4),
            Self::Controls => limits(3, 2, 8, 6, 5, 3),
            Self::Fans => limits(3, 2, 8, 6, 4, 3),
            Self::Lights => limits(3, 2, 6, 4, 4, 2),
            Self::Macros => limits(3, 2, 8, 6, 4, 3),
            Self::Info => limits(3, 2, 8, 6, 3, 3),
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
            Self::Macros => "macros",
            Self::Info => "info",
        }
    }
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
        }
    }

    fn validate(&self) -> Result<(), DomainError> {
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
/// Версия 2 добавила виджеты вентиляторов и подсветки; старые документы
/// читаются как версия 1 и дополняются сервисом без потери позиций.
pub const PRINTER_WORKSPACE_VERSION: u32 = 2;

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
                PrinterWidget::new(PrinterWidgetKind::Camera, 0, 3),
                PrinterWidget::new(PrinterWidgetKind::Chart, 6, 3),
                PrinterWidget::new(PrinterWidgetKind::Temperatures, 0, 7),
                PrinterWidget::new(PrinterWidgetKind::Ams, 4, 7),
                PrinterWidget::new(PrinterWidgetKind::Info, 9, 7),
                PrinterWidget::new(PrinterWidgetKind::Fans, 0, 10),
                PrinterWidget::new(PrinterWidgetKind::Lights, 4, 10),
                macros,
            ],
        }
    }

    /// Дополняет документ прошлой версии новыми виджетами.
    ///
    /// Позиции и скрытость существующих виджетов не меняются: новые блоки
    /// ставятся на свободные места. Возвращает `true`, если документ изменён.
    pub fn upgrade(&mut self) -> bool {
        if self.version >= PRINTER_WORKSPACE_VERSION {
            return false;
        }
        for kind in [PrinterWidgetKind::Fans, PrinterWidgetKind::Lights] {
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
        let workspace: PrinterWorkspace = serde_json::from_str(json).expect("legacy layout");
        assert_eq!(workspace.version, 1);
        workspace.validate().expect("legacy layout is valid");
    }

    #[test]
    fn upgrade_adds_new_widgets_once_and_keeps_existing_positions() {
        let mut workspace = PrinterWorkspace {
            version: 1,
            widgets: vec![PrinterWidget::new(PrinterWidgetKind::Job, 0, 0)],
        };
        assert!(workspace.upgrade());
        assert_eq!(workspace.version, PRINTER_WORKSPACE_VERSION);
        assert_eq!(workspace.widgets.len(), 3);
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
}
