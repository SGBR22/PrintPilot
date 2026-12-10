import { describe, expect, it } from 'vitest';

import type { PrinterWorkspace } from '$lib/api/printers';

import {
  addWidget,
  clampRect,
  definitionFor,
  fits,
  moveWidget,
  nextFreeRect,
  removeWidget,
  showWidget,
  toggleHidden,
  updateWidgetSettings,
  visibleWidgets,
} from './layout';

function workspace(): PrinterWorkspace {
  return {
    widgets: [
      { id: 'job', kind: 'job', column: 0, row: 0, width: 6, height: 3, hidden: false },
      { id: 'camera', kind: 'camera', column: 6, row: 0, width: 6, height: 4, hidden: false },
      { id: 'macros', kind: 'macros', column: 0, row: 3, width: 4, height: 3, hidden: true },
    ],
  };
}

describe('printer layout', () => {
  it('сохраняет настройки шага только у выбранного виджета', () => {
    const next = updateWidgetSettings(workspace(), 'job', { jog_step: 25 });
    expect(next.widgets.find((widget) => widget.id === 'job')?.settings).toEqual({ jog_step: 25 });
    expect(next.widgets.find((widget) => widget.id === 'camera')?.settings).toBeUndefined();
  });

  it('ставит шаг джойстика по умолчанию при добавлении управления', () => {
    const next = addWidget(workspace(), 'controls');
    const added = next.widgets.at(-1);
    expect(added?.settings).toEqual({ jog_step: 10 });
  });

  it('ограничивает размеры и положение границами сетки', () => {
    const limits = definitionFor('job').limits;
    expect(clampRect({ column: -5, row: -2, width: 1, height: 1 }, limits)).toEqual({
      column: 0,
      row: 0,
      width: limits.minWidth,
      height: limits.minHeight,
    });
    const huge = clampRect({ column: 20, row: 100, width: 99, height: 99 }, limits);
    expect(huge.column + huge.width).toBeLessThanOrEqual(12);
    expect(huge.row + huge.height).toBeLessThanOrEqual(40);
  });

  it('добавляет виджет на первое свободное место', () => {
    const next = addWidget(workspace(), 'temperatures');
    const added = next.widgets.at(-1);
    expect(added?.kind).toBe('temperatures');
    expect(fits(next, added?.id ?? null, added!)).toBe(true);
    expect(next.widgets).toHaveLength(4);
  });

  it('сдвигает соседей вниз, когда виджет ставят на занятое место', () => {
    const moved = moveWidget(workspace(), 'camera', { column: 0, row: 0, width: 6, height: 4 });
    const at = (id: string) => moved.widgets.find((widget) => widget.id === id)!;
    expect(at('camera')).toMatchObject({ column: 0, row: 0 });
    expect(at('job')).toMatchObject({ column: 0, row: 4 });
    expect(at('macros')).toMatchObject({ row: 3, hidden: true });
  });

  it('не меняет раскладку, если сдвиг выходит за пределы сетки', () => {
    const base = workspace();
    const initial: PrinterWorkspace = {
      widgets: base.widgets.map((widget) => (widget.id === 'job' ? { ...widget, row: 36 } : widget)),
    };
    const moved = moveWidget(initial, 'camera', { column: 0, row: 35, width: 6, height: 4 });
    expect(moved).toBe(initial);
  });

  it('скрывает и удаляет экземпляры', () => {
    const hidden = toggleHidden(workspace(), 'job');
    expect(hidden.widgets.find((widget) => widget.id === 'job')?.hidden).toBe(true);
    expect(visibleWidgets(hidden).map((widget) => widget.id)).toEqual(['camera']);

    const restored = showWidget(hidden, hidden.widgets.find((widget) => widget.id === 'job')!);
    expect(restored.widgets.find((widget) => widget.id === 'job')?.hidden).toBe(false);

    const removed = removeWidget(workspace(), 'camera');
    expect(removed.widgets.map((widget) => widget.id)).toEqual(['job', 'macros']);
  });

  it('находит место для виджета при плотной сетке', () => {
    const packed: PrinterWorkspace = { widgets: [] };
    for (const kind of [
      'job',
      'camera',
      'temperatures',
      'ams',
      'chart',
      'controls',
      'fans',
      'lights',
      'macros',
      'info',
    ] as const) {
      const rect = nextFreeRect(packed, definitionFor(kind).limits);
      expect(rect, kind).not.toBeNull();
      packed.widgets.push({ id: kind, kind, hidden: false, ...rect! });
    }
    expect(packed.widgets).toHaveLength(10);
  });
});
