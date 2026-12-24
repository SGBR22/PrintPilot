import { describe, expect, it } from 'vitest';

import { DEFAULT_KIND_LIMITS } from '$lib/api/types';
import type { WidgetInstance, WidgetKind } from '$lib/api/types';
import {
  columnsForWidth,
  fillGaps,
  gridMetrics,
  reflowForColumns,
  applyRect,
  boardRowCount,
  clampRect,
  compactLayout,
  contentDensity,
  findFreeSlot,
  GRID_MIN_ROWS,
  isFree,
  rectsIntersect,
  resolveLayout,
  toPlaced,
  type PlacedWidget,
} from './grid';

const limits = DEFAULT_KIND_LIMITS.stock_summary;

function widget(overrides: Partial<WidgetInstance> & { id: string; kind: WidgetKind }): WidgetInstance {
  return {
    column: 0,
    row: 0,
    width: 4,
    height: 3,
    hidden: false,
    settings: {},
    ...overrides,
  };
}

function placed(overrides: Partial<PlacedWidget> & { id: string }): PlacedWidget {
  return { column: 0, row: 0, width: 4, height: 3, hidden: false, ...overrides };
}

function at<T>(items: readonly T[], index: number): T {
  const value = items[index];
  if (value === undefined) throw new Error(`нет элемента с индексом ${index}`);
  return value;
}

describe('rectsIntersect', () => {
  it('видит пересечение и касание границ', () => {
    const a = { column: 0, row: 0, width: 4, height: 3 };
    expect(rectsIntersect(a, { column: 3, row: 2, width: 4, height: 3 })).toBe(true);
    expect(rectsIntersect(a, { column: 4, row: 0, width: 4, height: 3 })).toBe(false);
    expect(rectsIntersect(a, { column: 0, row: 3, width: 4, height: 3 })).toBe(false);
    expect(rectsIntersect(a, a)).toBe(true);
  });
});

describe('clampRect', () => {
  it('не выпускает виджет за сетку', () => {
    const rect = clampRect({ column: 11, row: 3, width: 4, height: 3 }, limits);
    expect(rect.column).toBe(8);
    expect(rect.column + rect.width).toBe(12);
  });

  it('соблюдает минимальные и максимальные размеры типа', () => {
    const small = clampRect({ column: 0, row: 0, width: 1, height: 1 }, limits);
    expect(small.width).toBe(limits.min_width);
    expect(small.height).toBe(limits.min_height);

    const big = clampRect({ column: 0, row: 0, width: 12, height: 20 }, limits);
    expect(big.width).toBe(limits.max_width);
    expect(big.height).toBe(limits.max_height);
  });

  it('ограничивает строку пределами сетки', () => {
    const rect = clampRect({ column: 0, row: 400, width: 4, height: 3 }, limits);
    expect(rect.row).toBe(45);
  });
});

describe('findFreeSlot', () => {
  it('находит первый свободный просвет', () => {
    const slot = findFreeSlot([], 4, 3);
    expect(slot).toEqual({ column: 0, row: 0 });

    const occupied = [placed({ id: 'a', column: 0, row: 0 })];
    expect(findFreeSlot(occupied, 4, 3)).toEqual({ column: 4, row: 0 });

    const firstRowFull = [
      placed({ id: 'a', column: 0, row: 0 }),
      placed({ id: 'b', column: 4, row: 0 }),
      placed({ id: 'c', column: 8, row: 0 }),
    ];
    expect(findFreeSlot(firstRowFull, 4, 3)).toEqual({ column: 0, row: 3 });
  });

  it('не считает скрытые виджеты занятым местом', () => {
    const hidden = [placed({ id: 'a', hidden: true })];
    expect(findFreeSlot(hidden, 4, 3)).toEqual({ column: 0, row: 0 });
  });
});

describe('resolveLayout', () => {
  it('сдвигает пересекающийся виджет вниз', () => {
    const resolved = resolveLayout(
      [
        placed({ id: 'a', column: 0, row: 0 }),
        placed({ id: 'b', column: 0, row: 0 }),
      ],
      'a',
    );
    expect(resolved).not.toBeNull();
    const b = resolved?.find((item) => item.id === 'b');
    expect(b?.row).toBe(3);
  });

  it('оставляет закреплённый виджет на месте', () => {
    const resolved = resolveLayout(
      [
        placed({ id: 'a', column: 0, row: 2 }),
        placed({ id: 'b', column: 0, row: 0 }),
      ],
      'a',
    );
    expect(resolved?.find((item) => item.id === 'a')?.row).toBe(2);
  });

  it('возвращает null, если раскладка не помещается в сетку', () => {
    const resolved = resolveLayout(
      [
        placed({ id: 'a', column: 0, row: 45, height: 6 }),
        placed({ id: 'b', column: 0, row: 0 }),
        placed({ id: 'c', column: 0, row: 0 }),
        placed({ id: 'd', column: 0, row: 0 }),
      ],
      'a',
    );
    expect(resolved).toBeNull();
  });

  it('сохраняет скрытые виджеты как есть', () => {
    const resolved = resolveLayout(
      [
        placed({ id: 'a', column: 0, row: 0 }),
        placed({ id: 'hidden', column: 0, row: 0, hidden: true }),
      ],
      'a',
    );
    expect(resolved?.find((item) => item.id === 'hidden')?.row).toBe(0);
  });
});

describe('compactLayout', () => {
  it('подтягивает виджеты вверх, но не двигает закреплённый', () => {
    const compacted = compactLayout(
      [
        placed({ id: 'pinned', column: 0, row: 4 }),
        placed({ id: 'free', column: 4, row: 5 }),
      ],
      'pinned',
    );
    expect(compacted.find((item) => item.id === 'pinned')?.row).toBe(4);
    expect(compacted.find((item) => item.id === 'free')?.row).toBe(0);
  });

  it('не ставит виджеты друг на друга', () => {
    const compacted = compactLayout(
      [
        placed({ id: 'a', column: 0, row: 0 }),
        placed({ id: 'b', column: 0, row: 3 }),
      ],
      null,
    );
    const a = at(compacted, 0);
    const b = at(compacted, 1);
    expect(rectsIntersect(a, b)).toBe(false);
  });
});

describe('applyRect', () => {
  const widgets = [
    widget({ id: 'a', kind: 'stock_summary', column: 0, row: 0 }),
    widget({ id: 'b', kind: 'low_stock', column: 4, row: 0, width: 4, height: 4 }),
  ];
  const kinds = DEFAULT_KIND_LIMITS;

  it('перемещает виджет и не оставляет пересечений', () => {
    const moved = applyRect(widgets, 'a', { column: 4, row: 0, width: 4, height: 3 }, kinds.stock_summary);
    expect(moved).not.toBeNull();
    const a = moved?.find((item) => item.id === 'a');
    const b = moved?.find((item) => item.id === 'b');
    expect(a?.column).toBe(4);
    expect(b).toBeDefined();
    expect(rectsIntersect(a ?? at(widgets, 0), b ?? at(widgets, 1))).toBe(false);
  });

  it('растягивает виджет в пределах типа', () => {
    const resized = applyRect(widgets, 'a', { column: 0, row: 0, width: 30, height: 30 }, kinds.stock_summary);
    const a = resized?.find((item) => item.id === 'a');
    expect(a?.width).toBe(kinds.stock_summary.max_width);
    expect(a?.height).toBe(kinds.stock_summary.max_height);
  });

  it('не трогает скрытые виджеты при пересчёте', () => {
    const withHidden = [
      widget({ id: 'a', kind: 'stock_summary' }),
      widget({ id: 'hidden', kind: 'quick_actions', hidden: true, column: 0, row: 0 }),
    ];
    const moved = applyRect(withHidden, 'a', { column: 0, row: 2, width: 4, height: 3 }, kinds.stock_summary);
    expect(moved?.find((item) => item.id === 'hidden')?.hidden).toBe(true);
  });

  it('возвращает null для неизвестного виджета', () => {
    expect(applyRect(widgets, 'nope', { column: 0, row: 0, width: 4, height: 3 }, kinds.stock_summary)).toBeNull();
  });
});

describe('boardRowCount', () => {
  it('учитывает нижнюю границу и минимум строк', () => {
    expect(boardRowCount([])).toBe(GRID_MIN_ROWS);
    expect(boardRowCount([placed({ id: 'a', row: 8, height: 3 })])).toBe(11);
    expect(boardRowCount([placed({ id: 'a', hidden: true, row: 20, height: 3 })])).toBe(GRID_MIN_ROWS);
  });
});

describe('isFree', () => {
  it('игнорирует скрытые виджеты', () => {
    const rect = { column: 0, row: 0, width: 4, height: 3 };
    expect(isFree(rect, [placed({ id: 'a', hidden: true })])).toBe(true);
    expect(isFree(rect, [placed({ id: 'a' })])).toBe(false);
  });
});

describe('toPlaced', () => {
  it('переносит только геометрию и признак скрытия', () => {
    const result = toPlaced([widget({ id: 'a', kind: 'quick_actions', column: 1, row: 2, width: 3, height: 2 })]);
    expect(result).toEqual([{ id: 'a', column: 1, row: 2, width: 3, height: 2, hidden: false }]);
  });
});

describe('contentDensity', () => {
  it('выбирает компактную, обычную и широкую подачу', () => {
    expect(contentDensity(3, 2)).toBe('compact');
    expect(contentDensity(4, 2)).toBe('compact');
    expect(contentDensity(4, 3)).toBe('regular');
    expect(contentDensity(6, 3)).toBe('wide');
    expect(contentDensity(8, 5)).toBe('wide');
  });
});

describe('reflowForColumns', () => {
  const w = (id: string, column: number, row: number, width: number, height: number) => ({
    id, column, row, width, height, hidden: false,
  });
  const layout = [w('a', 0, 0, 6, 2), w('b', 6, 0, 6, 2), w('c', 0, 2, 4, 3), w('d', 4, 2, 8, 1)];

  it('returns the stored layout at full width', () => {
    expect(reflowForColumns(layout, 12)).toEqual(layout);
  });

  it('keeps heights, avoids overlaps and preserves reading order', () => {
    const out = reflowForColumns(layout, 8);
    out.forEach((x, i) => expect(x.height).toBe(layout[i]!.height));
    for (const x of out) for (const y of out) if (x !== y) expect(rectsIntersect(x, y)).toBe(false);
    out.forEach((x) => expect(x.column + x.width).toBeLessThanOrEqual(8));
    const order = [...out].sort((p, q) => p.row - q.row || p.column - q.column).map((x) => x.id);
    expect(order[0]).toBe('a');
    expect(order.indexOf('a')).toBeLessThan(order.indexOf('b'));
  });

  it('computes columns from width with fixed cells', () => {
    expect(columnsForWidth(12 * 96 + 11 * 12, 12)).toBe(12);
    expect(columnsForWidth(5000, 12)).toBe(12);
    expect(columnsForWidth(300, 12)).toBe(4);
  });

  it('keeps 12 columns in a laptop window with a breathing cell', () => {
    // Область 1100 px — типичное окно ноутбука за вычетом боковой панели.
    expect(gridMetrics(1100, 12)).toEqual({ columns: 12, cell: 80, row: 80 });
    expect(gridMetrics(1400, 12)).toEqual({ columns: 12, cell: 105, row: 80 });
    expect(gridMetrics(1842, 12)).toEqual({ columns: 12, cell: 142, row: 92 });
    expect(gridMetrics(5000, 12)).toEqual({ columns: 12, cell: 200, row: 92 });
    expect(gridMetrics(1000, 12)).toEqual({ columns: 9, cell: 96, row: 80 });
  });

  it('closes gaps for display without overlaps and within limits', () => {
    const w = (id: string, column: number, row: number, width: number, height: number, hidden = false) =>
      ({ id, column, row, width, height, hidden });
    const free = { minWidth: 3, minHeight: 2, maxWidth: 12, maxHeight: 6 };
    const area = (list: { width: number; height: number }[]) => list.reduce((sum, item) => sum + item.width * item.height, 0);
    const overlaps = (list: ReturnType<typeof w>[]) =>
      list.some((a, i) => list.some((b, j) => j > i && rectsIntersect(a, b)));

    // Просвет в две ячейки между тремя карточками: сосед уступает ряд, и доска закрыта целиком.
    const source = [w('fleet', 0, 0, 6, 4), w('jobs', 6, 0, 6, 3), w('alerts', 8, 3, 4, 3), w('a', 0, 4, 4, 2), w('b', 4, 4, 4, 2)];
    const out = fillGaps(source, 12, () => free);
    expect(overlaps(out)).toBe(false);
    expect(area(out)).toBe(12 * 6);
    expect(source[0]).toMatchObject({ width: 6, height: 4 });

    // Закреплённый размер не меняется, скрытый виджет места не занимает.
    const fixed = fillGaps([w('ams', 0, 0, 5, 3), w('x', 5, 0, 4, 2), w('h', 5, 2, 4, 2, true)], 12, (item) =>
      item.id === 'ams' ? { minWidth: 5, minHeight: 3, maxWidth: 5, maxHeight: 3 } : free,
    );
    expect(fixed[0]).toMatchObject({ width: 5, height: 3 });
    expect(fixed[1]).toMatchObject({ column: 5, width: 7, height: 3 });
    expect(fixed[2]).toMatchObject({ width: 4, height: 2 });
  });
});
