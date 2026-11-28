import { describe, expect, it } from 'vitest';

import {
  DARK_MIN_LUMINANCE,
  LIGHT_MAX_LUMINANCE,
  parseHex,
  relativeLuminance,
  ringColor,
  toHex,
} from './color';

describe('parseHex / toHex', () => {
  it('разбирает и собирает цвет без потерь', () => {
    expect(parseHex('#ff8a00')).toEqual({ r: 255, g: 138, b: 0 });
    expect(toHex({ r: 255, g: 138, b: 0 })).toBe('#ff8a00');
  });

  it('не падает на неверном значении', () => {
    const fallback = parseHex('orange');
    expect(toHex(fallback)).toMatch(/^#[0-9a-f]{6}$/);
  });

  it('округляет и ограничивает каналы', () => {
    expect(toHex({ r: 300, g: -20, b: 127.6 })).toBe('#ff0080');
  });
});

describe('relativeLuminance', () => {
  it('считает крайние значения', () => {
    expect(relativeLuminance({ r: 255, g: 255, b: 255 })).toBeCloseTo(1, 3);
    expect(relativeLuminance({ r: 0, g: 0, b: 0 })).toBeCloseTo(0, 6);
  });
});

describe('ringColor', () => {
  it('оставляет читаемый цвет без изменений', () => {
    expect(ringColor('#d71921', 'light')).toBe('#d71921');
    expect(ringColor('#ff8a00', 'dark')).toBe('#ff8a00');
  });

  it('затемняет почти белый филамент на светлой теме', () => {
    const color = ringColor('#ffffff', 'light');
    expect(color).not.toBe('#ffffff');
    expect(relativeLuminance(parseHex(color))).toBeLessThanOrEqual(LIGHT_MAX_LUMINANCE);
  });

  it('осветляет почти чёрный филамент на тёмной теме', () => {
    const color = ringColor('#000000', 'dark');
    expect(color).not.toBe('#000000');
    expect(relativeLuminance(parseHex(color))).toBeGreaterThanOrEqual(DARK_MIN_LUMINANCE);
  });

  it('сохраняет оттенок: красный остаётся красным', () => {
    const { r, g, b } = parseHex(ringColor('#ffe0e0', 'light'));
    expect(r).toBeGreaterThan(g);
    expect(r).toBeGreaterThan(b);
  });

  it('всегда возвращает валидный цвет', () => {
    for (const hex of ['#ffffff', '#000000', '#7f7f7f', '#00ff00', '#ff00ff']) {
      for (const theme of ['light', 'dark'] as const) {
        expect(ringColor(hex, theme)).toMatch(/^#[0-9a-f]{6}$/);
      }
    }
  });
});
