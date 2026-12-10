import { describe, expect, it } from 'vitest';

import { activeSpeedPreset, homeCommand, jogCommand, normalizeStep } from './controls';

describe('controls commands', () => {
  it('jogs the labelled axis in the labelled direction by the selected step', () => {
    expect(jogCommand('x', 1, 10)).toEqual({ command: 'jog', axis: 'x', distance_mm: 10 });
    expect(jogCommand('y', -1, 5)).toEqual({ command: 'jog', axis: 'y', distance_mm: -5 });
    expect(jogCommand('z', -1, 1)).toEqual({ command: 'jog', axis: 'z', distance_mm: -1 });
  });

  it('homes everything, XY only or Z only', () => {
    expect(homeCommand()).toEqual({ command: 'home' });
    expect(homeCommand(['x', 'y'])).toEqual({ command: 'home_axes', axes: ['x', 'y'] });
    expect(homeCommand(['z'])).toEqual({ command: 'home_axes', axes: ['z'] });
  });

  it('keeps only steps the core accepts', () => {
    expect(normalizeStep(25)).toBe(25);
    expect(normalizeStep(0.1)).toBe(10);
    expect(normalizeStep(undefined)).toBe(10);
  });

  it('highlights the preset matching reported speed', () => {
    expect(activeSpeedPreset(100)).toBe(100);
    expect(activeSpeedPreset(149.6)).toBe(150);
    expect(activeSpeedPreset(120)).toBeNull();
    expect(activeSpeedPreset(null)).toBeNull();
  });
});
