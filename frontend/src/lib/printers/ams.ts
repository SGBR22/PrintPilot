/**
 * Модель виджета AMS: слоты юнита, сведения о катушке и доступные действия.
 *
 * Сведения о катушке делятся на две части: то, что сообщает принтер
 * (материал, цвет, остаток), и карточку со склада. Карточка пока не
 * связывается — `catalogFor` возвращает состояние `pending`, а виджет
 * показывает заглушку. Когда появится связь слота AMS с катушкой склада,
 * достаточно заменить `catalogFor`: разметка виджета от этого не меняется.
 */

import type { Spool } from '$lib/api/types';
import type { AmsTray, AmsUnit, PrinterCommand } from '$lib/api/printers';

import { amsChangeCelsius } from './presets';

/** Сколько слотов в юните AMS: виджет всегда рисует четыре отсека. */
export const AMS_SLOTS = 4;

/** Отсек юнита: катушка или пустое место. */
export interface AmsBay {
  key: string;
  unit: number;
  slot: number;
  tray: AmsTray | null;
}

/** Карточка катушки со склада. */
export type CatalogCard =
  | { status: 'pending' }
  | {
      status: 'linked';
      manufacturer: string;
      name: string;
      remainingGrams: number | null;
      note: string | null;
    };

/** Четыре отсека юнита по порядку слотов, даже если принтер прислал не все. */
export function bays(unit: AmsUnit): AmsBay[] {
  return Array.from({ length: AMS_SLOTS }, (_, slot) => ({
    key: `${unit.index}-${slot}`,
    unit: unit.index,
    slot,
    tray: unit.trays.find((tray) => tray.slot === slot) ?? null,
  }));
}

/** Есть ли в отсеке материал, который можно подать. */
export function isLoaded(bay: AmsBay): boolean {
  return bay.tray !== null && (bay.tray.material !== null || bay.tray.color !== null);
}

/** Карточка склада для отсека по привязкам слот → катушка (`unit-slot` → id). */
export function catalogFor(
  bay: AmsBay,
  links: ReadonlyMap<string, string>,
  spools: readonly Spool[],
): CatalogCard {
  const id = links.get(bay.key);
  const spool = id ? spools.find((entry) => entry.id === id) : undefined;
  if (!spool) return { status: 'pending' };
  return {
    status: 'linked',
    manufacturer: spool.manufacturer,
    name: spool.name,
    remainingGrams: spool.remaining_weight_g,
    note: spool.note,
  };
}

/**
 * Уровень влажности AMS (1–5) как шкала сухости.
 *
 * shortcut: по сообщениям сообщества, больше — суше (5 — сухо); официально
 * не задокументировано — сверить на реальном AMS и при необходимости развернуть.
 */
export function dryness(level: number | null): { level: number; tone: 'dry' | 'ok' | 'wet' } | null {
  if (level === null || level < 1 || level > 5) return null;
  return { level, tone: level >= 4 ? 'dry' : level === 3 ? 'ok' : 'wet' };
}

/** Закончилась ли загрузка или выгрузка: по флагу активного трея в телеметрии. */
export function changeFinished(action: 'load' | 'unload', bay: AmsBay, units: readonly AmsUnit[]): boolean {
  const trays = units.flatMap((unit) => unit.trays.map((tray) => ({ unit: unit.index, tray })));
  if (action === 'unload') return !trays.some(({ tray }) => tray.active);
  return trays.some(({ unit, tray }) => unit === bay.unit && tray.slot === bay.slot && tray.active);
}

/** Команда подачи или выгрузки материала для отсека. */
export function changeCommand(bay: AmsBay, action: 'load' | 'unload'): PrinterCommand {
  return action === 'unload'
    ? { command: 'ams_unload' }
    : { command: 'ams_load', unit: bay.unit, slot: bay.slot, celsius: amsChangeCelsius(bay.tray?.material) };
}

/** Безопасный цвет катушки для заливки. */
export function trayColor(tray: AmsTray | null): string | null {
  const color = tray?.color ?? null;
  return color && /^#[0-9a-f]{6}$/i.test(color) ? color : null;
}
