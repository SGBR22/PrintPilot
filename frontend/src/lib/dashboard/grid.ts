/**
 * Геометрия рабочей сетки главной страницы.
 *
 * Сетка фиксированная по числу колонок (12) и по высоте строки, а ширина
 * колонки зависит от окна. Поэтому раскладка хранится в единицах сетки:
 * изменение размера окна не двигает виджеты и не требует пересчёта координат.
 *
 * Модуль не зависит от DOM и Svelte: все правила раскладки проверяются
 * тестами, а компоненты только рисуют результат.
 */

import { GRID_COLUMNS, GRID_MAX_ROWS } from '$lib/api/types';
import type { WidgetInstance, WidgetKindInfo } from '$lib/api/types';

/** Минимальная высота рабочей области в строках. */
export const GRID_MIN_ROWS = 6;

/** Прямоугольник в единицах сетки. */
export interface GridRect {
  column: number;
  row: number;
  width: number;
  height: number;
}

/** Виджет, участвующий в раскладке. Скрытые виджеты место не занимают. */
export interface PlacedWidget extends GridRect {
  id: string;
  hidden: boolean;
}

/** Насколько подробно виджет может показать содержимое. */
export type ContentDensity = 'compact' | 'regular' | 'wide';

/** Пересекаются ли два прямоугольника сетки. */
export function rectsIntersect(a: GridRect, b: GridRect): boolean {
  return (
    a.column < b.column + b.width &&
    b.column < a.column + a.width &&
    a.row < b.row + b.height &&
    b.row < a.row + a.height
  );
}

/** Ограничивает значение диапазоном. */
export function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.min(max, Math.max(min, value));
}

/**
 * Приводит прямоугольник к границам типа виджета и сетки.
 *
 * Используется и при перетаскивании, и при изменении размера: пользователь
 * не может вытащить виджет за правый или нижний край.
 */
export function clampRect(rect: GridRect, limits: WidgetKindInfo): GridRect {
  const width = Math.round(clamp(rect.width, limits.min_width, limits.max_width));
  const height = Math.round(clamp(rect.height, limits.min_height, limits.max_height));
  const column = Math.round(clamp(rect.column, 0, GRID_COLUMNS - width));
  const maxRow = Math.max(0, GRID_MAX_ROWS - height);
  const row = Math.round(clamp(rect.row, 0, maxRow));
  return { column, row, width, height };
}

/** Прямоугольники виджетов для расчёта раскладки. */
export function toPlaced(widgets: readonly WidgetInstance[]): PlacedWidget[] {
  return widgets.map((widget) => ({
    id: widget.id,
    column: widget.column,
    row: widget.row,
    width: widget.width,
    height: widget.height,
    hidden: widget.hidden,
  }));
}

/** Свободен ли прямоугольник для видимых виджетов. */
export function isFree(rect: GridRect, placed: readonly PlacedWidget[]): boolean {
  return !placed.some((other) => !other.hidden && rectsIntersect(rect, other));
}

/**
 * Первая свободная позиция для виджета заданного размера.
 *
 * Обход сверху вниз и слева направо: новый виджет встаёт в первый разумный
 * просвет, а не в конец страницы.
 */
export function findFreeSlot(
  placed: readonly PlacedWidget[],
  width: number,
  height: number,
): { column: number; row: number } {
  const maxRow = Math.max(GRID_MIN_ROWS, boardRowCount(placed)) + height;
  for (let row = 0; row <= Math.min(maxRow, GRID_MAX_ROWS - height); row += 1) {
    for (let column = 0; column <= GRID_COLUMNS - width; column += 1) {
      if (isFree({ column, row, width, height }, placed)) return { column, row };
    }
  }
  // Место закончилось: ставим в последнюю допустимую строку, а конфликт
  // разрешит `resolveLayout` (сдвигом соседей вниз).
  return { column: 0, row: Math.max(0, GRID_MAX_ROWS - height) };
}

/** Самая нижняя занятая строка видимых виджетов. */
export function boardRowCount(placed: readonly PlacedWidget[], minRows = GRID_MIN_ROWS): number {
  const bottom = placed
    .filter((widget) => !widget.hidden)
    .reduce((max, widget) => Math.max(max, widget.row + widget.height), 0);
  return Math.max(minRows, bottom);
}

function sortByPosition(widgets: readonly PlacedWidget[]): PlacedWidget[] {
  return [...widgets].sort(
    (a, b) => a.row - b.row || a.column - b.column || a.id.localeCompare(b.id),
  );
}

/**
 * Разрешает пересечения: виджеты, оказавшиеся на чужом месте, сдвигаются вниз.
 *
 * `pinnedId` — виджет, который пользователь только что поставил или растянул:
 * он остаётся на выбранной позиции, остальные подстраиваются. Возвращает
 * `null`, если раскладка не помещается в пределы сетки.
 */
export function resolveLayout(
  widgets: readonly PlacedWidget[],
  pinnedId: string | null,
): PlacedWidget[] | null {
  // Виджет за пределами сетки — уже неверная раскладка: её нельзя ни
  // показать, ни сохранить, поэтому честнее вернуть отказ.
  if (
    widgets.some(
      (widget) => !widget.hidden && (widget.row < 0 || widget.row + widget.height > GRID_MAX_ROWS),
    )
  ) {
    return null;
  }

  const pinned = pinnedId ? widgets.find((widget) => widget.id === pinnedId) : undefined;
  const pinnedIsVisible = pinned !== undefined && !pinned.hidden;
  const placed: PlacedWidget[] = pinnedIsVisible ? [{ ...pinned }] : [];

  for (const widget of sortByPosition(widgets)) {
    if (widget.id === pinnedId) continue;
    if (widget.hidden) continue;

    let row = widget.row;
    let guard = 0;
    while (!isFree({ ...widget, row }, placed) && guard < GRID_MAX_ROWS) {
      const blockers = placed.filter(
        (other) => !other.hidden && rectsIntersect({ ...widget, row }, other),
      );
      row = Math.max(...blockers.map((other) => other.row + other.height));
      guard += 1;
    }
    if (row + widget.height > GRID_MAX_ROWS) return null;
    placed.push({ ...widget, row });
  }

  return widgets.map((widget) => {
    if (widget.hidden) return { ...widget };
    const resolved = placed.find((item) => item.id === widget.id);
    return resolved ? { ...widget, row: resolved.row, column: resolved.column } : { ...widget };
  });
}

/**
 * Подтягивает виджеты вверх в свободное место.
 *
 * Пиннированный виджет не двигается: пользователь сам выбрал его позицию.
 * Остальные заполняют пустоты, поэтому страница не «расползается» вниз.
 */
export function compactLayout(
  widgets: readonly PlacedWidget[],
  pinnedId: string | null,
): PlacedWidget[] {
  const result = widgets.map((widget) => ({ ...widget }));
  const ordered = sortByPosition(result);

  for (const widget of ordered) {
    if (widget.hidden || widget.id === pinnedId) continue;
    let { row } = widget;
    while (row > 0) {
      const candidate = { ...widget, row: row - 1 };
      const others = result.filter((other) => other.id !== widget.id);
      if (!isFree(candidate, others)) break;
      row -= 1;
    }
    widget.row = row;
    const entry = result.find((item) => item.id === widget.id);
    if (entry) entry.row = row;
  }

  return result;
}

/**
 * Перемещает и/или растягивает виджет.
 *
 * Возвращает `null`, если после сдвига соседей раскладка перестала помещаться:
 * вызывающий код оставляет прежнее состояние, поэтому «прыжок в неизвестность»
 * исключён.
 */
export function applyRect(
  widgets: readonly WidgetInstance[],
  id: string,
  target: GridRect,
  limits: WidgetKindInfo,
): WidgetInstance[] | null {
  const widget = widgets.find((item) => item.id === id);
  if (!widget) return null;

  const rect = clampRect(target, limits);
  const candidates: PlacedWidget[] = widgets.map((item) =>
    item.id === id
      ? {
          id: item.id,
          column: rect.column,
          row: rect.row,
          width: rect.width,
          height: rect.height,
          hidden: item.hidden,
        }
      : {
          id: item.id,
          column: item.column,
          row: item.row,
          width: item.width,
          height: item.height,
          hidden: item.hidden,
        },
  );

  const resolved = resolveLayout(candidates, id);
  if (!resolved) return null;
  const compacted = compactLayout(resolved, id);

  return widgets.map((item) => {
    const next = compacted.find((entry) => entry.id === item.id);
    if (!next) return item;
    return {
      ...item,
      column: next.column,
      row: next.row,
      width: item.id === id ? rect.width : item.width,
      height: item.id === id ? rect.height : item.height,
    };
  });
}

/**
 * Насколько подробным может быть содержимое при таких размерах.
 *
 * Виджет не масштабирует интерфейс: компактный вариант оставляет главный
 * показатель, широкий — добавляет расшифровку и подписи.
 */
export function contentDensity(width: number, height: number): ContentDensity {
  if (width >= 6 && height >= 3) return 'wide';
  if (width <= 3 || height <= 2) return 'compact';
  return 'regular';
}

/** Размер ячейки в узком окне, где колонок меньше двенадцати. */
export const CELL_WIDTH = 96;
export const ROW_HEIGHT = 80;
/** Меньше колонок не делаем: иначе широкие виджеты пришлось бы сжимать. */
export const MIN_VISIBLE_COLUMNS = 4;

/** Двенадцать колонок занимают всю ширину окна; предел — для сверхшироких экранов. */
export const CELL_MIN_WIDTH = 80;
export const CELL_MAX_WIDTH = 200;
/** Строка растёт вслед за колонкой, но слабее: иначе карточки пустеют по высоте. */
const ROW_MAX_GROWTH = 1.15;

/** Сколько колонок фиксированной ширины помещается в доступную ширину. */
export function columnsForWidth(width: number, gap: number, maxColumns = GRID_COLUMNS): number {
  return gridMetrics(width, gap, maxColumns).columns;
}

/** Колонки и ширина ячейки для доступной ширины. */
export function gridMetrics(
  width: number,
  gap: number,
  maxColumns = GRID_COLUMNS,
): { columns: number; cell: number; row: number } {
  const full = (width - gap * (maxColumns - 1)) / maxColumns;
  if (full >= CELL_MIN_WIDTH) {
    const cell = Math.floor(Math.min(CELL_MAX_WIDTH, full));
    return { columns: maxColumns, cell, row: Math.round(ROW_HEIGHT * clamp(cell / 112, 1, ROW_MAX_GROWTH)) };
  }
  const fit = Math.floor((width + gap) / (CELL_WIDTH + gap));
  return { columns: Math.round(clamp(fit, MIN_VISIBLE_COLUMNS, maxColumns)), cell: CELL_WIDTH, row: ROW_HEIGHT };
}

/**
 * Закрывает просветы между виджетами только для показа: виджеты поднимаются
 * вверх и дорастают до свободного места в пределах своего вида. Сохранённая
 * раскладка не меняется, при редактировании просветы видны как есть.
 */
export function fillGaps<T extends GridRect & { id: string; hidden: boolean }>(
  widgets: readonly T[],
  columns: number,
  limitsOf: (widget: T) => SizeLimits,
): T[] {
  const rows = new Map(compactLayout(widgets as unknown as PlacedWidget[], null).map((item) => [item.id, item.row]));
  const start = widgets.map((widget) => ({ ...widget, row: rows.get(widget.id) ?? widget.row }));
  const visible = start.filter((widget) => !widget.hidden);
  const limits = new Map(visible.map((widget) => [widget.id, limitsOf(widget)]));
  const bottom = Math.max(0, ...visible.map((widget) => widget.row + widget.height));

  let best = growAll(visible, columns, bottom, limits);
  let holes = emptyCells(best, columns, bottom);
  // Просвет, куда никто не дорос, часто закрывается, если сосед уступит один ряд.
  for (let round = 0; round < 6 && holes > 0; round += 1) {
    let better: T[] | null = null;
    for (const widget of best) {
      const { minWidth, minHeight } = limits.get(widget.id)!;
      const { row, column, width, height } = widget;
      const trims: Partial<GridRect>[] = [
        ...(height > minHeight ? [{ height: height - 1 }, { row: row + 1, height: height - 1 }] : []),
        ...(width > minWidth ? [{ width: width - 1 }, { column: column + 1, width: width - 1 }] : []),
      ];
      for (const trim of trims) {
        // Уступивший растёт последним, иначе он сразу займёт место обратно.
        const trial = [...best.filter((item) => item !== widget), { ...widget, ...trim }];
        const grown = growAll(trial, columns, bottom, limits);
        const left = emptyCells(grown, columns, bottom);
        if (left < holes) {
          holes = left;
          better = grown;
        }
      }
    }
    if (!better) break;
    best = better;
  }
  return start.map((widget) => best.find((item) => item.id === widget.id) ?? widget);
}

/** Пределы размера виджета в ячейках. */
export interface SizeLimits {
  minWidth: number;
  minHeight: number;
  maxWidth: number;
  maxHeight: number;
}

function emptyCells(widgets: readonly GridRect[], columns: number, bottom: number): number {
  return columns * bottom - widgets.reduce((sum, widget) => sum + widget.width * widget.height, 0);
}

/** Каждый виджет по очереди растёт вправо, влево, вниз и вверх, пока место свободно. */
function growAll<T extends GridRect & { id: string }>(
  source: readonly T[],
  columns: number,
  bottom: number,
  limits: ReadonlyMap<string, SizeLimits>,
): T[] {
  const widgets = source.map((widget) => ({ ...widget }));
  for (const widget of widgets) {
    const max = limits.get(widget.id)!;
    const steps: GridRect[] = [
      { column: 0, row: 0, width: 1, height: 0 },
      { column: -1, row: 0, width: 1, height: 0 },
      { column: 0, row: 0, width: 0, height: 1 },
      { column: 0, row: -1, width: 0, height: 1 },
    ];
    for (const step of steps) {
      for (;;) {
        const next = {
          column: widget.column + step.column,
          row: widget.row + step.row,
          width: widget.width + step.width,
          height: widget.height + step.height,
        };
        if (
          next.column < 0 ||
          next.row < 0 ||
          next.column + next.width > columns ||
          next.row + next.height > bottom ||
          next.width > max.maxWidth ||
          next.height > max.maxHeight ||
          widgets.some((other) => other !== widget && rectsIntersect(next, other))
        )
          break;
        Object.assign(widget, next);
      }
    }
  }
  return widgets;
}

/**
 * Раскладка только для отображения в узком окне.
 *
 * Виджеты сохраняют размер и порядок чтения (сверху вниз, слева направо) и
 * встают в первое свободное место сетки из `columns` колонок. Результат не
 * сохраняется: при возврате к полной ширине видны исходные координаты.
 */
export function reflowForColumns<T extends GridRect & { id: string; hidden: boolean }>(
  widgets: readonly T[],
  columns: number,
  maxColumns = GRID_COLUMNS,
): T[] {
  if (columns >= maxColumns) return widgets.map((widget) => ({ ...widget }));
  const placed: PlacedWidget[] = [];
  const result = new Map<string, T>();
  for (const widget of sortByPosition(widgets as readonly PlacedWidget[]) as unknown as T[]) {
    if (widget.hidden) {
      result.set(widget.id, { ...widget });
      continue;
    }
    const width = Math.min(widget.width, columns);
    let slot = { column: 0, row: 0 };
    // Ищем без верхней границы: в узком окне страница просто становится длиннее.
    search: for (let row = 0; ; row += 1) {
      for (let column = 0; column <= columns - width; column += 1) {
        if (isFree({ column, row, width, height: widget.height }, placed)) {
          slot = { column, row };
          break search;
        }
      }
    }
    placed.push({ id: widget.id, hidden: false, ...slot, width, height: widget.height });
    result.set(widget.id, { ...widget, ...slot, width });
  }
  return widgets.map((widget) => result.get(widget.id) as T);
}
