/**
 * Состояние механизма обновления.
 *
 * Проверка выполняется при старте (тихо: без интернета интерфейс не должен
 * пугать ошибкой) и вручную из настроек. Установка идёт с прогрессом, после
 * неё приложение перезапускается само — иначе новая версия не запустится.
 */

import type { AvailableUpdate, UpdateDriver } from '$lib/updater/client';
import { createTauriUpdateDriver } from '$lib/updater/client';
import type { DownloadProgress, UpdateErrorKind } from '$lib/updater/logic';
import { classifyUpdateError, isMajorUpdate } from '$lib/updater/logic';

/** Этап жизненного цикла обновления. */
export type UpdateStage =
  | 'idle'
  | 'unsupported'
  | 'checking'
  | 'up-to-date'
  | 'available'
  | 'downloading'
  | 'installing'
  | 'restart-required'
  | 'error';

export const updaterState = $state({
  stage: 'idle' as UpdateStage,
  /** Доступное обновление, если оно есть. */
  available: null as AvailableUpdate | null,
  /** Прогресс загрузки. */
  progress: { downloaded: 0, total: null } as DownloadProgress,
  /** Вид последней ошибки (для выбора сообщения). */
  errorKind: null as UpdateErrorKind | null,
  /** Технические подробности ошибки: показываются как есть. */
  errorDetails: null as string | null,
  /** Время последней проверки, мс от эпохи. */
  checkedAt: null as number | null,
  /** Пользователь скрыл уведомление до следующей проверки. */
  dismissed: false,
});

let driver: UpdateDriver | null = null;
let driverResolved = false;
let inFlight = false;
let relaunchScheduled = false;

/** Подставляет драйвер: используется тестами и браузерным режимом. */
export function setUpdateDriver(next: UpdateDriver | null): void {
  driver = next;
  driverResolved = true;
  relaunchScheduled = false;
  updaterState.stage = next ? 'idle' : 'unsupported';
  updaterState.available = null;
  updaterState.errorKind = null;
  updaterState.errorDetails = null;
  updaterState.checkedAt = null;
  updaterState.dismissed = false;
  updaterState.progress = { downloaded: 0, total: null };
}

/** Дожидается драйвера (в десктопе — плагины Tauri, в браузере — `null`). */
async function ensureDriver(): Promise<UpdateDriver | null> {
  if (driverResolved) return driver;
  driver = await createTauriUpdateDriver();
  driverResolved = true;
  if (!driver) updaterState.stage = 'unsupported';
  return driver;
}

/**
 * Проверяет обновления.
 *
 * `silent` — автоматическая проверка при старте: ошибки не показываются,
 * чтобы отсутствие интернета не выглядело поломкой приложения.
 * `majorOnly` — автопроверка выключена: сообщаем только о крупном обновлении.
 */
export async function checkForUpdates(options: { silent?: boolean; majorOnly?: boolean } = {}): Promise<void> {
  const silent = options.silent ?? false;
  if (inFlight) return;

  const active = await ensureDriver();
  if (!active) {
    updaterState.stage = 'unsupported';
    return;
  }

  inFlight = true;
  updaterState.stage = 'checking';
  updaterState.errorKind = null;
  updaterState.errorDetails = null;
  updaterState.dismissed = false;

  try {
    const found = await active.check();
    const update = found && options.majorOnly && !isMajorUpdate(found.version, found.currentVersion) ? null : found;
    updaterState.checkedAt = Date.now();
    updaterState.available = update;
    updaterState.stage = update ? 'available' : 'up-to-date';
    updaterState.progress = { downloaded: 0, total: null };
  } catch (error) {
    updaterState.checkedAt = Date.now();
    if (silent) {
      updaterState.stage = 'idle';
      updaterState.errorKind = null;
      updaterState.errorDetails = null;
    } else {
      updaterState.stage = 'error';
      updaterState.errorKind = classifyUpdateError(error);
      updaterState.errorDetails = describe(error);
    }
  } finally {
    inFlight = false;
  }
}

/** Скачивает и устанавливает доступное обновление. */
export async function installUpdate(): Promise<void> {
  const active = await ensureDriver();
  const update = updaterState.available;
  if (!active || !update) return;
  if (updaterState.stage === 'downloading' || updaterState.stage === 'installing') return;

  updaterState.stage = 'downloading';
  updaterState.errorKind = null;
  updaterState.errorDetails = null;
  updaterState.progress = { downloaded: 0, total: null };

  try {
    await active.install((progress) => {
      updaterState.progress = progress;
      if (progress.total !== null && progress.downloaded >= progress.total) {
        updaterState.stage = 'installing';
      }
    });
    updaterState.stage = 'restart-required';
  } catch (error) {
    updaterState.stage = 'error';
    updaterState.errorKind = classifyUpdateError(error);
    updaterState.errorDetails = describe(error);
  }
}

/** Перезапускает приложение (вызывается после установки). */
export async function relaunchApp(): Promise<void> {
  const active = await ensureDriver();
  if (!active) return;
  try {
    await active.relaunch();
  } catch (error) {
    updaterState.stage = 'error';
    updaterState.errorKind = classifyUpdateError(error);
    updaterState.errorDetails = describe(error);
  }
}

/**
 * Устанавливает обновление и перезапускает приложение.
 *
 * Небольшая пауза нужна, чтобы пользователь увидел результат установки,
 * а состояние успело сохраниться в базе.
 */
export async function installAndRestart(delayMs = 1500): Promise<void> {
  await installUpdate();
  if (updaterState.stage !== 'restart-required') return;
  if (relaunchScheduled) return;
  relaunchScheduled = true;
  await new Promise((resolve) => setTimeout(resolve, delayMs));
  await relaunchApp();
}

/** Скрывает уведомление о доступном обновлении. */
export function dismissUpdateNotice(): void {
  updaterState.dismissed = true;
}

/** Показывать ли баннер обновления над содержимым раздела. */
export function updateBannerVisible(): boolean {
  if (updaterState.dismissed) return false;
  return (
    updaterState.stage === 'available' ||
    updaterState.stage === 'downloading' ||
    updaterState.stage === 'installing' ||
    updaterState.stage === 'restart-required'
  );
}

function describe(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error ?? '');
}
