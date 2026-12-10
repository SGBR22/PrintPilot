/**
 * Компоновка рабочего места принтера: типы виджетов, границы и размещение.
 *
 * Та же сетка, что у главного экрана (12 колонок), но свой закрытый список
 * виджетов и свои допустимые размеры. Ядро повторно проверяет документ при
 * сохранении, поэтому клиент не может записать пересечение или размер вне
 * границ.
 */

import type { PrinterWidget, PrinterWidgetKind, PrinterWorkspace } from '$lib/api/printers';
import type { TranslationKey } from '$lib/i18n';

/** Число колонок сетки. */
export const PRINTER_GRID_COLUMNS = 12;

/** Максимальное число строк сетки: совпадает с доменным ограничением. */
export const PRINTER_GRID_MAX_ROWS = 40;

export interface WidgetLimits {
  minWidth: number;
  minHeight: number;
  maxWidth: number;
  maxHeight: number;
  defaultWidth: number;
  defaultHeight: number;
}

export interface WidgetRect {
  column: number;
  row: number;
  width: number;
  height: number;
}

export interface PrinterWidgetDefinition {
  kind: PrinterWidgetKind;
  /** Техническая подпись в шапке: моно-капс, как в остальном интерфейсе. */
  code: string;
  index: string;
  titleKey: TranslationKey;
  descriptionKey: TranslationKey;
  limits: WidgetLimits;
}

const LIMITS: Record<PrinterWidgetKind, WidgetLimits> = {
  job: { minWidth: 4, minHeight: 3, maxWidth: 12, maxHeight: 6, defaultWidth: 7, defaultHeight: 3 },
  temperatures: { minWidth: 3, minHeight: 4, maxWidth: 8, maxHeight: 6, defaultWidth: 4, defaultHeight: 4 },
  // Размер AMS закреплён: виджет повторяет корпус юнита (как и в ядре).
  ams: { minWidth: 5, minHeight: 3, maxWidth: 5, maxHeight: 3, defaultWidth: 5, defaultHeight: 3 },
  camera: { minWidth: 3, minHeight: 2, maxWidth: 8, maxHeight: 7, defaultWidth: 6, defaultHeight: 4 },
  chart: { minWidth: 4, minHeight: 3, maxWidth: 12, maxHeight: 7, defaultWidth: 6, defaultHeight: 4 },
  controls: { minWidth: 3, minHeight: 6, maxWidth: 8, maxHeight: 7, defaultWidth: 5, defaultHeight: 6 },
  fans: { minWidth: 3, minHeight: 3, maxWidth: 8, maxHeight: 6, defaultWidth: 4, defaultHeight: 3 },
  lights: { minWidth: 3, minHeight: 2, maxWidth: 6, maxHeight: 4, defaultWidth: 4, defaultHeight: 2 },
  presets: { minWidth: 3, minHeight: 3, maxWidth: 8, maxHeight: 6, defaultWidth: 4, defaultHeight: 3 },
  macros: { minWidth: 3, minHeight: 2, maxWidth: 8, maxHeight: 6, defaultWidth: 4, defaultHeight: 3 },
  info: { minWidth: 3, minHeight: 4, maxWidth: 8, maxHeight: 6, defaultWidth: 3, defaultHeight: 4 },
};

/** Виджет с единственным допустимым размером: ручка изменения размера скрыта. */
export function isFixedSize(limits: WidgetLimits): boolean {
  return limits.minWidth === limits.maxWidth && limits.minHeight === limits.maxHeight;
}

const CODES: Record<PrinterWidgetKind, string> = {
  job: 'JOB',
  temperatures: 'TEMP',
  ams: 'AMS',
  camera: 'CAM',
  chart: 'CHART',
  controls: 'CTRL',
  fans: 'FANS',
  lights: 'LIGHT',
  presets: 'HEAT',
  macros: 'MACRO',
  info: 'INFO',
};

const ORDER: readonly PrinterWidgetKind[] = [
  'job',
  'temperatures',
  'ams',
  'camera',
  'chart',
  'controls',
  'fans',
  'lights',
  'presets',
  'macros',
  'info',
];

/** Библиотека виджетов в порядке отображения. */
export const PRINTER_WIDGET_LIBRARY: readonly PrinterWidgetDefinition[] = ORDER.map((kind, index) => ({
  kind,
  code: CODES[kind],
  index: String(index + 1).padStart(2, '0'),
  titleKey: `printers.widget.${kind}.title` as TranslationKey,
  descriptionKey: `printers.widget.${kind}.description` as TranslationKey,
  limits: LIMITS[kind],
}));

/** Описание по умолчанию: библиотека непустая по построению. */
const FALLBACK_DEFINITION: PrinterWidgetDefinition = {
  kind: 'job',
  code: CODES.job,
  index: '01',
  titleKey: 'printers.widget.job.title',
  descriptionKey: 'printers.widget.job.description',
  limits: LIMITS.job,
};

/** Описание типа по идентификатору. */
export function definitionFor(kind: PrinterWidgetKind): PrinterWidgetDefinition {
  const found = PRINTER_WIDGET_LIBRARY.find((entry) => entry.kind === kind);
  return found ?? FALLBACK_DEFINITION;
}

/** Ограничивает прямоугольник допустимыми размерами и границами сетки. */
export function clampRect(rect: WidgetRect, limits: WidgetLimits): WidgetRect {
  const width = Math.min(limits.maxWidth, Math.max(limits.minWidth, Math.round(rect.width)));
  const height = Math.min(limits.maxHeight, Math.max(limits.minHeight, Math.round(rect.height)));
  const column = Math.min(PRINTER_GRID_COLUMNS - width, Math.max(0, Math.round(rect.column)));
  const row = Math.min(PRINTER_GRID_MAX_ROWS - height, Math.max(0, Math.round(rect.row)));
  return { column, row, width, height };
}

/** Пересекаются ли два прямоугольника. */
export function overlaps(left: WidgetRect, right: WidgetRect): boolean {
  return (
    left.column < right.column + right.width &&
    right.column < left.column + left.width &&
    left.row < right.row + right.height &&
    right.row < left.row + left.height
  );
}

/** Свободно ли место под прямоугольник с учётом скрытых виджетов. */
export function fits(
  workspace: PrinterWorkspace,
  id: string | null,
  rect: WidgetRect,
): boolean {
  if (rect.column + rect.width > PRINTER_GRID_COLUMNS || rect.row + rect.height > PRINTER_GRID_MAX_ROWS) {
    return false;
  }
  return !workspace.widgets.some(
    (widget) => widget.id !== id && !widget.hidden && overlaps(widget, rect),
  );
}

/** Первое свободное место для нового виджета. */
export function nextFreeRect(
  workspace: PrinterWorkspace,
  limits: WidgetLimits,
): WidgetRect | null {
  const size = clampRect({ column: 0, row: 0, width: limits.defaultWidth, height: limits.defaultHeight }, limits);
  for (let row = 0; row <= PRINTER_GRID_MAX_ROWS - size.height; row += 1) {
    for (let column = 0; column <= PRINTER_GRID_COLUMNS - size.width; column += 1) {
      const rect = { column, row, width: size.width, height: size.height };
      if (fits(workspace, null, rect)) return rect;
    }
  }
  return null;
}

/** Новый идентификатор экземпляра. */
export function newWidgetId(): string {
  if (typeof crypto !== 'undefined' && 'randomUUID' in crypto) {
    return crypto.randomUUID();
  }
  return `w-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/** Добавляет виджет, если для него есть место. */
export function addWidget(
  workspace: PrinterWorkspace,
  kind: PrinterWidgetKind,
): PrinterWorkspace {
  const definition = definitionFor(kind);
  const rect = nextFreeRect(workspace, definition.limits);
  if (!rect) return workspace;
  return {
    widgets: [
      ...workspace.widgets,
      {
        id: newWidgetId(),
        kind,
        hidden: false,
        ...rect,
        settings: kind === 'controls' ? { jog_step: 10 } : {},
      },
    ],
  };
}

/** Сохраняет настройки экземпляра (шаг джойстика, серии графика). */
export function updateWidgetSettings(
  workspace: PrinterWorkspace,
  id: string,
  settings: PrinterWidget['settings'],
): PrinterWorkspace {
  return {
    widgets: workspace.widgets.map((widget) =>
      widget.id === id ? { ...widget, settings: { ...settings } } : widget,
    ),
  };
}

/** Удаляет экземпляр. */
export function removeWidget(workspace: PrinterWorkspace, id: string): PrinterWorkspace {
  return { widgets: workspace.widgets.filter((widget) => widget.id !== id) };
}

/** Показывает или скрывает экземпляр. */
export function toggleHidden(workspace: PrinterWorkspace, id: string): PrinterWorkspace {
  return {
    widgets: workspace.widgets.map((widget) =>
      widget.id === id ? { ...widget, hidden: !widget.hidden } : widget,
    ),
  };
}

/** Показывает скрытый виджет, если он помещается на свободное место. */
export function showWidget(workspace: PrinterWorkspace, widget: PrinterWidget): PrinterWorkspace {
  const definition = definitionFor(widget.kind);
  const candidate = clampRect(widget, definition.limits);
  if (!fits(workspace, widget.id, candidate)) {
    const rect = nextFreeRect(workspace, definition.limits);
    if (!rect) return workspace;
    return {
      widgets: workspace.widgets.map((entry) =>
        entry.id === widget.id ? { ...entry, hidden: false, ...rect } : entry,
      ),
    };
  }
  return {
    widgets: workspace.widgets.map((entry) =>
      entry.id === widget.id ? { ...entry, hidden: false, ...candidate } : entry,
    ),
  };
}

/**
 * Ставит экземпляр на новое место; соседи, которые оказались под ним, сдвигаются
 * вниз (как на обзоре). Если раскладка не помещается в сетку — без изменений.
 */
export function moveWidget(
  workspace: PrinterWorkspace,
  id: string,
  rect: WidgetRect,
): PrinterWorkspace {
  const widget = workspace.widgets.find((entry) => entry.id === id);
  if (!widget) return workspace;
  const candidate = clampRect(rect, definitionFor(widget.kind).limits);
  const placed: PrinterWidget[] = [{ ...widget, ...candidate }];
  const others = workspace.widgets
    .filter((entry) => entry.id !== id && !entry.hidden)
    .sort((left, right) => left.row - right.row || left.column - right.column);
  for (const entry of others) {
    let row = entry.row;
    for (;;) {
      const blockers = placed.filter((other) => overlaps({ ...entry, row }, other));
      if (blockers.length === 0) break;
      row = Math.max(...blockers.map((other) => other.row + other.height));
    }
    if (row + entry.height > PRINTER_GRID_MAX_ROWS) return workspace;
    placed.push({ ...entry, row });
  }
  return {
    widgets: workspace.widgets.map(
      (entry) => placed.find((item) => item.id === entry.id) ?? entry,
    ),
  };
}

/** Видимые виджеты в порядке размещения (для отрисовки и тестов). */
export function visibleWidgets(workspace: PrinterWorkspace): PrinterWidget[] {
  return workspace.widgets
    .filter((widget) => !widget.hidden)
    .sort((left, right) => left.row - right.row || left.column - right.column);
}
