/**
 * История телеметрии для графиков.
 *
 * Хранится только в памяти текущей сессии: цель — показать динамику, а не
 * вести архив. Один замер в интервал, окно — час. Ключи значений совпадают
 * с каталогом серий (`series.ts`).
 */

import type { Telemetry } from '$lib/api/printers';

import { sampleValues, type SeriesUnit } from './series';

/**
 * Как часто добавляется замер, мс.
 *
 * Секунда — не чаще, чем принтер присылает отчёты (Bambu ~1 с, Klipper — 2 с),
 * поэтому каждая точка — реальное значение, а не интерполяция.
 */
export const SAMPLE_INTERVAL_MS = 1_000;

/** Сколько точек рисует график: хватает на ширину панели без потери формы. */
export const CHART_MAX_POINTS = 900;

/** Длина окна истории, мс. */
export const HISTORY_WINDOW_MS = 60 * 60 * 1_000;

export interface HistorySample {
  at: number;
  /** Значения серий; `null` — серия в этом отчёте отсутствовала. */
  values: Record<string, number | null>;
}

/** Замер из телеметрии принтера. */
export function sample(telemetry: Telemetry, at = Date.now()): HistorySample {
  return { at, values: sampleValues(telemetry) };
}

/**
 * Добавляет замер, если прошёл интервал, и обрезает окно.
 *
 * Частые события телеметрии не должны превращаться в тысячи точек: график
 * остаётся читаемым, а память — предсказуемой. Время последнего замера
 * сохраняется, иначе частые отчёты сдвигали бы окно и новые точки не
 * добавлялись бы никогда.
 */
export function appendSample(
  points: readonly HistorySample[],
  point: HistorySample,
  interval = SAMPLE_INTERVAL_MS,
): HistorySample[] {
  const last = points.at(-1);
  if (last && point.at - last.at < interval) {
    return [...points.slice(0, -1), { ...point, at: last.at }];
  }
  const horizon = point.at - HISTORY_WINDOW_MS;
  return [...points.filter((entry) => entry.at >= horizon), point];
}

/** Прореживает историю до `maxPoints`, сохраняя края окна. */
export function downsample(points: readonly HistorySample[], maxPoints = CHART_MAX_POINTS): HistorySample[] {
  if (points.length <= maxPoints || maxPoints < 2) return [...points];
  const step = (points.length - 1) / (maxPoints - 1);
  const result: HistorySample[] = [];
  for (let index = 0; index < maxPoints; index += 1) {
    const point = points[Math.round(index * step)];
    if (point) result.push(point);
  }
  return result;
}

/** Числовые значения серии без пустых замеров. */
export function seriesValues(points: readonly HistorySample[], key: string): number[] {
  return points
    .map((point) => point.values[key])
    .filter((value): value is number => typeof value === 'number' && Number.isFinite(value));
}

/**
 * SVG-путь для серии в прямоугольнике `width × height`.
 *
 * X-координата считается по времени, а не по индексу: разрывы между отчётами
 * не растягивают график. Пропуск значения разрывает линию (`M`).
 */
export function seriesPath(
  points: readonly HistorySample[],
  key: string,
  width: number,
  height: number,
  bounds?: { min: number; max: number },
  range?: { from: number; to: number },
): string {
  if (width <= 0 || height <= 0) return '';
  // С окном реального времени точки вне окна не рисуются, а x считается от его краёв.
  if (range) points = points.filter((point) => point.at >= range.from && point.at <= range.to);
  const values = seriesValues(points, key);
  if (values.length < 2) return '';
  const min = bounds?.min ?? Math.min(...values);
  const max = bounds?.max ?? Math.max(...values);
  const span = max - min || 1;
  const first = range?.from ?? points[0]?.at ?? 0;
  const last = range?.to ?? points.at(-1)?.at ?? first;
  const duration = Math.max(1, last - first);
  const stride = Math.max(1, Math.floor(points.length / 240));
  const path: string[] = [];
  let open = false;
  points.forEach((point, index) => {
    const value = point.values[key];
    const draw = index % stride === 0 || index === points.length - 1;
    if (typeof value !== 'number' || !Number.isFinite(value)) {
      open = false;
      return;
    }
    if (!draw) return;
    const x = ((point.at - first) / duration) * width;
    const y = height - ((value - min) / span) * height;
    path.push(`${open ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`);
    open = true;
  });
  return path.join(' ');
}

/** Равномерные метки времени для оси X. */
export function timeLabels(
  points: readonly HistorySample[],
  count = 4,
): { at: number; label: string }[] {
  if (points.length === 0) return [];
  const first = points[0]?.at ?? 0;
  const last = points.at(-1)?.at ?? first;
  if (last <= first) return [];
  // Короткая сессия показывает секунды: иначе все метки сливаются в одну минуту.
  const withSeconds = last - first < 10 * 60_000;
  const labels: { at: number; label: string }[] = [];
  for (let index = 0; index < count; index += 1) {
    const at = first + ((last - first) * index) / (count - 1);
    labels.push({
      at,
      label: new Date(at).toLocaleTimeString(undefined, {
        hour: '2-digit',
        minute: '2-digit',
        ...(withSeconds ? { second: '2-digit' as const } : {}),
      }),
    });
  }
  return labels;
}

/** Красивый шаг оси: 1/2/5 × 10^n. */
function niceStep(span: number, targetTicks = 5): number {
  if (span <= 0) return 1;
  const rough = span / Math.max(2, targetTicks);
  const power = 10 ** Math.floor(Math.log10(rough));
  const normalized = rough / power;
  const factor = normalized <= 1 ? 1 : normalized <= 2 ? 2 : normalized <= 5 ? 5 : 10;
  return factor * power;
}

/** Границы и деления оси Y для серии с известной единицей. */
export function axisBounds(
  values: readonly number[],
  unit: SeriesUnit,
  targetTicks = 5,
): { min: number; max: number; step: number } {
  if (unit === 'percent') return { min: 0, max: 100, step: 20 };
  if (unit === 'count') {
    const maxValue = values.length ? Math.max(...values) : 1;
    const step = Math.max(1, niceStep(maxValue, targetTicks));
    return { min: 0, max: Math.ceil((maxValue || step) / step) * step, step };
  }
  const finite = values.filter((value) => Number.isFinite(value));
  if (finite.length === 0) return { min: 0, max: 100, step: 20 };
  const rawMin = Math.min(...finite);
  const rawMax = Math.max(...finite);
  const step = Math.max(1, niceStep(rawMax - rawMin || Math.abs(rawMax) || 1));
  const min = Math.floor(rawMin / step) * step;
  const max = Math.ceil(rawMax / step) * step;
  return { min, max: Math.max(min + step, max), step };
}

/** Деления оси Y от min до max. */
export function axisTicks(bounds: { min: number; max: number; step: number }): number[] {
  const ticks: number[] = [];
  const step = bounds.step > 0 ? bounds.step : 1;
  for (let value = bounds.min; value <= bounds.max + step / 2; value += step) {
    ticks.push(Number(value.toFixed(6)));
    if (ticks.length > 40) break;
  }
  return ticks;
}

/** Окна графика реального времени, минуты. */
export const CHART_WINDOWS_MIN: readonly number[] = [5, 15, 60];

const TICK_STEPS_MS = [10_000, 30_000, 60_000, 120_000, 300_000, 600_000, 900_000, 1_800_000];

/**
 * Метки оси реального времени на «ровных» отметках часов внутри окна.
 *
 * `x` — доля ширины от левого края окна (0…1). Шаг выбирается так, чтобы меток
 * было 3–6; секунды показываются только при шаге меньше минуты.
 */
export function realtimeTicks(from: number, to: number): { at: number; x: number; label: string }[] {
  const span = to - from;
  if (span <= 0) return [];
  const step = TICK_STEPS_MS.find((candidate) => span / candidate <= 6) ?? TICK_STEPS_MS.at(-1)!;
  const ticks: { at: number; x: number; label: string }[] = [];
  for (let at = Math.ceil(from / step) * step; at <= to; at += step) {
    ticks.push({
      at,
      x: (at - from) / span,
      label: new Date(at).toLocaleTimeString(undefined, {
        hour: '2-digit',
        minute: '2-digit',
        ...(step < 60_000 ? { second: '2-digit' as const } : {}),
      }),
    });
  }
  return ticks;
}
