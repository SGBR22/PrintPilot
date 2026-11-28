import { describe, expect, it } from 'vitest';

import { DEFAULT_MARGIN, placePanel, type AnchorRect } from './anchor';

const viewport = { width: 1440, height: 900 };
const boundary = { left: 248, right: 1440 };

function anchor(overrides: Partial<AnchorRect> = {}): AnchorRect {
  const left = overrides.left ?? 300;
  const top = overrides.top ?? 200;
  const width = overrides.width ?? 190;
  const height = overrides.height ?? 34;
  return {
    left,
    top,
    width,
    height,
    right: overrides.right ?? left + width,
    bottom: overrides.bottom ?? top + height,
  };
}

describe('placePanel', () => {
  it('ставит панель под кнопкой с выравниванием по правому краю', () => {
    const placement = placePanel(
      anchor({ left: 400, width: 190, right: 590 }),
      { width: 280, height: 320 },
      viewport,
      boundary,
    );
    expect(placement.placement).toBe('below');
    expect(placement.top).toBe(240);
    expect(placement.left).toBe(590 - 280);
    expect(placement.width).toBe(280);
  });

  it('не заезжает под боковую панель у левого края контента', () => {
    const placement = placePanel(
      anchor({ left: 260, top: 200 }),
      { width: 280, height: 320 },
      viewport,
      boundary,
    );
    expect(placement.left).toBeGreaterThanOrEqual(248 + DEFAULT_MARGIN);
  });

  it('у левого края выравнивает панель по левому краю кнопки', () => {
    const placement = placePanel(
      anchor({ left: 260, width: 190, right: 450 }),
      { width: 280, height: 320 },
      viewport,
      boundary,
    );
    expect(placement.left).toBe(260);
  });

  it('при нехватке места снизу открывается вверх', () => {
    const placement = placePanel(
      anchor({ top: 760, bottom: 794 }),
      { width: 280, height: 320 },
      viewport,
      boundary,
    );
    expect(placement.placement).toBe('above');
    expect(placement.top + 320).toBeLessThanOrEqual(760);
  });

  it('не выходит за правый край окна', () => {
    const placement = placePanel(
      anchor({ left: 1200, width: 200, right: 1400 }),
      { width: 320, height: 240 },
      viewport,
      boundary,
    );
    expect(placement.left + placement.width).toBeLessThanOrEqual(1440 - DEFAULT_MARGIN);
  });

  it('сужает панель в узком окне', () => {
    const narrowBoundary = { left: 72, right: 960 };
    const placement = placePanel(
      anchor({ left: 100, width: 160, right: 260 }),
      { width: 1000, height: 320 },
      { width: 960, height: 640 },
      narrowBoundary,
    );
    expect(placement.left).toBe(72 + DEFAULT_MARGIN);
    expect(placement.width).toBe(960 - DEFAULT_MARGIN - (72 + DEFAULT_MARGIN));
  });

  it('без boundary использует только края окна', () => {
    const placement = placePanel(
      anchor({ left: 20, width: 120, right: 140 }),
      { width: 280, height: 200 },
      viewport,
    );
    expect(placement.left).toBe(20);
    expect(placement.left).toBeGreaterThanOrEqual(DEFAULT_MARGIN);
  });

  it('панель выше окна прижимается к верху и остаётся видимой', () => {
    const placement = placePanel(
      anchor({ top: 100, bottom: 134 }),
      { width: 280, height: 2000 },
      viewport,
      boundary,
    );
    expect(placement.top).toBe(DEFAULT_MARGIN);
    expect(placement.placement).toBe('below');
  });

  it('не падает на нечисловых размерах', () => {
    const placement = placePanel(
      anchor(),
      { width: Number.NaN, height: Number.NaN },
      viewport,
      boundary,
    );
    expect(Number.isFinite(placement.left)).toBe(true);
    expect(Number.isFinite(placement.top)).toBe(true);
    expect(Number.isFinite(placement.width)).toBe(true);
  });
});
