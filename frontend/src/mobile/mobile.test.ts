import { still } from './stills';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { render } from 'svelte/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke, Channel: class { onmessage: unknown } }));

import { createSpool, getJobPreview, updateSpool } from '$lib/api/client';
import type { PrinterSnapshot } from '$lib/api/printers';
import { setTransport } from '$lib/api/transport';
import { DEFAULT_SETTINGS } from '$lib/api/types';
import { changedTopics } from '$lib/stores/changes.svelte';
import { keepOwn, PHONE_PALETTES, phoneValues } from '$lib/stores/phone-settings';

import { backStep, DEFAULT_TABS, readOrder, readTabs, shift, toggleTab } from './tabs';
import PrinterScreen from './PrinterScreen.svelte';
import { phoneTransport } from './transport';

const SPOOL = {} as Parameters<typeof createSpool>[0];

describe('доставка через оболочку', () => {
  beforeEach(() => setTransport(phoneTransport));
  afterEach(() => {
    setTransport();
    invoke.mockReset();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('передаёт номер новой записи и версию правимой', async () => {
    invoke.mockResolvedValue({ status: 200, body: '{}' });
    await createSpool(SPOOL, 'new-id');
    await updateSpool('a', SPOOL, 'v1');
    expect(invoke.mock.calls[0]).toEqual(['core_request', expect.objectContaining({ method: 'POST', path: '/spools', id: 'new-id' })]);
    expect(invoke.mock.calls[1]?.[1]).toMatchObject({ method: 'PATCH', base: 'v1', body: '{}' });
  });

  it('различает отказ ядра, чужой сертификат и обрыв', async () => {
    invoke.mockResolvedValueOnce({ status: 409, body: '{"error":{"code":"conflict","message":"x"}}' });
    await expect(updateSpool('a', SPOOL, 'v1')).rejects.toMatchObject({ code: 'conflict' });
    invoke.mockRejectedValueOnce({ code: 'certificate', message: 'x' });
    await expect(createSpool(SPOOL)).rejects.toMatchObject({ code: 'certificate' });
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('', { status: 502 })));
    await expect(getJobPreview('a')).rejects.toMatchObject({ code: 'network' });
  });

  it('по истечении времени отменяет запрос и в оболочке', async () => {
    vi.useFakeTimers();
    invoke.mockImplementation((command: string) => (command === 'core_cancel' ? Promise.resolve() : new Promise((_, reject) => setTimeout(() => reject({ code: 'network' }), 9_000))));
    const result = expect(createSpool(SPOOL)).rejects.toMatchObject({ code: 'timeout' });
    await vi.advanceTimersByTimeAsync(10_000);
    await result;
    const request = invoke.mock.calls[0]?.[1].request;
    expect(invoke).toHaveBeenCalledWith('core_cancel', { request });
  });
});

describe('настройки телефона', () => {
  it('в ядро уходят только общие', () => {
    const store = new Map<string, string>();
    vi.stubGlobal('localStorage', { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => store.set(key, value) });
    const presets = [{ material: 'PLA', nozzle: 200, bed: 60 }];
    expect(keepOwn({ palette: 'resin', theme: 'dark', heat_presets: presets })).toEqual({ heat_presets: presets });
    const values = phoneValues({ ...DEFAULT_SETTINGS, palette: 'toon', locale: 'en', heat_presets: presets });
    expect(values).toMatchObject({ palette: 'resin', theme: 'dark', locale: 'ru', heat_presets: presets });
    // Настольная тема не должна оставить экран без фона.
    keepOwn({ palette: 'toon' });
    expect(phoneValues(DEFAULT_SETTINGS).palette).toBe('layers');
    vi.unstubAllGlobals();
  });
});

describe('вкладки', () => {
  it('держит от двух до четырёх и переживает испорченную запись', () => {
    expect(readTabs('x')).toEqual(DEFAULT_TABS);
    expect(readTabs(['lab', 'lab', 'nope'])).toEqual(DEFAULT_TABS);
    expect(readTabs(['lab', 'history'])).toEqual(['lab', 'history']);
    expect(toggleTab(['lab', 'history'], 'lab')).toBeNull();
    expect(toggleTab(DEFAULT_TABS, 'lab')).toBeNull();
    expect(toggleTab(['lab', 'history'], 'printers')).toEqual(['lab', 'history', 'printers']);
    expect(shift(['a', 'b', 'c'], 'b', -1)).toEqual(['b', 'a', 'c']);
    expect(shift(['a', 'b'], 'b', 1)).toEqual(['a', 'b']);
    expect(readOrder(['usage'])[0]).toBe('usage');
  });

  it('«Назад» сначала закрывает окно, потом поднимается на уровень выше', () => {
    expect(backStep('#/printers/1', true, 'dashboard')).toEqual({ kind: 'close' });
    expect(backStep('#/ams-import/1', false, 'dashboard')).toEqual({ kind: 'go', hash: '#/printers/1' });
    expect(backStep('#/printers/1', false, 'dashboard')).toEqual({ kind: 'go', hash: '#/printers' });
    expect(backStep('#/settings/look', false, 'dashboard')).toEqual({ kind: 'go', hash: '#/settings' });
    expect(backStep('#/history?x=1', false, 'dashboard')).toEqual({ kind: 'go', hash: '#/dashboard' });
    expect(backStep('#/dashboard', false, 'dashboard')).toEqual({ kind: 'leave' });
  });
});

it('после перезапуска ядра перечитываются все темы, при первом снимке — ни одной', () => {
  const at = (epoch: string, spools: number) => ({ epoch, topics: { spools, lab: 1 } });
  expect(changedTopics(null, at('a', 1))).toEqual([]);
  expect(changedTopics(at('a', 1), at('a', 2))).toEqual(['spools']);
  expect(changedTopics(at('a', 1), at('b', 1))).toEqual(['spools', 'lab']);
});

describe('камера на экране принтера', () => {
  const source = readFileSync(fileURLToPath(new URL('./PrinterScreen.svelte', import.meta.url)), 'utf-8');
  const screen = (camera: boolean) => {
    const snapshot = {
      printer: { id: 'p', name: 'P', serial: 's', model: null, connection: { type: 'cloud', account_id: 'a' } },
      connection: 'connected',
      stale: false,
      telemetry: { state: 'IDLE', ams: null, fans: [], lights: [], chamber_celsius: null, nozzle_celsius: 20, nozzle_target_celsius: 0, bed_celsius: 20, bed_target_celsius: 0 },
      capabilities: { camera, camera_mode: camera ? 'local' : 'none', macros: [], controls: true, jog: true, ams: false },
    } as unknown as PrinterSnapshot;
    const noop = () => {};
    return render(PrinterScreen, { props: { snapshot, online: true, onedit: noop, ondelete: noop, onreauth: noop } }).body;
  };

  it('одна и живёт вне вкладок, поэтому переход её не пересоздаёт', () => {
    expect(source.match(/<PrinterCamera /g)).toHaveLength(1);
    expect(source).not.toContain('<CameraWidget');
    expect(source.indexOf('<PrinterCamera ')).toBeLessThan(source.indexOf('{#key part}'));
    expect(screen(true)).toContain('class="pinned');
  });

  it('у принтера без камеры пустого места нет', () => {
    expect(screen(false)).not.toContain('class="pinned');
  });
});

describe('темы телефона', () => {
  const css = readFileSync(fileURLToPath(new URL('./themes.css', import.meta.url)), 'utf-8').replaceAll('\r', '');
  const block = (selector: string): Record<string, string> => {
    const start = css.indexOf(`\n${selector} {`);
    return Object.fromEntries([...css.slice(start, css.indexOf('}', start)).matchAll(/(--pp-[\w-]+): (#[0-9a-f]{6});/g)].map((m) => [m[1]!, m[2]!]));
  };
  const light = (hex: string): number => {
    const [r, g, b] = [1, 3, 5].map((at) => {
      const v = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    }) as [number, number, number];
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const contrast = (a: string, b: string): number => {
    const [lo, hi] = [light(a), light(b)].sort((x, y) => x - y) as [number, number];
    return (hi + 0.05) / (lo + 0.05);
  };

  it.each(PHONE_PALETTES.flatMap((name) => [`[data-palette='${name}']`, `[data-palette='${name}'][data-theme='dark']`]))('%s читается', (selector) => {
    const c = block(selector);
    for (const [fg, bg, min] of [
      ['ink', 'bg', 7], ['ink', 'surface', 7], ['ink-soft', 'surface', 4.5], ['ink-muted', 'surface', 4.5], ['ink-muted', 'bg', 4.5], ['ink-muted', 'surface-2', 4.5],
      ['accent', 'surface', 4.5], ['accent-ink', 'accent', 4.5], ['danger', 'surface', 4.5], ['danger-ink', 'danger', 4.5],
      ['success', 'surface', 3], ['warning', 'surface', 3], ['data-1', 'surface', 3], ['data-2', 'surface', 3], ['data-3', 'surface', 3], ['data-4', 'surface', 3], ['data-5', 'surface', 3],
    ] as const) {
      expect(contrast(c[`--pp-${fg}`]!, c[`--pp-${bg}`]!), `${fg} на ${bg}`).toBeGreaterThanOrEqual(min);
    }
  });
});

it('экран телефона не рисуется постоянно: ни шейдеров, ни замеров плавности', () => {
  const sources = import.meta.glob<string>('./*.{svelte,ts}', { eager: true, query: '?raw', import: 'default' });
  for (const [file, text] of Object.entries(sources)) {
    if (file.endsWith('.test.ts')) continue;
    expect(text, file).not.toMatch(/runScene|watchSmoothness/);
  }
});

it('у каждой темы есть фоны и уменьшенные копии', () => {
  for (const palette of PHONE_PALETTES)
    for (const mode of ['dark', 'light'] as const)
      for (const small of [false, true]) expect(still(palette, mode, small), `${palette}-${mode}`).toBeTruthy();
});
