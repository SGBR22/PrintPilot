/** Реактивное состояние маршрута поверх `location.hash`. */

import { flushSync } from 'svelte';

import {
  DEFAULT_ROUTE,
  parseHash,
  parseLabProjectId,
  parsePrinterId,
  parseSettingsTab,
  printerHref,
  routeHref,
} from './router';
import type { RouteId, SettingsTab } from './router';

export const routerState = $state({
  route: 'dashboard' as RouteId,
  /** Идентификатор открытого принтера, если маршрут — рабочее место. */
  printerId: null as string | null,
  /** Открытый проект лаборатории; `null` — галерея. */
  labProjectId: null as string | null,
  /** Открытая вкладка настроек. */
  settingsTab: 'appearance' as SettingsTab,
});

/** Подписывается на изменения хеша; возвращает функцию отписки. */
export function initRouter(): () => void {
  if (typeof window === 'undefined') return () => {};

  const sync = () => {
    routerState.route = parseHash(window.location.hash);
    routerState.printerId = parsePrinterId(window.location.hash);
    routerState.labProjectId = parseLabProjectId(window.location.hash);
    routerState.settingsTab = parseSettingsTab(window.location.hash);
  };

  const onHashChange = () => withViewTransition(() => flushSync(sync));
  window.addEventListener('hashchange', onHashChange);

  if (!window.location.hash || window.location.hash === '#') {
    window.location.replace(routeHref(DEFAULT_ROUTE));
  }
  sync();

  return () => window.removeEventListener('hashchange', onHashChange);
}

/** Переход на маршрут или на рабочее место принтера. */
export function navigate(route: RouteId, printerId?: string): void {
  if (typeof window === 'undefined') return;
  const href = route === 'printers' && printerId ? printerHref(printerId) : routeHref(route);
  window.location.hash = href.replace(/^#/, '');
}

/** Анимирует смену экрана через View Transitions, если API есть и движение не уменьшено. */
export function withViewTransition(update: () => void, doc: Document = document): void {
  const reduced =
    doc.documentElement.dataset.motion === 'reduced' ||
    doc.documentElement.dataset.off?.split(' ').includes('transitions') ||
    (typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches);
  if (reduced || typeof doc.startViewTransition !== 'function') {
    update();
    return;
  }
  doc.startViewTransition(update);
}
