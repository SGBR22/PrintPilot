import { describe, expect, it } from 'vitest';

import { COOLDOWN_COMMANDS, amsChangeCelsius, heatCommands, presetFor } from './presets';

describe('material presets', () => {
  it('matches AMS material names to presets', () => {
    expect(presetFor('PLA Basic')?.material).toBe('PLA');
    expect(presetFor('PETG-CF')?.material).toBe('PETG');
    expect(presetFor('pa-cf')?.material).toBe('PA');
    expect(presetFor('PVA')).toBeNull();
    expect(presetFor(null)).toBeNull();
  });

  it('clamps heat commands to printer limits', () => {
    const pc = presetFor('PC')!;
    expect(heatCommands(pc, { nozzle_max: 300, bed_max: 100 })).toEqual([
      { command: 'set_temperature', heater: 'nozzle', celsius: 280 },
      { command: 'set_temperature', heater: 'bed', celsius: 100 },
    ]);
  });

  it('cools down both heaters', () => {
    expect(COOLDOWN_COMMANDS.map((command) => 'celsius' in command && command.celsius)).toEqual([0, 0]);
  });

  it('picks AMS change temperature by material', () => {
    expect(amsChangeCelsius('ABS')).toBe(260);
    expect(amsChangeCelsius('unknown')).toBeUndefined();
  });
});
