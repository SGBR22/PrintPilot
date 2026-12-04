/** Хеш-маршрутизация: устойчива к `file://`/`tauri://` и не требует history API. */

export const ROUTES = [
  'dashboard',
  'printers',
  'materials',
  'settings',
  'settings-diagnostics',
  'ams-import',
] as const;

export type RouteId = (typeof ROUTES)[number] | 'not-found';

/** Маршрут по умолчанию при пустом хеше. */
export const DEFAULT_ROUTE: RouteId = 'dashboard';

/** Приводит хеш к нормализованной строке без ведущего `#/`. */
function normalize(hash: string): string {
  return (
    hash
      .replace(/^#\/?/, '')
      .split('?')[0]
      ?.trim()
      .toLowerCase() ?? ''
  );
}

/**
 * Разбирает хеш в идентификатор маршрута.
 *
 * Подраздел настроек — отдельный маршрут: на него можно дать ссылку,
 * и кнопка «назад» в браузере возвращает к общим настройкам.
 */
export function parseHash(hash: string): RouteId {
  const raw = normalize(hash);

  if (raw === '') return DEFAULT_ROUTE;
  if (raw === 'settings/diagnostics') return 'settings-diagnostics';
  // Экран импорта из AMS — отдельный маршрут с идентификатором принтера.
  if (raw.startsWith('ams-import/')) return 'ams-import';
  // Рабочее место принтера — тот же раздел: парк и карточка принтера
  // отличаются только наличием идентификатора.
  if (raw.startsWith('printers/')) return 'printers';
  return (ROUTES as readonly string[]).includes(raw) ? (raw as RouteId) : 'not-found';
}

/** Идентификатор принтера из адреса `#/printers/{id}`; иначе `null`. */
export function parsePrinterId(hash: string): string | null {
  const raw = hash.replace(/^#\/?/, '').split('?')[0]?.trim() ?? '';
  const match = /^printers\/([^/]+)$/i.exec(raw);
  if (!match?.[1]) return null;
  try {
    const id = decodeURIComponent(match[1]);
    return id.length > 0 && id.length <= 64 ? id : null;
  } catch {
    return null;
  }
}

/** Идентификатор принтера из адреса `#/ams-import/{id}`; иначе `null`. */
export function parseAmsImportPrinterId(hash: string): string | null {
  const raw = hash.replace(/^#\/?/, '').split('?')[0]?.trim() ?? '';
  const match = /^ams-import\/([^/]+)$/i.exec(raw);
  if (!match?.[1]) return null;
  try {
    const id = decodeURIComponent(match[1]);
    return id.length > 0 && id.length <= 64 ? id : null;
  } catch {
    return null;
  }
}

/** Ссылка на рабочее место конкретного принтера. */
export function printerHref(id: string): string {
  return `#/printers/${encodeURIComponent(id)}`;
}

/** Ссылка на экран импорта из AMS конкретного принтера. */
export function amsImportHref(id: string): string {
  return `#/ams-import/${encodeURIComponent(id)}`;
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
  if (route === 'settings-diagnostics') return 'settings';
  // Импорт из AMS относится к разделу принтеров в боковой панели.
  if (route === 'ams-import') return 'printers';
  return route;
}
