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

/** Фактическое и целевое значение одного датчика. */
export interface SensorSample {
  actual: number | null;
  target: number | null;
}

export interface HistorySample {
  at: number;
  /** Значения по идентификаторам датчиков из `telemetry.sensors`. */
  sensors: Record<string, SensorSample>;
  progress: number | null;
}

const finite = (value: number | null | undefined): number | null =>
  typeof value === 'number' && Number.isFinite(value) ? value : null;

/** Датчики из старых полей, если ядро ещё не прислало `sensors`. */
function fallbackSensors(telemetry: Telemetry): Record<string, SensorSample> {
  const sensors: Record<string, SensorSample> = {};
  sensors.nozzle = {
    actual: finite(telemetry.nozzle_celsius),
    target: finite(telemetry.nozzle_target_celsius),
  };
  sensors.bed = {
    actual: finite(telemetry.bed_celsius),
    target: finite(telemetry.bed_target_celsius),
  };
  if (finite(telemetry.chamber_celsius) !== null) {
    sensors.chamber = { actual: finite(telemetry.chamber_celsius), target: null };
  }
  return sensors;
}

/** Замер из телеметрии принтера. */
export function sample(telemetry: Telemetry, at = Date.now()): HistorySample {
  const sensors: Record<string, SensorSample> = telemetry.sensors?.length
    ? Object.fromEntries(
        telemetry.sensors.map((sensor) => [
          sensor.id,
          { actual: finite(sensor.actual), target: finite(sensor.target) },
        ]),
      )
    : fallbackSensors(telemetry);
  return { at, sensors, progress: finite(telemetry.progress_percent) };
}

/**
 * Добавляет замер, если прошёл интервал, и обрезает окно.
 *
 * Частые события телеметрии не должны превращаться в тысячи точек: график
 * остаётся читаемым, а память — предсказуемой.
 */
export function appendSample(
  points: readonly HistorySample[],
  point: HistorySample,
  interval = SAMPLE_INTERVAL_MS,
): HistorySample[] {
  const last = points.at(-1);
  if (last && point.at - last.at < interval) {
    // Значения последнего замера обновляются на месте, но время замера
    // сохраняется: иначе частые отчёты сдвигали бы окно и новые точки
    // никогда бы не добавлялись.
    return [...points.slice(0, -1), { ...point, at: last.at }];
  }
  const horizon = point.at - HISTORY_WINDOW_MS;
  return [...points.filter((entry) => entry.at >= horizon), point];
}

/** Прореживает историю до `maxPoints`, сохраняя края окна. */
export function downsample(points: readonly HistorySample[], maxPoints = 240): HistorySample[] {
  if (points.length <= maxPoints || maxPoints < 2) return [...points];
  const step = (points.length - 1) / (maxPoints - 1);
  const result: HistorySample[] = [];
  for (let index = 0; index < maxPoints; index += 1) {
    const point = points[Math.round(index * step)];
    if (point) result.push(point);
  }
  return result;
}

/** Идентификаторы датчиков, встречающиеся в истории. */
export function sensorIds(points: readonly HistorySample[]): string[] {
  const ids = new Set<string>();
  for (const point of points) {
    for (const id of Object.keys(point.sensors)) ids.add(id);
  }
  return [...ids];
}

/** Значения серии без пустых замеров. */
export function seriesValues(
  points: readonly HistorySample[],
  id: string,
  kind: 'actual' | 'target' = 'actual',
): number[] {
  return points
    .map((point) => point.sensors[id]?.[kind])
    .filter((value): value is number => typeof value === 'number' && Number.isFinite(value));
}

/**
 * SVG-путь для серии в прямоугольнике `width × height`.
 *
 * X-координата считается по времени, а не по индексу: разрывы между отчётами
 * не должны растягивать график.
 */
export function seriesPath(
  points: readonly HistorySample[],
  id: string,
  kind: 'actual' | 'target',
  width: number,
  height: number,
  bounds?: { min: number; max: number },
): string {
  const values = seriesValues(points, id, kind);
  if (values.length < 2 || width <= 0 || height <= 0) return '';
  const min = bounds?.min ?? Math.min(...values);
  const max = bounds?.max ?? Math.max(...values);
  const span = max - min || 1;
  const first = points[0]?.at ?? 0;
  const last = points.at(-1)?.at ?? first;
  const duration = Math.max(1, last - first);
  const stride = Math.max(1, Math.floor(points.length / 240));
  const path: string[] = [];
  points.forEach((point, index) => {
    const value = point.sensors[id]?.[kind];
    if (typeof value !== 'number' || !Number.isFinite(value)) return;
    if (index % stride !== 0 && index !== points.length - 1) return;
    const x = ((point.at - first) / duration) * width;
    const y = height - ((value - min) / span) * height;
    path.push(`${path.length === 0 ? 'M' : 'L'}${x.toFixed(1)} ${y.toFixed(1)}`);
  });
  return path.join(' ');
}

/** Путь прогресса печати в процентах. */
export function progressPath(
  points: readonly HistorySample[],
  width: number,
  height: number,
): string {
  const filtered = points.filter((point) => point.progress !== null);
  if (filtered.length < 2 || width <= 0 || height <= 0) return '';
  const first = points[0]?.at ?? 0;
  const last = points.at(-1)?.at ?? first;
  const duration = Math.max(1, last - first);
  return filtered
    .map((point, index) => {
      const x = ((point.at - first) / duration) * width;
      const y = height - ((point.progress ?? 0) / 100) * height;
      return `${index === 0 ? 'M' : 'L'}${x.toFixed(1)} ${y.toFixed(1)}`;
    })
    .join(' ');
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

/** Округлённые границы оси Y для температуры. */
export function temperatureBounds(values: readonly number[]): { min: number; max: number } {
  if (values.length === 0) return { min: 0, max: 100 };
  const min = Math.min(...values);
  const max = Math.max(...values);
  const step = 10;
  const lower = Math.max(0, Math.floor(min / step) * step - step);
  const upper = Math.ceil(max / step) * step + step;
  return { min: lower, max: Math.max(lower + step, upper) };
}
