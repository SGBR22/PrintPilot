import { describe, expect, it } from 'vitest';

import { activeSpeedPreset, homeCommand, jogCommand, normalizeStep } from './controls';
import type { PrinterSnapshot } from '$lib/api/printers';
import { bambuModelName, commandsRejected } from './format';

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

describe('commandsRejected', () => {
  const snap = (print_error: number | null, hms_codes: number[] | null = null) =>
    ({ telemetry: { print_error, hms_codes } }) as unknown as PrinterSnapshot;

  it('recognises Bambu command verification failure 0x10007', () => {
    expect(commandsRejected(snap(65543))).toBe(true);
    expect(commandsRejected(snap(0, [0x10007]))).toBe(true);
  });

  it('ignores other errors and missing telemetry', () => {
    expect(commandsRejected(snap(0x0500400e))).toBe(false);
    expect(commandsRejected(snap(null))).toBe(false);
    expect(commandsRejected(undefined)).toBe(false);
  });
});

describe('bambuModelName', () => {
  it('maps SSDP model codes and keeps unknown ones', () => {
    expect(bambuModelName('C12')).toBe('P1S');
    expect(bambuModelName('bl-p001')).toBe('X1 Carbon');
    expect(bambuModelName('Z99')).toBe('Z99');
  });
});
