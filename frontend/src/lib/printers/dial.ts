/** Геометрия и ввод кольца температуры. */

/** Шаг перетаскивания по умолчанию, °C; с Shift — 1 °C. */
export const DIAL_STEP = 5;

/**
 * Температура по точке на кольце: 0 °C сверху, рост по часовой стрелке,
 * полный круг — лимит нагревателя.
 *
 * Возле верхней точки кольцо «не перескакивает»: если предыдущее значение было
 * у края шкалы, а курсор ушёл за ноль, остаётся крайнее значение.
 */
export function celsiusAt(
  dx: number,
  dy: number,
  max: number,
  step: number,
  previous: number | null = null,
): number {
  if (max <= 0) return 0;
  const turn = (Math.atan2(dx, -dy) + 2 * Math.PI) % (2 * Math.PI);
  let value = Math.round(((turn / (2 * Math.PI)) * max) / step) * step;
  value = Math.min(max, Math.max(0, value));
  if (previous !== null) {
    if (previous >= max * 0.75 && value <= max * 0.25) return max;
    if (previous <= max * 0.25 && value >= max * 0.75) return 0;
  }
  return value;
}

/** Длина дуги для доли шкалы. */
export function arcLength(value: number | null, max: number, circumference: number): number {
  if (value === null || max <= 0) return 0;
  return (Math.min(max, Math.max(0, value)) / max) * circumference;
}

/** Координаты точки на кольце для значения (центр 42/42, радиус r). */
export function pointAt(value: number, max: number, radius: number): { x: number; y: number } {
  const turn = max > 0 ? (Math.min(max, Math.max(0, value)) / max) * 2 * Math.PI : 0;
  return { x: 42 + radius * Math.sin(turn), y: 42 - radius * Math.cos(turn) };
}

export type TargetParse = { ok: true; value: number } | { ok: false; reason: 'invalid' | 'range' };

/** Разбор поля цели: только целые градусы, без ведущих нулей, 0…max. */
export function parseTarget(raw: string, max: number): TargetParse {
  const text = raw.trim().replace(',', '.');
  if (text === '') return { ok: true, value: 0 };
  if (!/^\d+(\.\d+)?$/.test(text)) return { ok: false, reason: 'invalid' };
  const value = Math.round(Number(text));
  if (value > max) return { ok: false, reason: 'range' };
  return { ok: true, value };
}

/** Оставляет в поле только цифры и убирает ведущие нули («050» → «50»). */
export function sanitizeTarget(raw: string): string {
  const digits = raw.replace(/\D/g, '').slice(0, 3);
  return digits.replace(/^0+(?=\d)/, '');
}

/** Следующее значение по клавише ползунка; `null` — клавиша не обрабатывается. */
export function keyStep(key: string, value: number, max: number, fine: boolean): number | null {
  const step = fine ? 1 : DIAL_STEP;
  switch (key) {
    case 'ArrowUp':
    case 'ArrowRight':
      return Math.min(max, value + step);
    case 'ArrowDown':
    case 'ArrowLeft':
      return Math.max(0, value - step);
    case 'PageUp':
      return Math.min(max, value + 25);
    case 'PageDown':
      return Math.max(0, value - 25);
    case 'Home':
      return 0;
    case 'End':
      return max;
    default:
      return null;
  }
}
