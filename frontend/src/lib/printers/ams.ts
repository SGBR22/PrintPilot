/**
 * Модель виджета AMS: слоты юнита, сведения о катушке и доступные действия.
 *
 * Сведения о катушке делятся на две части: то, что сообщает принтер
 * (материал, цвет, остаток), и карточку со склада. Карточка пока не
 * связывается — `catalogFor` возвращает состояние `pending`, а виджет
 * показывает заглушку. Когда появится связь слота AMS с катушкой склада,
 * достаточно заменить `catalogFor`: разметка виджета от этого не меняется.
 */

import type { AmsTray, AmsUnit, PrinterCommand } from '$lib/api/printers';

/** Сколько слотов в юните AMS: виджет всегда рисует четыре отсека. */
export const AMS_SLOTS = 4;

/** Задержка перед увеличением катушки при наведении, мс. */
export const HOVER_DELAY_MS = 450;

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

/**
 * Карточка склада для отсека.
 *
 * shortcut: связи слота AMS с катушкой склада ещё нет — всегда `pending`;
 * заменить запросом к складу, когда появится привязка.
 */
export function catalogFor(_bay: AmsBay): CatalogCard {
  return { status: 'pending' };
}

/** Команда подачи или выгрузки материала для отсека. */
export function changeCommand(bay: AmsBay, action: 'load' | 'unload'): PrinterCommand {
  return action === 'unload'
    ? { command: 'ams_unload' }
    : { command: 'ams_load', unit: bay.unit, slot: bay.slot };
}

/** Безопасный цвет катушки для заливки. */
export function trayColor(tray: AmsTray | null): string | null {
  const color = tray?.color ?? null;
  return color && /^#[0-9a-f]{6}$/i.test(color) ? color : null;
}
