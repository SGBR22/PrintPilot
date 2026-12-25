import { afterEach, describe, expect, it, vi } from 'vitest';

import { setLocale, tn } from '$lib/i18n';

import { loadState, type PhoneCounters, phoneSample, watchLoad } from './load.svelte';
import { brief, rows } from './text';

const counters: PhoneCounters = {
  cpu_ms: 1_000,
  at_ms: 50_000,
  cores: 8,
  app_memory: 300 * 1024 ** 2,
  system_memory: 5 * 1024 ** 3,
  total_memory: 8 * 1024 ** 3,
  temperature_tenths: 315,
  voltage_mv: 4_000,
  current: -500_000,
  plugged: false,
  thermal: 0,
};

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('нагрузка телефона', () => {
  it('считает долю процессора между замерами от всех ядер', () => {
    const next = { ...counters, cpu_ms: 1_800, at_ms: 52_000 };
    expect(phoneSample(next, counters, 0).app_cpu).toBeCloseTo(5);
    expect(phoneSample(next, null, 0).app_cpu).toBeNull();
    // Приложение долго было свёрнуто: средняя за час — не текущая нагрузка.
    expect(phoneSample({ ...next, at_ms: 9_000_000 }, counters, 0).app_cpu).toBeNull();
  });

  it('понимает ток в микро- и миллиамперах, на зарядке расход не показывает', () => {
    expect(phoneSample(counters, null, 0).phone?.watts).toBeCloseTo(2);
    expect(phoneSample({ ...counters, current: 500 }, null, 0).phone?.watts).toBeCloseTo(2);
    expect(phoneSample({ ...counters, plugged: true }, null, 0).phone?.watts).toBeNull();
  });

  it('недоступное значение — прочерк, а не ноль', () => {
    const { temperature_tenths: _t, voltage_mv: _v, current: _c, ...bare } = counters;
    const text = brief(phoneSample(bare, null, 0));
    expect(text).toContain('CPU —');
    expect(text).not.toContain(' 0 ');
    expect(rows(null).every(([, value]) => value === '—')).toBe(true);
  });
});

it('замеры идут, только пока показ включён', async () => {
  vi.useFakeTimers();
  vi.stubGlobal('document', { hidden: false, addEventListener: vi.fn(), removeEventListener: vi.fn() });
  const read = vi.fn(async () => phoneSample(counters, null, 0));
  const stop = watchLoad(read);
  await vi.advanceTimersByTimeAsync(4_100);
  expect(read).toHaveBeenCalledTimes(3);
  stop();
  await vi.advanceTimersByTimeAsync(10_000);
  expect(read).toHaveBeenCalledTimes(3);
  expect(loadState.sample).toBeNull();
});

it('подпись согласуется с числом', () => {
  setLocale('ru');
  const label = (count: number) => tn('overview.status.printing', count);
  expect([1, 2, 5, 11, 21].map(label)).toEqual(['печатает', 'печатают', 'печатают', 'печатают', 'печатает']);
  expect([1, 2, 5, 11, 21].map((count) => tn('overview.spools', count, { grams: 1 }).split(' ')[0])).toEqual(['катушка', 'катушки', 'катушек', 'катушек', 'катушка']);
  expect(tn('overview.status.offline', 1)).toBe('офлайн');
  setLocale('en');
  expect([1, 5].map((count) => tn('overview.status.printing', count))).toEqual(['printing', 'printing']);
  expect(tn('overview.spools', 1, { grams: 1 })).toBe('spools · 1 kg');
  setLocale('ru');
});
