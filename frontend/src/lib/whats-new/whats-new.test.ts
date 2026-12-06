import { describe, expect, it } from 'vitest';

import { shouldShowWhatsNew, WHATS_NEW_VERSION } from './whats-new';

describe('shouldShowWhatsNew', () => {
  it('показывает окно на 0.5.x, пока оно не просмотрено', () => {
    expect(shouldShowWhatsNew('0.5.0', '')).toBe(true);
    expect(shouldShowWhatsNew('0.5.3', '')).toBe(true);
    expect(shouldShowWhatsNew('0.5.0-rc.1', '')).toBe(true);
  });

  it('не показывает окно повторно', () => {
    expect(shouldShowWhatsNew('0.5.0', WHATS_NEW_VERSION)).toBe(false);
    expect(shouldShowWhatsNew('0.5.3', WHATS_NEW_VERSION)).toBe(false);
  });

  it('не показывает окно вне 0.5', () => {
    expect(shouldShowWhatsNew('0.4.0', '')).toBe(false);
    expect(shouldShowWhatsNew('0.6.0', '')).toBe(false);
    expect(shouldShowWhatsNew('1.5.0', '')).toBe(false);
    expect(shouldShowWhatsNew('', '')).toBe(false);
  });
});
