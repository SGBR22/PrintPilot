import { describe, expect, it } from 'vitest';

import type { AmsUnit } from '$lib/api/printers';

import { bays, catalogFor, changeCommand, isLoaded, trayColor } from './ams';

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
    expect(catalogFor(bays(unit)[0]!)).toEqual({ status: 'pending' });
  });
});
