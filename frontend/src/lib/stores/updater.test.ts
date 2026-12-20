import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { AvailableUpdate, UpdateDriver } from '$lib/updater/client';
import {
  checkForUpdates,
  dismissUpdateNotice,
  installAndRestart,
  installUpdate,
  relaunchApp,
  setUpdateDriver,
  updateBannerVisible,
  updaterState,
} from './updater.svelte';

const UPDATE: AvailableUpdate = {
  version: '0.3.0-alpha',
  currentVersion: '0.2.0-alpha',
  releasedAt: '2026-12-01T10:00:00Z',
  notes: ['склад катушек', 'автоматическое обновление'],
};

function fakeDriver(overrides: Partial<UpdateDriver> = {}): UpdateDriver & {
  relaunched: boolean;
} {
  const driver = {
    relaunched: false,
    check: vi.fn(async () => UPDATE as AvailableUpdate | null),
    install: vi.fn(async (onProgress: (progress: { downloaded: number; total: number | null }) => void) => {
      onProgress({ downloaded: 0, total: 1024 });
      onProgress({ downloaded: 512, total: 1024 });
      onProgress({ downloaded: 1024, total: 1024 });
    }),
    relaunch: vi.fn(async () => {
      driver.relaunched = true;
    }),
    ...overrides,
  };
  return driver as UpdateDriver & { relaunched: boolean };
}

beforeEach(() => {
  setUpdateDriver(null);
});

describe('состояние обновлений', () => {
  it('в браузере механизм помечен как недоступный', async () => {
    await checkForUpdates();
    expect(updaterState.stage).toBe('unsupported');
    expect(updateBannerVisible()).toBe(false);
  });

  it('находит обновление и показывает баннер', async () => {
    setUpdateDriver(fakeDriver());
    await checkForUpdates();

    expect(updaterState.stage).toBe('available');
    expect(updaterState.available?.version).toBe('0.3.0-alpha');
    expect(updaterState.available?.notes).toHaveLength(2);
    expect(updaterState.checkedAt).not.toBeNull();
    expect(updateBannerVisible()).toBe(true);
  });

  it('сообщает, что установлена последняя версия', async () => {
    setUpdateDriver(fakeDriver({ check: vi.fn(async () => null) }));
    await checkForUpdates();

    expect(updaterState.stage).toBe('up-to-date');
    expect(updateBannerVisible()).toBe(false);
  });

  it('показывает ошибку только при ручной проверке', async () => {
    setUpdateDriver(
      fakeDriver({
        check: vi.fn(async () => {
          throw new Error('error sending request for url');
        }),
      }),
    );

    await checkForUpdates({ silent: true });
    expect(updaterState.stage).toBe('idle');
    expect(updaterState.errorKind).toBeNull();

    await checkForUpdates();
    expect(updaterState.stage).toBe('error');
    expect(updaterState.errorKind).toBe('offline');
    expect(updaterState.errorDetails).toContain('error sending request');
  });

  it('при выключенной автопроверке сообщает только о крупном обновлении', async () => {
    const offer = (version: string) => ({ version, currentVersion: '0.6.3', releasedAt: null, notes: [] });
    setUpdateDriver(fakeDriver({ check: vi.fn(async () => offer('0.6.4')) }));
    await checkForUpdates({ silent: true, majorOnly: true });
    expect(updaterState.stage).toBe('up-to-date');
    expect(updaterState.available).toBeNull();

    setUpdateDriver(fakeDriver({ check: vi.fn(async () => offer('0.7.0')) }));
    await checkForUpdates({ silent: true, majorOnly: true });
    expect(updaterState.stage).toBe('available');
    expect(updaterState.available?.version).toBe('0.7.0');
  });

  it('скрывает баннер по кнопке «Позже» до следующей проверки', async () => {
    setUpdateDriver(fakeDriver());
    await checkForUpdates();
    dismissUpdateNotice();
    expect(updateBannerVisible()).toBe(false);

    await checkForUpdates();
    expect(updaterState.dismissed).toBe(false);
    expect(updateBannerVisible()).toBe(true);
  });
});

describe('установка обновления', () => {
  it('загружает с прогрессом и ждёт перезапуска', async () => {
    setUpdateDriver(fakeDriver());
    await checkForUpdates();
    await installUpdate();

    expect(updaterState.stage).toBe('restart-required');
    expect(updaterState.progress).toEqual({ downloaded: 1024, total: 1024 });
    expect(updateBannerVisible()).toBe(true);
  });

  it('не устанавливает, если обновления нет', async () => {
    const driver = fakeDriver();
    setUpdateDriver(driver);
    await installUpdate();
    expect(driver.install).not.toHaveBeenCalled();
    expect(updaterState.stage).toBe('idle');
  });

  it('объясняет ошибку установки', async () => {
    setUpdateDriver(
      fakeDriver({
        install: vi.fn(async () => {
          throw new Error('installer failed: access is denied');
        }),
      }),
    );
    await checkForUpdates();
    await installUpdate();

    expect(updaterState.stage).toBe('error');
    expect(updaterState.errorKind).toBe('install');
  });

  it('перезапускает приложение после установки', async () => {
    const driver = fakeDriver();
    setUpdateDriver(driver);
    await checkForUpdates();
    await installAndRestart(0);

    expect(driver.relaunch).toHaveBeenCalledTimes(1);
    expect(driver.relaunched).toBe(true);
  });

  it('не перезапускает, если установка не удалась', async () => {
    const driver = fakeDriver({
      install: vi.fn(async () => {
        throw new Error('signature verification failed');
      }),
    });
    setUpdateDriver(driver);
    await checkForUpdates();
    await installAndRestart(0);

    expect(driver.relaunch).not.toHaveBeenCalled();
    expect(updaterState.errorKind).toBe('signature');
  });

  it('перезапуск сообщает об ошибке, если среда не отвечает', async () => {
    setUpdateDriver(
      fakeDriver({
        relaunch: vi.fn(async () => {
          throw new Error('unsupported command');
        }),
      }),
    );
    await relaunchApp();
    expect(updaterState.stage).toBe('error');
    expect(updaterState.errorKind).toBe('unsupported');
  });
});
