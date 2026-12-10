import { describe, expect, it } from 'vitest';

import type { AmsUnit } from '$lib/api/printers';

import { bays, catalogFor, changeCommand, changeFinished, dryness, isLoaded, trayColor } from './ams';
import type { Spool } from '$lib/api/types';

const unit: AmsUnit = {
  index: 1,
  humidity: 3,
  temperature: 34,
  trays: [
    { slot: 0, material: 'PETG', color: '#FF0000', remaining_percent: 32, active: false },
    { slot: 2, material: 'PLA', color: 'oops', remaining_percent: null, active: true },
  ],
};

describe('ams', () => {
  it('всегда даёт четыре отсека по порядку слотов', () => {
    const list = bays(unit);
    expect(list.map((bay) => bay.slot)).toEqual([0, 1, 2, 3]);
    expect(list[1]?.tray).toBeNull();
    expect(list[2]?.tray?.active).toBe(true);
    expect(list[3]?.key).toBe('1-3');
  });

  it('пустой отсек не подаётся, цвет проверяется', () => {
    const [first, empty, third] = bays(unit);
    expect(isLoaded(first!)).toBe(true);
    expect(isLoaded(empty!)).toBe(false);
    expect(trayColor(first!.tray)).toBe('#FF0000');
    expect(trayColor(third!.tray)).toBeNull();
  });

  it('команды подачи адресуют юнит и слот', () => {
    const bay = bays(unit)[2]!;
    expect(changeCommand(bay, 'load')).toEqual({ command: 'ams_load', unit: 1, slot: 2, celsius: 220 });
    expect(changeCommand(bay, 'unload')).toEqual({ command: 'ams_unload' });
  });

  it('карточка склада пока в разработке', () => {
    const spool = { id: 's1', manufacturer: 'Bambu', name: 'PLA Basic', remaining_weight_g: 640, note: null } as Spool;
    expect(catalogFor(bays(unit)[0]!, new Map(), [spool])).toEqual({ status: 'pending' });
    expect(catalogFor(bays(unit)[0]!, new Map([[bays(unit)[0]!.key, 's1']]), [spool])).toMatchObject({
      status: 'linked',
      name: 'PLA Basic',
      remainingGrams: 640,
    });
  });

  it('maps the humidity level to a dryness scale', () => {
    expect(dryness(5)).toEqual({ level: 5, tone: 'dry' });
    expect(dryness(3)?.tone).toBe('ok');
    expect(dryness(1)?.tone).toBe('wet');
    expect(dryness(null)).toBeNull();
    expect(dryness(0)).toBeNull();
  });

  it('knows when load and unload have finished', () => {
    const bay = bays(unit)[2]!;
    const loaded = [{ ...unit, trays: unit.trays.map((tray) => ({ ...tray, active: tray.slot === 2 })) }];
    const idle = [{ ...unit, trays: unit.trays.map((tray) => ({ ...tray, active: false })) }];
    expect(changeFinished('load', bay, loaded)).toBe(true);
    expect(changeFinished('load', bay, idle)).toBe(false);
    expect(changeFinished('unload', bay, idle)).toBe(true);
    expect(changeFinished('unload', bay, loaded)).toBe(false);
  });
});
