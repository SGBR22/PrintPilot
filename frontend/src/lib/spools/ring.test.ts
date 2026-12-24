import { describe, expect, it } from 'vitest';

import {
  RING_DEFAULTS,
  arcPath,
  buildRingSegments,
  clampPercent,
  ringPoint,
} from './ring';

/** Сколько сегментов закрашено. */
const filledCount = (segments: ReturnType<typeof buildRingSegments>): number =>
  segments.filter((segment) => segment.filled).length;

/** Достаёт числа из SVG-пути: `M x y A r r 0 flag 1 x2 y2`. */
function pathNumbers(path: string): number[] {
  return (path.match(/-?\d+(?:\.\d+)?/g) ?? []).map(Number);
}

function startPoint(path: string): { x: number; y: number } {
  const numbers = pathNumbers(path);
  return { x: numbers[0] as number, y: numbers[1] as number };
}

function endPoint(path: string): { x: number; y: number } {
  const numbers = pathNumbers(path);
  return {
    x: numbers[numbers.length - 2] as number,
    y: numbers[numbers.length - 1] as number,
  };
}

describe('clampPercent', () => {
  it('ограничивает диапазоном 0…100', () => {
    expect(clampPercent(-5)).toBe(0);
    expect(clampPercent(0)).toBe(0);
    expect(clampPercent(42.5)).toBe(42.5);
    expect(clampPercent(100)).toBe(100);
    expect(clampPercent(140)).toBe(100);
  });

  it('нечисловое значение считает нулём', () => {
    expect(clampPercent(Number.NaN)).toBe(0);
    expect(clampPercent(Number.POSITIVE_INFINITY)).toBe(0);
    expect(clampPercent(Number.NEGATIVE_INFINITY)).toBe(0);
  });
});

describe('ringPoint', () => {
  it('начинает отсчёт с верхней точки', () => {
    const top = ringPoint(40, 0);
    expect(top.x).toBeCloseTo(0, 6);
    expect(top.y).toBeCloseTo(-40, 6);
  });

  it('идёт по часовой стрелке', () => {
    const right = ringPoint(40, 90);
    expect(right.x).toBeCloseTo(40, 6);
    expect(right.y).toBeCloseTo(0, 6);

    const bottom = ringPoint(40, 180);
    expect(bottom.x).toBeCloseTo(0, 6);
    expect(bottom.y).toBeCloseTo(40, 6);
  });
});

describe('arcPath', () => {
  it('ставит large-arc-flag только для дуг больше 180°', () => {
    expect(arcPath(40, 0, 180)).toContain('A 40 40 0 0 1');
    expect(arcPath(40, 0, 181)).toContain('A 40 40 0 1 1');
  });

  it('начинается с move-to', () => {
    expect(arcPath(10, 0, 90).startsWith('M ')).toBe(true);
  });
});

describe('buildRingSegments', () => {
  it('делит окружность на заданное число сегментов', () => {
    const segments = buildRingSegments(50);
    expect(segments).toHaveLength(RING_DEFAULTS.segments);
    expect(segments[0]?.index).toBe(0);
    expect(segments.at(-1)?.index).toBe(RING_DEFAULTS.segments - 1);
  });

  it('на нуле не закрашивает ни один сегмент', () => {
    expect(filledCount(buildRingSegments(0))).toBe(0);
  });

  it('на 100% закрашивает все сегменты', () => {
    expect(filledCount(buildRingSegments(100))).toBe(RING_DEFAULTS.segments);
  });

  it('на 50% закрашивает половину', () => {
    expect(filledCount(buildRingSegments(50))).toBe(RING_DEFAULTS.segments / 2);
  });

  it('видит даже минимальный остаток', () => {
    expect(filledCount(buildRingSegments(0.5))).toBe(1);
    expect(filledCount(buildRingSegments(1))).toBe(1);
  });

  it('обрезает сегмент на границе заполнения, а не дорисовывает его целиком', () => {
    // 195° = 54.17%. Двадцатый сегмент занимает 191.5°…198.5°, поэтому
    // заливка обязана остановиться ровно на 195°, а не на конце сегмента.
    const percent = (195 / 360) * 100;
    const segments = buildRingSegments(percent);
    const filled = segments.filter((segment) => segment.filled);
    expect(filled).toHaveLength(20);

    const boundary = ringPoint(RING_DEFAULTS.radius, 195);
    const last = endPoint(filled.at(-1)?.path as string);
    expect(last.x).toBeCloseTo(boundary.x, 2);
    expect(last.y).toBeCloseTo(boundary.y, 2);

    // Незаполненный сегмент идёт до конца своего интервала, а не до границы.
    const next = segments[20]?.path as string;
    const nextEnd = endPoint(next);
    expect(nextEnd.x).toBeCloseTo(ringPoint(RING_DEFAULTS.radius, 208.5).x, 2);
  });

  it('начинает каждый сегмент после разрыва', () => {
    const segments = buildRingSegments(100, { segments: 12, gapDegrees: 6, radius: 40 });
    expect(segments).toHaveLength(12);

    const expected = ringPoint(40, 3);
    const actual = startPoint(segments[0]?.path as string);
    expect(actual.x).toBeCloseTo(expected.x, 2);
    expect(actual.y).toBeCloseTo(expected.y, 2);
  });

  it('ограничивает процент при выходе за диапазон', () => {
    expect(filledCount(buildRingSegments(250))).toBe(RING_DEFAULTS.segments);
    expect(filledCount(buildRingSegments(-10))).toBe(0);
  });

  it('не создаёт пустых сегментов при слишком большом разрыве', () => {
    expect(buildRingSegments(100, { segments: 4, gapDegrees: 200 })).toHaveLength(4);
  });
});
