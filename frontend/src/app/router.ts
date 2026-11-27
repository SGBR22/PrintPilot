/** Хеш-маршрутизация: устойчива к `file://`/`tauri://` и не требует history API. */

export const ROUTES = ['dashboard', 'printers', 'materials', 'settings'] as const;

export type RouteId = (typeof ROUTES)[number] | 'not-found';

/** Маршрут по умолчанию при пустом хеше. */
export const DEFAULT_ROUTE: RouteId = 'dashboard';

/** Разбирает хеш в идентификатор маршрута. */
export function parseHash(hash: string): RouteId {
  const raw = hash
    .replace(/^#\/?/, '')
    .split('?')[0]
    ?.trim()
    .toLowerCase() ?? '';

  if (raw === '') return DEFAULT_ROUTE;
  return (ROUTES as readonly string[]).includes(raw) ? (raw as RouteId) : 'not-found';
}

/** Ссылка для навигации. */
export function routeHref(route: RouteId): string {
  return route === 'not-found' ? '#/not-found' : `#/${route}`;
}
