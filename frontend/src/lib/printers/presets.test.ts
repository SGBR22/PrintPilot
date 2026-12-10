import { describe, expect, it } from 'vitest';

import { COOLDOWN_COMMANDS, amsChangeCelsius, effectivePresets, heatCommands, MATERIAL_PRESETS, presetError, presetFor } from './presets';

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

  it('uses custom presets when the user has any', () => {
    const custom = [{ material: 'PLA+', nozzle: 215, bed: 55 }];
    expect(effectivePresets([])).toBe(MATERIAL_PRESETS);
    expect(effectivePresets(custom)).toBe(custom);
    expect(presetFor('pla+ silk', custom)?.nozzle).toBe(215);
  });

  it('validates editor rows like the core', () => {
    expect(presetError({ material: 'PLA', nozzle: 220, bed: 60 })).toBeNull();
    expect(presetError({ material: ' ', nozzle: 220, bed: 60 })).toBe('material');
    expect(presetError({ material: 'PLA', nozzle: 351, bed: 60 })).toBe('nozzle');
    expect(presetError({ material: 'PLA', nozzle: 220, bed: 131 })).toBe('bed');
  });
});
