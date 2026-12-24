/**
 * Состояние склада катушек.
 *
 * Источник истины — SQLite на стороне ядра. После каждого изменения склад
 * перечитывается: сводка и проценты всегда приходят из базы, а не считаются
 * заново в интерфейсе «на глазок».
 */

import { createSpool, deleteSpool, getSpools, updateSpool } from '$lib/api/client';
import { errorMessage, isApiError } from '$lib/api/errors';
import type { Spool, SpoolInput, SpoolSummary } from '$lib/api/types';
import { EMPTY_SUMMARY } from '$lib/api/types';

export type SpoolsStatus = 'idle' | 'loading' | 'ready' | 'error';

export const spoolsState = $state({
  items: [] as Spool[],
  summary: { ...EMPTY_SUMMARY } as SpoolSummary,
  status: 'idle' as SpoolsStatus,
  loaded: false,
  error: null as string | null,
});

let inFlight = false;
let again = false;

/** Читает склад с ядра. */
export async function loadSpools(): Promise<void> {
  if (inFlight) {
    // Данные изменились, пока шёл ответ: он уже устарел.
    again = true;
    return;
  }
  inFlight = true;
  spoolsState.status = 'loading';
  try {
    const response = await getSpools();
    spoolsState.items = response.items;
    spoolsState.summary = response.summary;
    spoolsState.status = 'ready';
    spoolsState.loaded = true;
    spoolsState.error = null;
  } catch (error) {
    spoolsState.status = 'error';
    spoolsState.error = errorMessage(error);
  } finally {
    inFlight = false;
    if (again) {
      again = false;
      void loadSpools();
    }
  }
}

/**
 * Создаёт или обновляет катушку и перечитывает склад.
 *
 * `version` — `updated_at` правимой катушки или номер новой.
 * Возвращает текст ошибки для формы или `null` при успехе: диалог не должен
 * закрываться, если ядро отклонило данные.
 */
export async function saveSpool(input: SpoolInput, id: string | null, version?: string): Promise<string | null> {
  try {
    if (id) await updateSpool(id, input, version);
    else await createSpool(input, version);
  } catch (error) {
    return describeError(error);
  }
  await loadSpools();
  return null;
}

/** Удаляет катушку и перечитывает склад. */
export async function removeSpool(id: string): Promise<string | null> {
  try {
    await deleteSpool(id);
  } catch (error) {
    return describeError(error);
  }
  await loadSpools();
  return null;
}

/** Сообщение об ошибке: для валидации показываем текст ядра, иначе — общий. */
function describeError(error: unknown): string {
  if (isApiError(error) && error.code === 'validation_error') {
    return error.message;
  }
  return errorMessage(error);
}
