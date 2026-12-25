/**
 * Настройки вида на телефоне свои: темы и язык компьютера он не меняет.
 * Общими остаются только пресеты прогрева (`SHARED_SETTINGS` в `pp-api`).
 */
import { DEFAULT_SETTINGS } from '$lib/api/types';
import type { PhonePalette, SettingsPatch, SettingsValues } from '$lib/api/types';

const KEY = 'pp.view';
const SHARED: readonly (keyof SettingsValues)[] = ['heat_presets'];

/** Темы телефона в порядке показа; первая — по умолчанию. */
export const PHONE_PALETTES: readonly PhonePalette[] = ['layers', 'resin', 'titan', 'eclipse', 'dunes', 'malachite', 'marble', 'velvet', 'lava', 'vinyl'];

function readOwn(): SettingsPatch {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {};
  } catch {
    return {};
  }
}

/** Общие значения берутся из ядра, остальные — с телефона. */
export function phoneValues(core: SettingsValues): SettingsValues {
  const values = { ...DEFAULT_SETTINGS, ...readOwn() };
  for (const key of SHARED) Object.assign(values, { [key]: core[key] });
  if (!(PHONE_PALETTES as readonly string[]).includes(values.palette)) values.palette = 'layers';
  return values;
}

/** Сохраняет своё на телефоне и возвращает то, что надо отправить в ядро. */
export function keepOwn(patch: SettingsPatch): SettingsPatch {
  const own: Record<string, unknown> = { ...readOwn() };
  const shared: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(patch)) {
    if ((SHARED as readonly string[]).includes(key)) shared[key] = value;
    else own[key] = value;
  }
  localStorage.setItem(KEY, JSON.stringify(own));
  return shared;
}
