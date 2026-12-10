import { describe, expect, it } from 'vitest';

import { celsiusAt, keyStep, parseTarget, pointAt, sanitizeTarget } from './dial';

describe('temperature dial', () => {
  it('maps ring angle to temperature clockwise from the top', () => {
    expect(celsiusAt(0, -10, 300, 5)).toBe(0);
    expect(celsiusAt(10, 0, 300, 5)).toBe(75);
    expect(celsiusAt(0, 10, 300, 5)).toBe(150);
    expect(celsiusAt(-10, 0, 300, 5)).toBe(225);
    expect(celsiusAt(10, 0, 110, 1)).toBe(28);
  });

  it('does not jump across the top while dragging', () => {
    expect(celsiusAt(1, -10, 300, 5, 290)).toBe(300);
    expect(celsiusAt(-1, -10, 300, 5, 10)).toBe(0);
  });

  it('places the handle on the ring', () => {
    const top = pointAt(0, 300, 34);
    expect(top.x).toBeCloseTo(42);
    expect(top.y).toBeCloseTo(8);
    expect(pointAt(150, 300, 34).y).toBeCloseTo(76);
  });

  it('parses and sanitises the target field', () => {
    expect(sanitizeTarget('050')).toBe('50');
    expect(sanitizeTarget('2a1o')).toBe('21');
    expect(sanitizeTarget('000')).toBe('0');
    expect(parseTarget('', 300)).toEqual({ ok: true, value: 0 });
    expect(parseTarget('215', 300)).toEqual({ ok: true, value: 215 });
    expect(parseTarget('350', 300)).toEqual({ ok: false, reason: 'range' });
    expect(parseTarget('-5', 300)).toEqual({ ok: false, reason: 'invalid' });
  });

  it('steps with keys and clamps to limits', () => {
    expect(keyStep('ArrowUp', 200, 300, false)).toBe(205);
    expect(keyStep('ArrowUp', 200, 300, true)).toBe(201);
    expect(keyStep('ArrowDown', 2, 300, false)).toBe(0);
    expect(keyStep('End', 0, 110, false)).toBe(110);
    expect(keyStep('Home', 90, 110, false)).toBe(0);
    expect(keyStep('a', 90, 110, false)).toBeNull();
  });
});
