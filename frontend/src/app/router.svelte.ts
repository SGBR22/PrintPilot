/** Реактивное состояние маршрута поверх `location.hash`. */

import { DEFAULT_ROUTE, parseHash, routeHref } from './router';
import type { RouteId } from './router';

export const routerState = $state({
  route: 'dashboard' as RouteId,
});

/** Подписывается на изменения хеша; возвращает функцию отписки. */
export function initRouter(): () => void {
  if (typeof window === 'undefined') return () => {};

  const sync = () => {
    routerState.route = parseHash(window.location.hash);
  };

  window.addEventListener('hashchange', sync);

  if (!window.location.hash || window.location.hash === '#') {
    window.location.replace(routeHref(DEFAULT_ROUTE));
  }
  sync();

  return () => window.removeEventListener('hashchange', sync);
}

/** Переход на маршрут. */
export function navigate(route: RouteId): void {
  if (typeof window === 'undefined') return;
  window.location.hash = routeHref(route).replace(/^#/, '');
}
