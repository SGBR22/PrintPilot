/**
 * Геометрия круговой сегментированной диаграммы остатка.
 *
 * Диаграмма — не украшение, а индикатор: заполнение считается строго из
 * процента остатка, каждый сегмент равен одной доле окружности, а последний
 * сегмент обрезается по фактическому значению. Поэтому 1% остатка виден как
 * короткий штрих, а не как «пусто».
 *
 * Модуль не зависит от DOM: значения проверяются тестами.
 */

/** Параметры построения диаграммы. */
export interface RingOptions {
  /** Радиус окружности в единицах viewBox. */
  radius?: number;
  /** Количество сегментов. */
  segments?: number;
  /** Угол разрыва между сегментами в градусах. */
  gapDegrees?: number;
}

/** Сегмент диаграммы. */
export interface RingSegment {
  /** Порядковый номер, начиная с верхней точки. */
  index: number;
  /** SVG-путь дуги сегмента. */
  path: string;
  /** Заполнен ли сегмент остатком. */
  filled: boolean;
}

/** Значения по умолчанию: 36 сегментов по 10° с разрывом 3°. */
export const RING_DEFAULTS: Required<RingOptions> = {
  radius: 44,
  segments: 36,
  gapDegrees: 3,
};

/** Ограничивает процент диапазоном 0…100; нечисловое значение — ноль. */
export function clampPercent(percent: number): number {
  if (!Number.isFinite(percent)) return 0;
  return Math.min(100, Math.max(0, percent));
}

/**
 * Точка на окружности. Угол 0° — верхняя точка, отсчёт по часовой стрелке.
 */
export function ringPoint(
  radius: number,
  angleDegrees: number,
): { x: number; y: number } {
  const radians = (angleDegrees * Math.PI) / 180;
  return {
    x: radius * Math.sin(radians),
    y: -radius * Math.cos(radians),
  };
}

/** Путь дуги от `startDegrees` до `endDegrees` (0° — верх, по часовой). */
export function arcPath(
  radius: number,
  startDegrees: number,
  endDegrees: number,
): string {
  const start = ringPoint(radius, startDegrees);
  const end = ringPoint(radius, endDegrees);
  const sweep = Math.abs(endDegrees - startDegrees);
  const largeArc = sweep > 180 ? 1 : 0;
  const round = (value: number): number => Math.round(value * 1000) / 1000;
  return [
    `M ${round(start.x)} ${round(start.y)}`,
    `A ${radius} ${radius} 0 ${largeArc} 1 ${round(end.x)} ${round(end.y)}`,
  ].join(' ');
}

/**
 * Строит сегменты диаграммы для процента остатка.
 *
 * Возвращаются все сегменты: у незаполненных тоже есть путь, чтобы дорожка
 * диаграммы была такой же сегментированной, как и заливка.
 */
export function buildRingSegments(
  percent: number,
  options: RingOptions = {},
): RingSegment[] {
  const { radius, segments, gapDegrees } = { ...RING_DEFAULTS, ...options };
  const step = 360 / segments;
  const halfGap = Math.min(gapDegrees, step * 0.8) / 2;
  const filledSweep = (clampPercent(percent) / 100) * 360;

  const result: RingSegment[] = [];
  for (let index = 0; index < segments; index += 1) {
    const segmentStart = index * step + halfGap;
    const segmentEnd = (index + 1) * step - halfGap;
    if (segmentStart >= segmentEnd) continue;

    const filled = filledSweep > segmentStart;
    const drawnEnd = filled ? Math.min(segmentEnd, filledSweep) : segmentEnd;
    result.push({
      index,
      path: arcPath(radius, segmentStart, drawnEnd),
      filled,
    });
  }
  return result;
}

/** Сколько сегментов закрашено (для тестов и подписей). */
export function filledSegmentCount(segments: readonly RingSegment[]): number {
  return segments.filter((segment) => segment.filled).length;
}
