import { describe, expect, it } from 'vitest';

import { PALETTES } from '$lib/api/types';

import { TOGGLES, defaultEffects, resolveEffects, supports, withEffect } from './effects';
import { isSlow } from './lite.svelte';

describe('эффекты темы', () => {
  it('хранит только отличия от задуманного', () => {
    const changed = withEffect({}, 'rain', 'speed', 50);
    expect(changed).toEqual({ rain: { speed: 50 } });
    expect(resolveEffects('rain', changed).speed).toBe(50);
    expect(resolveEffects('atlas', changed)).toEqual(defaultEffects('atlas'));

    const back = withEffect(changed, 'rain', 'speed', defaultEffects('rain').speed);
    expect(back.rain ?? {}).toEqual({});
    // Исходные значения не портятся: к ним возвращаются при ошибке сохранения.
    expect(changed).toEqual({ rain: { speed: 50 } });
  });

  it('у каждой темы есть что настроить, а украшения — только у своих', () => {
    for (const palette of PALETTES) {
      expect(TOGGLES.filter((toggle) => supports(palette, toggle)).length).toBeGreaterThanOrEqual(4);
    }
    expect(supports('toon', 'extras')).toBe(true);
    expect(supports('atlas', 'extras')).toBe(false);
    expect(supports('glass', 'frost')).toBe(true);
    expect(supports('atlas', 'frost')).toBe(false);
  });
});

describe('просадка кадров', () => {
  it('сравнивает с обычным кадром этого экрана', () => {
    expect(isSlow(16.7, 16.7)).toBe(false);
    expect(isSlow(8, 5.6)).toBe(false);
    expect(isSlow(16.7, 5.6)).toBe(true);
    expect(isSlow(33, 33)).toBe(true);
  });
});
