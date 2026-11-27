/**
 * Состояние ядра: здоровье, описание платформы и журнал событий.
 *
 * Данные всегда берутся из ядра. Заглушек и «красивых» чисел здесь нет:
 * если ядро не ответило — интерфейс честно показывает офлайн-состояние.
 */

import { getEvents, getHealth, getSystem } from '$lib/api/client';
import { errorMessage } from '$lib/api/errors';
import type { AppEvent, HealthResponse, SystemResponse } from '$lib/api/types';

export type CoreStatus = 'connecting' | 'online' | 'offline';

export const systemState = $state({
  status: 'connecting' as CoreStatus,
  health: null as HealthResponse | null,
  system: null as SystemResponse | null,
  events: [] as AppEvent[],
  eventTotal: 0,
  lastSyncAt: 0,
  error: null as string | null,
});

let pollTimer: ReturnType<typeof setInterval> | undefined;
let inFlight = false;

/** Читает состояние ядра и журнал событий. */
export async function refreshSystem(): Promise<void> {
  if (inFlight) return;
  inFlight = true;
  try {
    const [health, system, events] = await Promise.all([
      getHealth(),
      getSystem(),
      getEvents(8),
    ]);
    systemState.health = health;
    systemState.system = system;
    systemState.events = events.items;
    systemState.eventTotal = events.total;
    systemState.status = 'online';
    systemState.error = null;
    systemState.lastSyncAt = Date.now();
  } catch (error) {
    systemState.status = 'offline';
    systemState.error = errorMessage(error);
  } finally {
    inFlight = false;
  }
}

/** Запускает периодическое обновление; возвращает функцию остановки. */
export function startSystemPolling(intervalMs = 10_000): () => void {
  void refreshSystem();
  pollTimer = setInterval(() => {
    void refreshSystem();
  }, intervalMs);

  return () => {
    if (pollTimer) clearInterval(pollTimer);
    pollTimer = undefined;
  };
}
