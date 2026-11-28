/**
 * Типизированный клиент HTTP API.
 *
 * Единственное место, где фронтенд знает про `fetch`, заголовок сессии и
 * формат ошибок. Компоненты работают с функциями модуля и не собирают URL
 * вручную.
 */

import { ensureEndpoint } from './endpoint';
import { ApiError, errorFromResponse } from './errors';
import type {
  DashboardLayoutInput,
  DashboardView,
  EventsResponse,
  HealthResponse,
  SettingsPatch,
  SettingsResponse,
  Spool,
  SpoolInput,
  SpoolsResponse,
  SystemResponse,
} from './types';

const API_PREFIX = '/api/v1';
const DEFAULT_TIMEOUT_MS = 8_000;
const SESSION_HEADER = 'x-pp-session';

interface RequestOptions {
  method?: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
  body?: unknown;
  timeoutMs?: number;
}

async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  // Первый запрос может стартовать раньше ответа Tauri-команды с адресом ядра.
  const { baseUrl, token } = await ensureEndpoint();
  const controller = new AbortController();
  const timeout = setTimeout(
    () => controller.abort(),
    options.timeoutMs ?? DEFAULT_TIMEOUT_MS,
  );

  try {
    const response = await fetch(`${baseUrl}${API_PREFIX}${path}`, {
      method: options.method ?? 'GET',
      signal: controller.signal,
      headers: {
        'content-type': 'application/json',
        [SESSION_HEADER]: token,
      },
      body: options.body === undefined ? undefined : JSON.stringify(options.body),
    });

    if (!response.ok) {
      const payload = await safeJson(response);
      const errorBody = payload as { error?: { code?: string; message?: string } } | null;
      throw errorFromResponse(
        response.status,
        errorBody?.error?.code,
        errorBody?.error?.message,
      );
    }

    if (response.status === 204) return undefined as T;
    return (await response.json()) as T;
  } catch (error) {
    if (error instanceof ApiError) throw error;
    if (isAbortError(error)) {
      throw new ApiError('timeout', 'Core did not respond in time');
    }
    throw new ApiError('network', 'Core is unreachable');
  } finally {
    clearTimeout(timeout);
  }
}

async function safeJson(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    return null;
  }
}

function isAbortError(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'name' in error &&
    (error as { name?: string }).name === 'AbortError'
  );
}

/** Проверка здоровья ядра. */
export function getHealth(): Promise<HealthResponse> {
  return request<HealthResponse>('/meta/health');
}

/** Описание запущенного ядра. */
export function getSystem(): Promise<SystemResponse> {
  return request<SystemResponse>('/meta/system');
}

/** Последние события журнала ядра. */
export function getEvents(limit = 20): Promise<EventsResponse> {
  return request<EventsResponse>(`/meta/events?limit=${encodeURIComponent(limit)}`);
}

/** Текущие настройки. */
export function getSettings(): Promise<SettingsResponse> {
  return request<SettingsResponse>('/settings');
}

/** Частичное обновление настроек. */
export function patchSettings(patch: SettingsPatch): Promise<SettingsResponse> {
  return request<SettingsResponse>('/settings', { method: 'PATCH', body: patch });
}

/** Все катушки склада и сводка по нему. */
export function getSpools(): Promise<SpoolsResponse> {
  return request<SpoolsResponse>('/spools');
}

/** Добавление катушки. */
export function createSpool(input: SpoolInput): Promise<Spool> {
  return request<Spool>('/spools', { method: 'POST', body: input });
}

/** Полная замена содержимого катушки. */
export function updateSpool(id: string, input: SpoolInput): Promise<Spool> {
  return request<Spool>(`/spools/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    body: input,
  });
}

/** Удаление катушки. */
export async function deleteSpool(id: string): Promise<void> {
  await request<void>(`/spools/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

/** Раскладка рабочего пространства и метаданные библиотеки виджетов. */
export function getDashboardLayout(): Promise<DashboardView> {
  return request<DashboardView>('/dashboard/layout');
}

/** Полное сохранение раскладки рабочего пространства. */
export function saveDashboardLayout(layout: DashboardLayoutInput): Promise<DashboardView> {
  return request<DashboardView>('/dashboard/layout', { method: 'PUT', body: layout });
}

/** Возврат активного профиля к стандартной компоновке. */
export function resetDashboardLayout(): Promise<DashboardView> {
  return request<DashboardView>('/dashboard/layout/reset', { method: 'POST' });
}

/** Корректное завершение ядра (dev/e2e). */
export function shutdownCore(): Promise<{ status: string }> {
  return request<{ status: string }>('/app/shutdown', { method: 'POST' });
}
