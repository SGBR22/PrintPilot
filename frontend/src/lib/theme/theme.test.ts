import { afterEach, describe, expect, it, vi } from 'vitest';

import { applyPalette, readCachedPalette, resolveTheme } from './theme';

describe('resolveTheme', () => {
  it('следует системной настройке в режиме system', () => {
    expect(resolveTheme('system', true)).toBe('dark');
    expect(resolveTheme('system', false)).toBe('light');
  });

  it('игнорирует системную настройку при явном выборе', () => {
    expect(resolveTheme('light', true)).toBe('light');
    expect(resolveTheme('dark', false)).toBe('dark');
  });
});

describe('палитра', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  function stubStorage(initial: Record<string, string> = {}): Map<string, string> {
    const store = new Map(Object.entries(initial));
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => void store.set(key, value),
    });
    return store;
  }

  it('ставит data-palette и кэширует выбор', () => {
    const store = stubStorage();
    const root = { dataset: {} } as HTMLElement;
    applyPalette('nothing', root);
    expect(root.dataset.palette).toBe('nothing');
    expect(store.get('pp.palette')).toBe('nothing');
    expect(readCachedPalette()).toBe('nothing');
  });

  it('кэширует палитру «Стекло»', () => {
    stubStorage({ 'pp.palette': 'glass' });
    expect(readCachedPalette()).toBe('glass');
  });

  it('неизвестное или пустое значение в кэше — нейтральная палитра', () => {
    stubStorage({ 'pp.palette': 'neon' });
    expect(readCachedPalette()).toBe('atlas');
    stubStorage();
    expect(readCachedPalette()).toBe('atlas');
  });
});
