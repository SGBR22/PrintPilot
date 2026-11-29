/**
 * История телеметрии для графиков.
 *
 * Хранится только в памяти текущей сессии: цель — показать динамику температур
 * и прогресса, а не вести архив. Один замер в интервал, окно — час.
 */

import type { Telemetry } from '$lib/api/printers';

/** Как часто добавляется замер, мс. */
export const SAMPLE_INTERVAL_MS = 5_000;

/** Длина окна истории, мс. */
export const HISTORY_WINDOW_MS = 60 * 60 * 1_000;

export interface HistoryPoint {
  at: number;
  nozzle: number | null;
  nozzleTarget: number | null;
  bed: number | null;
  bedTarget: number | null;
  chamber: number | null;
  progress: number | null;
  speed: number | null;
}

/** Замер из телеметрии принтера. */
export function sample(telemetry: Telemetry, at = Date.now()): HistoryPoint {
  return {
    at,
    nozzle: telemetry.nozzle_celsius,
    nozzleTarget: telemetry.nozzle_target_celsius,
    bed: telemetry.bed_celsius,
    bedTarget: telemetry.bed_target_celsius,
    chamber: telemetry.chamber_celsius,
    progress: telemetry.progress_percent,
    speed: telemetry.speed_percent,
  };
}

/**
 * Добавляет замер, если прошёл интервал, и обрезает окно.
 *
 * Частые события телеметрии не должны превращаться в тысячи точек: график
 * остаётся читаемым, а память — предсказуемой.
 */
export function appendSample(
  points: readonly HistoryPoint[],
  point: HistoryPoint,
  interval = SAMPLE_INTERVAL_MS,
): HistoryPoint[] {
  const last = points.at(-1);
  if (last && point.at - last.at < interval) {
    // Последний замер обновляется на месте: так значения не отстают от
    // реальности, когда отчёты приходят чаще интервала.
    return [...points.slice(0, -1), point];
  }
  const horizon = point.at - HISTORY_WINDOW_MS;
  return [...points.filter((entry) => entry.at >= horizon), point];
}

/** Прореживает историю до `maxPoints`, сохраняя края окна. */
export function downsample(points: readonly HistoryPoint[], maxPoints = 120): HistoryPoint[] {
  if (points.length <= maxPoints || maxPoints < 2) return [...points];
  const step = (points.length - 1) / (maxPoints - 1);
  const result: HistoryPoint[] = [];
  for (let index = 0; index < maxPoints; index += 1) {
    const point = points[Math.round(index * step)];
    if (point) result.push(point);
  }
  return result;
}

/** Значения серии без пустых замеров. */
export function seriesValues(
  points: readonly HistoryPoint[],
  key: 'nozzle' | 'nozzleTarget' | 'bed' | 'bedTarget' | 'chamber' | 'progress' | 'speed',
): number[] {
  return points
    .map((point) => point[key])
    .filter((value): value is number => typeof value === 'number' && Number.isFinite(value));
}

/** SVG-путь для серии в прямоугольнике `width × height`. */
export function seriesPath(
  points: readonly HistoryPoint[],
  key: 'nozzle' | 'nozzleTarget' | 'bed' | 'bedTarget' | 'chamber' | 'progress' | 'speed',
  width: number,
  height: number,
  bounds?: { min: number; max: number },
): string {
  const values = seriesValues(points, key);
  if (values.length < 2 || width <= 0 || height <= 0) return '';
  const min = bounds?.min ?? Math.min(...values);
  const max = bounds?.max ?? Math.max(...values);
  const span = max - min || 1;
  const stride = Math.max(1, Math.floor(points.length / 240));
  const path: string[] = [];
  points.forEach((point, index) => {
    const value = point[key];
    if (typeof value !== 'number' || !Number.isFinite(value)) return;
    if (index % stride !== 0 && index !== points.length - 1) return;
    const x = (index / Math.max(1, points.length - 1)) * width;
    const y = height - ((value - min) / span) * height;
    path.push(`${path.length === 0 ? 'M' : 'L'}${x.toFixed(1)} ${y.toFixed(1)}`);
  });
  return path.join(' ');
}
