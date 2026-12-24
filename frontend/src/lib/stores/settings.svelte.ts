/**
 * Состояние настроек: оптимистичное обновление с откатом при ошибке.
 *
 * Источник истины — SQLite на стороне ядра. После успешного ответа состояние
 * переустанавливается из ответа, поэтому интерфейс не расходится с базой.
 */

import { getSettings, patchSettings } from '$lib/api/client';
import { errorMessage } from '$lib/api/errors';
import { DEFAULT_SETTINGS } from '$lib/api/types';
import type { SettingsPatch, SettingsValues } from '$lib/api/types';
import { device } from '$lib/device';
import { setLocale } from '$lib/i18n';
import { applyEffects } from '$lib/theme/effects';
import { applyPalette, applyReduceMotion, applyThemePreference } from '$lib/theme/theme';
import { applyFrame } from '$lib/window/frame.svelte';

import { keepOwn, phoneValues } from './phone-settings';

export type SettingsStatus = 'idle' | 'loading' | 'saving' | 'saved' | 'error';

export const settingsState = $state({
  values: { ...DEFAULT_SETTINGS },
  schemaVersion: 1,
  updatedAt: null as string | null,
  status: 'idle' as SettingsStatus,
  loaded: false,
  error: null as string | null,
});

/** Применяет визуальные следствия настроек к документу. */
export function applyPreferences(values: SettingsValues): void {
  applyThemePreference(values.theme);
  applyPalette(values.palette);
  applyEffects(values.palette, values.theme_effects);
  void applyFrame(values.palette);
  applyReduceMotion(values.reduce_motion);
  setLocale(values.locale);
}

const shown = (values: SettingsValues): SettingsValues => (device.phone ? phoneValues(values) : values);

/** Вид телефона известен до ответа ядра: связь для него не нужна. */
export function showOwnSettings(): void {
  settingsState.values = shown(settingsState.values);
  settingsState.loaded = true;
  applyPreferences(settingsState.values);
}

/** Загружает настройки из ядра. */
export async function loadSettings(): Promise<void> {
  settingsState.status = 'loading';
  try {
    const response = await getSettings();
    settingsState.values = shown(response.values);
    settingsState.schemaVersion = response.schema_version;
    settingsState.updatedAt = response.updated_at;
    settingsState.loaded = true;
    settingsState.error = null;
    settingsState.status = 'idle';
    applyPreferences(settingsState.values);
  } catch (error) {
    settingsState.status = 'error';
    settingsState.error = errorMessage(error);
  }
}

/** Обновляет одно поле настроек. */
export function updateSetting<K extends keyof SettingsValues>(
  key: K,
  value: SettingsValues[K],
): Promise<boolean> {
  return updateSettings({ [key]: value } as SettingsPatch);
}

/** Отправляет частичное обновление с откатом при ошибке. */
export async function updateSettings(patch: SettingsPatch): Promise<boolean> {
  const previous = { ...settingsState.values };
  const optimistic = { ...previous, ...patch };

  settingsState.values = optimistic;
  settingsState.status = 'saving';
  applyPreferences(optimistic);

  const sent = device.phone ? keepOwn(patch) : patch;
  if (Object.keys(sent).length === 0) {
    settingsState.status = 'saved';
    return true;
  }

  try {
    const response = await patchSettings(sent);
    settingsState.values = shown(response.values);
    settingsState.schemaVersion = response.schema_version;
    settingsState.updatedAt = response.updated_at;
    settingsState.loaded = true;
    settingsState.error = null;
    settingsState.status = 'saved';
    applyPreferences(settingsState.values);
    return true;
  } catch (error) {
    settingsState.values = previous;
    settingsState.status = 'error';
    settingsState.error = errorMessage(error);
    applyPreferences(previous);
    return false;
  }
}
