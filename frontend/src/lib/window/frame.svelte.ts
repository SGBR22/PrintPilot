/**
 * Своя рамка окна для палитры «Стекло»: системная рамка скрывается, вместо неё
 * рисуется `TitleBar` со светофором. Работает только в десктопной оболочке;
 * при любой ошибке остаётся системная рамка, чтобы окно всегда можно было закрыть.
 */

import type { Palette } from '$lib/api/types';
import { isDesktopShell } from '$lib/updater/client';

export const frameState = $state({ custom: false });

export async function applyFrame(palette: Palette): Promise<void> {
  const want = palette === 'glass';
  if (!isDesktopShell()) {
    frameState.custom = false;
    return;
  }
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  const win = getCurrentWindow();
  try {
    await win.setDecorations(!want);
    frameState.custom = want;
  } catch {
    frameState.custom = false;
    await win.setDecorations(true).catch(() => {});
  }
}
