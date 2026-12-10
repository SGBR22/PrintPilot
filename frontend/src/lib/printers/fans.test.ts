import { describe, expect, it } from 'vitest';

import { FAN_PENDING_MS, isSettled, shownPercent, spinSeconds } from './fans';

describe('fan pending value', () => {
  it('keeps the chosen value until the printer catches up', () => {
    const pending = { value: 75, since: 1000 };
    expect(shownPercent(20, pending, 1500)).toBe(75);
    expect(isSettled(20, pending, 1500)).toBe(false);
    expect(shownPercent(73, pending, 2000)).toBe(73);
    expect(isSettled(73, pending, 2000)).toBe(true);
  });

  it('falls back to the report after the timeout', () => {
    const pending = { value: 75, since: 0 };
    expect(shownPercent(20, pending, FAN_PENDING_MS + 1)).toBe(20);
    expect(isSettled(20, pending, FAN_PENDING_MS + 1)).toBe(true);
  });

  it('shows zero without a report or pending value', () => {
    expect(shownPercent(null, undefined, 0)).toBe(0);
  });

  it('spins faster at higher speed and stops at zero', () => {
    expect(spinSeconds(0)).toBeNull();
    expect(spinSeconds(100)!).toBeLessThan(spinSeconds(20)!);
  });
});
