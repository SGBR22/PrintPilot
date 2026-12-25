/** Возможности телефона, которых нет в WebView. В браузере все вызовы — пустые. */
import { invoke } from '@tauri-apps/api/core';

import { ApiError, type ApiErrorCode } from '$lib/api/errors';

import { type LoadSample, type PhoneCounters, phoneSample } from '$lib/load/load.svelte';

import { prefs } from './prefs.svelte';

export const onPhone = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export interface Host {
  name: string;
  addresses: string[];
  port: number;
  fingerprint: string;
}

export interface Connection {
  address: string;
  hello: { app: string; version: string; protocol: number };
  ping_ms: number;
}

/** Ошибка оболочки приходит как `{code, message}` — как и ошибка ядра. */
export function toApiError(cause: unknown): ApiError {
  const { code = 'device', message = String(cause) } = (cause ?? {}) as { code?: string; message?: string };
  return new ApiError(code as ApiErrorCode, message);
}

export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (cause) {
    throw toApiError(cause);
  }
}

export type Haptic = 'tick' | 'confirm' | 'reject' | 'hold';

export function haptic(kind: Haptic = 'tick'): void {
  if (onPhone && prefs.haptics) void invoke('haptic', { kind }).catch(() => {});
}

export function keepAwake(on: boolean): void {
  if (onPhone) void invoke('keep_awake', { on: on && prefs.keep_awake }).catch(() => {});
}

/** Цвет значков строки состояния под тему приложения. */
export function paintBars(light: boolean): void {
  if (onPhone) void invoke('paint_bars', { light }).catch(() => {});
}

let counters: PhoneCounters | null = null;

export async function readLoad(): Promise<LoadSample> {
  const next = JSON.parse(await call<string>('load')) as PhoneCounters;
  const moving = document.getAnimations().filter((item) => item.playState === 'running').length;
  const sample = phoneSample(next, counters, moving);
  counters = next;
  return sample;
}

export function toBackground(): void {
  if (onPhone) void invoke('to_background').catch(() => {});
}

/** Просит отпечаток, лицо или код экрана. */
export async function unlock(reason: string): Promise<boolean> {
  if (!onPhone) return true;
  try {
    await invoke('plugin:biometric|authenticate', { reason, allowDeviceCredential: true });
    return true;
  } catch {
    return false;
  }
}

/** Содержимое QR-кода; `null` — нет доступа к камере или сканирование отменено. */
export async function scanCode(): Promise<string | null> {
  type Access = { camera: 'granted' | 'denied' | 'prompt' | 'prompt-with-rationale' };
  let access = await invoke<Access>('plugin:barcode-scanner|check_permissions');
  if (access.camera !== 'granted') access = await invoke<Access>('plugin:barcode-scanner|request_permissions');
  if (access.camera !== 'granted') throw new ApiError('device', 'camera');
  try {
    // Камера рисуется под прозрачной страницей: рамку и кнопку рисуем сами.
    return (await invoke<{ content: string }>('plugin:barcode-scanner|scan', { windowed: true, formats: ['QR_CODE'] })).content;
  } catch {
    return null;
  }
}

export function stopScan(): void {
  if (onPhone) void invoke('plugin:barcode-scanner|cancel').catch(() => {});
}

export const RELEASES = 'https://github.com/SGBR22/PrintPilot/releases';

export function openReleases(): void {
  if (onPhone) void invoke('plugin:opener|open_url', { url: RELEASES }).catch(() => {});
  else window.open(RELEASES, '_blank', 'noopener');
}
