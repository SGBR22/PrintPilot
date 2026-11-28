/** Хеш-маршрутизация: устойчива к `file://`/`tauri://` и не требует history API. */

export const ROUTES = [
  'dashboard',
  'printers',
  'materials',
  'settings',
  'settings-diagnostics',
] as const;

export type RouteId = (typeof ROUTES)[number] | 'not-found';

/** Маршрут по умолчанию при пустом хеше. */
export const DEFAULT_ROUTE: RouteId = 'dashboard';

/**
 * Разбирает хеш в идентификатор маршрута.
 *
 * Подраздел настроек — отдельный маршрут: на него можно дать ссылку,
 * и кнопка «назад» в браузере возвращает к общим настройкам.
 */
export function parseHash(hash: string): RouteId {
  const raw =
    hash
      .replace(/^#\/?/, '')
      .split('?')[0]
      ?.trim()
      .toLowerCase() ?? '';

  if (raw === '') return DEFAULT_ROUTE;
  if (raw === 'settings/diagnostics') return 'settings-diagnostics';
  return (ROUTES as readonly string[]).includes(raw) ? (raw as RouteId) : 'not-found';
}

/** Ссылка для навигации. */
export function routeHref(route: RouteId): string {
  if (route === 'not-found') return '#/not-found';
  if (route === 'settings-diagnostics') return '#/settings/diagnostics';
  return `#/${route}`;
}

/**
 * Раздел навигации, к которому относится маршрут.
 *
 * Нужен боковой панели: «Диагностика» — подраздел настроек, и пункт
 * «Настройки» должен оставаться подсвеченным.
 */
export function routeSection(route: RouteId): RouteId {
  return route === 'settings-diagnostics' ? 'settings' : route;
}
