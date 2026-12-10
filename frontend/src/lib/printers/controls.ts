/**
 * Команды виджета управления: чистые функции без DOM, чтобы проверять тестами,
 * что каждая кнопка отправляет именно ту команду, что подписана.
 */

import type { Axis, PrinterCommand } from '$lib/api/printers';
import { JOG_STEPS_MM } from '$lib/api/types';

/** Пресеты скорости печати, %. */
export const SPEED_PRESETS: readonly number[] = [50, 100, 150, 200];

/** Перемещение оси на шаг в выбранную сторону. */
export function jogCommand(axis: Axis, direction: -1 | 1, step: number): PrinterCommand {
  return { command: 'jog', axis, distance_mm: step * direction };
}

/** Парковка: без осей — все оси сразу (G28), иначе только выбранные. */
export function homeCommand(axes: readonly Axis[] = []): PrinterCommand {
  return axes.length === 0 ? { command: 'home' } : { command: 'home_axes', axes: [...axes] };
}

/** Шаг из настроек виджета; неизвестное значение заменяется на 10 мм. */
export function normalizeStep(value: number | undefined): number {
  return value !== undefined && JOG_STEPS_MM.includes(value) ? value : 10;
}

/** Ближайший пресет к текущей скорости из телеметрии (для подсветки). */
export function activeSpeedPreset(percent: number | null | undefined): number | null {
  if (percent === null || percent === undefined) return null;
  return SPEED_PRESETS.includes(Math.round(percent)) ? Math.round(percent) : null;
}
