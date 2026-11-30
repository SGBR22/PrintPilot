/**
 * Состояние парка принтеров: живой поток снимков, история и компоновка.
 *
 * Поток открывается один раз на приложение: все экраны читают одно и то же
 * состояние, поэтому переключение между парком и рабочим местом не рвёт SSE
 * и не создаёт второй канал к ядру.
 */

import {
  getPrinterWorkspace,
  resetPrinterWorkspace,
  savePrinterWorkspace,
  watchPrinters,
} from '$lib/api/client';
import type { PrinterSnapshot, PrinterWorkspace } from '$lib/api/printers';

import { appendSample, sample, type HistorySample } from './history';

export const printersState = $state({
  /** Снимки всех зарегистрированных принтеров. */
  snapshots: [] as PrinterSnapshot[],
  /** Есть ли связь с ядром (SSE подключён). */
  online: false,
  /** Компоновка рабочего места; `null` — ещё не загружена. */
  workspace: null as PrinterWorkspace | null,
  /** Последняя ошибка сохранения компоновки. */
  layoutError: false,
  /** История телеметрии по идентификатору принтера. */
  history: {} as Record<string, HistorySample[]>,
});

let controller: AbortController | null = null;
let subscribers = 0;
let workspaceLoading: Promise<void> | null = null;
let saveTimer: ReturnType<typeof setTimeout> | null = null;
let pending: PrinterWorkspace | null = null;

/** Подписка на поток снимков; возвращает функцию отписки. */
export function startPrinterStream(): () => void {
  subscribers += 1;
  if (!controller) {
    controller = new AbortController();
    const current = controller;
    void watchPrinters(current.signal, (value) => {
      if (!value) {
        printersState.online = false;
        return;
      }
      printersState.online = true;
      printersState.snapshots = value;
      for (const snapshot of value) {
        const point = sample(snapshot.telemetry);
        const previous = printersState.history[snapshot.printer.id] ?? [];
        printersState.history[snapshot.printer.id] = appendSample(previous, point);
      }
    });
  }
  return () => {
    subscribers -= 1;
    if (subscribers > 0 || !controller) return;
    controller.abort();
    controller = null;
    printersState.online = false;
  };
}

/** Снимок принтера по идентификатору. */
export function findSnapshot(id: string): PrinterSnapshot | undefined {
  return printersState.snapshots.find((snapshot) => snapshot.printer.id === id);
}

/** Загружает компоновку рабочего места один раз. */
export async function loadWorkspace(): Promise<void> {
  if (printersState.workspace || workspaceLoading) return workspaceLoading ?? undefined;
  workspaceLoading = (async () => {
    try {
      printersState.workspace = await getPrinterWorkspace();
      printersState.layoutError = false;
    } catch {
      // Без компоновки рабочее место всё равно показывается: раскладка
      // по умолчанию приходит из ядра при первом успешном запросе.
      printersState.layoutError = true;
    } finally {
      workspaceLoading = null;
    }
  })();
  return workspaceLoading;
}

/** Оптимистично применяет компоновку и сохраняет её с задержкой. */
export function updateWorkspace(next: PrinterWorkspace): void {
  printersState.workspace = next;
  pending = next;
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    saveTimer = null;
    void flushWorkspace();
  }, 350);
}

/** Сохраняет отложенные изменения немедленно. */
export async function flushWorkspace(): Promise<void> {
  const workspace = pending;
  pending = null;
  if (!workspace) return;
  try {
    printersState.workspace = await savePrinterWorkspace(workspace);
    printersState.layoutError = false;
  } catch {
    printersState.layoutError = true;
  }
}

/** Возвращает компоновку к раскладке по умолчанию. */
export async function resetWorkspace(): Promise<void> {
  pending = null;
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  try {
    printersState.workspace = await resetPrinterWorkspace();
    printersState.layoutError = false;
  } catch {
    printersState.layoutError = true;
  }
}

/** История принтера для графиков. */
export function historyFor(id: string): readonly HistorySample[] {
  return printersState.history[id] ?? [];
}
