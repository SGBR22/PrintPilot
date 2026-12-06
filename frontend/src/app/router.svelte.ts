/** Реактивное состояние маршрута поверх `location.hash`. */

import {
  DEFAULT_ROUTE,
  parseHash,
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
  /** Открытая вкладка настроек. */
  settingsTab: 'appearance' as SettingsTab,
});

/** Подписывается на изменения хеша; возвращает функцию отписки. */
export function initRouter(): () => void {
  if (typeof window === 'undefined') return () => {};

  const sync = () => {
    routerState.route = parseHash(window.location.hash);
    routerState.printerId = parsePrinterId(window.location.hash);
    routerState.settingsTab = parseSettingsTab(window.location.hash);
  };

  window.addEventListener('hashchange', sync);

  if (!window.location.hash || window.location.hash === '#') {
    window.location.replace(routeHref(DEFAULT_ROUTE));
  }
  sync();

  return () => window.removeEventListener('hashchange', sync);
}

/** Переход на маршрут или на рабочее место принтера. */
export function navigate(route: RouteId, printerId?: string): void {
  if (typeof window === 'undefined') return;
  const href = route === 'printers' && printerId ? printerHref(printerId) : routeHref(route);
  window.location.hash = href.replace(/^#/, '');
}
