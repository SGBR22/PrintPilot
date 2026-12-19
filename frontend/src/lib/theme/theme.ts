/**
 * Тема оформления.
 *
 * Значение хранится в настройках ядра (SQLite); в `localStorage` лежит только
 * копия для мгновенного применения до ответа API, чтобы не было вспышки
 * неверной темы при старте.
 */

import type { Palette, ThemePreference } from '$lib/api/types';
import { setResolvedTheme } from './theme-state.svelte';

export type ResolvedTheme = 'light' | 'dark';

const STORAGE_KEY = 'pp.theme';
const PALETTE_STORAGE_KEY = 'pp.palette';
const SYSTEM_QUERY = '(prefers-color-scheme: dark)';

let activePreference: ThemePreference = 'system';
let mediaQuery: MediaQueryList | null = null;
let mediaListener: ((event: MediaQueryListEvent) => void) | null = null;

/** Чистая функция: какую тему показывать при данной настройке. */
export function resolveTheme(
  preference: ThemePreference,
  systemPrefersDark: boolean,
): ResolvedTheme {
  if (preference === 'system') return systemPrefersDark ? 'dark' : 'light';
  return preference;
}

/** Системная тема; без `window` (тесты, SSR) считаем тёмной. */
export function currentSystemTheme(): ResolvedTheme {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return 'dark';
  }
  return window.matchMedia(SYSTEM_QUERY).matches ? 'dark' : 'light';
}

/** Применяет тему к корневому элементу. */
export function applyResolvedTheme(
  theme: ResolvedTheme,
  root: HTMLElement = document.documentElement,
): void {
  root.dataset.theme = theme;
  setResolvedTheme(theme);
}

/** Применяет настройку темы, кэширует её и подписывается на системные изменения. */
export function applyThemePreference(
  preference: ThemePreference,
  root: HTMLElement = document.documentElement,
): void {
  activePreference = preference;
  writeCache(preference);
  applyResolvedTheme(resolveTheme(preference, currentSystemTheme() === 'dark'), root);
  watchSystemTheme(root);
}

/** Текущая выбранная настройка. */
export function currentThemePreference(): ThemePreference {
  return activePreference;
}

/** Применяет режим уменьшенной анимации. */
export function applyReduceMotion(
  reduce: boolean,
  root: HTMLElement = document.documentElement,
): void {
  root.dataset.motion = reduce ? 'reduced' : 'full';
}

/** Применяет палитру к корневому элементу и кэширует её для первого рендера. */
export function applyPalette(palette: Palette, root: HTMLElement = document.documentElement): void {
  root.dataset.palette = palette;
  writeKey(PALETTE_STORAGE_KEY, palette);
}

/** Палитра из кэша; неизвестное значение считается нейтральной палитрой. */
export function readCachedPalette(): Palette {
  const raw = readKey(PALETTE_STORAGE_KEY);
  return raw === 'nothing' || raw === 'glass' || raw === 'blueprint' ? raw : 'atlas';
}

/** Стартовая инициализация до монтирования интерфейса. */
export function initTheme(root: HTMLElement = document.documentElement): void {
  applyThemePreference(readCache() ?? 'system', root);
  applyPalette(readCachedPalette(), root);
}

function watchSystemTheme(root: HTMLElement): void {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;

  if (mediaQuery && mediaListener) {
    mediaQuery.removeEventListener('change', mediaListener);
  }

  mediaQuery = window.matchMedia(SYSTEM_QUERY);
  mediaListener = (event: MediaQueryListEvent) => {
    if (activePreference !== 'system') return;
    applyResolvedTheme(event.matches ? 'dark' : 'light', root);
  };
  mediaQuery.addEventListener('change', mediaListener);
}

function readCache(): ThemePreference | null {
  const raw = readKey(STORAGE_KEY);
  if (raw === 'system' || raw === 'light' || raw === 'dark') return raw;
  return null;
}

function writeCache(preference: ThemePreference): void {
  writeKey(STORAGE_KEY, preference);
}

function readKey(key: string): string | null {
  if (typeof localStorage === 'undefined') return null;
  try {
    return localStorage.getItem(key);
  } catch {
    // приватный режим браузера: кэш недоступен, это не ошибка
    return null;
  }
}

function writeKey(key: string, value: string): void {
  if (typeof localStorage === 'undefined') return;
  try {
    localStorage.setItem(key, value);
  } catch {
    // приватный режим браузера: кэш недоступен, это не ошибка
  }
}
