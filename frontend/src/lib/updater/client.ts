/**
 * Клиент Tauri Updater.
 *
 * Плагин проверяет `latest.json`, скачивает установщик и сверяет его подпись
 * встроенным открытым ключом: приложение не доверяет ни одному файлу без
 * валидной подписи, поэтому подменить канал обновления без приватного ключа
 * нельзя. Ключ подписи живёт только в CI.
 *
 * Модуль не импортирует плагины на верхнем уровне: в браузерном режиме
 * (`npm run dev:web`) их нет, и обычные экраны должны работать как раньше.
 */

import { device } from '$lib/device';

import type { DownloadProgress } from './logic';
import { describeReleaseNotes } from './logic';

/** Сведения о доступном обновлении. */
export interface AvailableUpdate {
  /** Версия, которую предлагает сервер обновлений. */
  version: string;
  /** Версия, которая установлена сейчас. */
  currentVersion: string;
  /** Дата публикации (ISO), если сервер её сообщил. */
  releasedAt: string | null;
  /** Список изменений из манифеста. */
  notes: string[];
}

/** Драйвер обновлений: единственное место, знающее про Tauri. */
export interface UpdateDriver {
  /** Проверяет обновления; `null` — обновлений нет. */
  check(): Promise<AvailableUpdate | null>;
  /** Скачивает и устанавливает найденное обновление. */
  install(onProgress: (progress: DownloadProgress) => void): Promise<void>;
  /** Перезапускает приложение после установки. */
  relaunch(): Promise<void>;
}

/** Признак запуска внутри десктопной оболочки. */
export function isDesktopShell(): boolean {
  return !device.phone && typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

interface UpdaterEvent {
  event: 'Started' | 'Progress' | 'Finished';
  data?: { contentLength?: number; chunkLength?: number };
}

interface RawUpdate {
  version: string;
  currentVersion: string;
  date?: string;
  body?: string;
  downloadAndInstall: (callback: (event: UpdaterEvent) => void) => Promise<void>;
}

interface UpdaterModule {
  check: () => Promise<RawUpdate | null>;
}

interface ProcessModule {
  relaunch: () => Promise<void>;
}

/**
 * Создаёт драйвер поверх плагинов Tauri.
 *
 * Возвращает `null`, если приложение открыто в обычном браузере: тогда
 * обновление через интерфейс недоступно и экран честно об этом сообщает.
 */
export async function createTauriUpdateDriver(): Promise<UpdateDriver | null> {
  if (!isDesktopShell()) return null;

  const [updater, process] = await Promise.all([
    import('@tauri-apps/plugin-updater'),
    import('@tauri-apps/plugin-process'),
  ]);

  const updaterModule = updater as unknown as UpdaterModule;
  const processModule = process as unknown as ProcessModule;
  let pending: RawUpdate | null = null;

  return {
    async check() {
      const update = await updaterModule.check();
      pending = update;
      if (!update) return null;
      return {
        version: update.version,
        currentVersion: update.currentVersion,
        releasedAt: update.date ?? null,
        notes: describeReleaseNotes(update.body),
      };
    },

    async install(onProgress) {
      const update = pending;
      if (!update) throw new Error('update is not available');

      let total: number | null = null;
      let downloaded = 0;

      await update.downloadAndInstall((event) => {
        switch (event.event) {
          case 'Started':
            total = event.data?.contentLength ?? null;
            downloaded = 0;
            onProgress({ downloaded, total });
            break;
          case 'Progress':
            downloaded += event.data?.chunkLength ?? 0;
            onProgress({ downloaded, total });
            break;
          case 'Finished':
            onProgress({ downloaded: total ?? downloaded, total });
            break;
          default:
            break;
        }
      });
    },

    async relaunch() {
      await processModule.relaunch();
    },
  };
}
