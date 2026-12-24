/** Хеш-маршрутизация: устойчива к `file://`/`tauri://` и не требует history API. */

export const ROUTES = [
  'dashboard',
  'printers',
  'materials',
  'history',
  'lab',
  'assistant',
  'settings',
  'ams-import',
  // Экран телефона: разделы, не попавшие в нижнюю панель.
  'more',
] as const;

export type RouteId = (typeof ROUTES)[number] | 'not-found';

/** Вкладки настроек в порядке показа. */
export const SETTINGS_TABS = ['appearance', 'bambu', 'phone', 'system'] as const;

export type SettingsTab = (typeof SETTINGS_TABS)[number];

/** Прежние адреса вкладок, которые вошли в «Систему». */
const SYSTEM_ALIASES: readonly string[] = ['updates', 'privacy', 'diagnostics'];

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
  // Вкладка настроек — часть адреса: на неё можно дать ссылку.
  if (raw.startsWith('settings/')) return 'settings';
  // Экран импорта из AMS — отдельный маршрут с идентификатором принтера.
  if (raw.startsWith('ams-import/')) return 'ams-import';
  // Рабочее место принтера — тот же раздел: парк и карточка принтера
  // отличаются только наличием идентификатора.
  if (raw.startsWith('printers/')) return 'printers';
  if (raw.startsWith('lab/')) return 'lab';
  return (ROUTES as readonly string[]).includes(raw) ? (raw as RouteId) : 'not-found';
}

/** Идентификатор из адреса `#/{section}/{id}`; иначе `null`. */
function idAfter(section: string, hash: string): string | null {
  const [name, id, ...rest] = (hash.replace(/^#\/?/, '').split('?')[0]?.trim() ?? '').split('/');
  if (name?.toLowerCase() !== section || !id || rest.length > 0) return null;
  try {
    const decoded = decodeURIComponent(id);
    return decoded.length > 0 && decoded.length <= 64 ? decoded : null;
  } catch {
    return null;
  }
}

/** Идентификатор проекта из адреса `#/lab/{id}`; иначе `null` — галерея. */
export function parseLabProjectId(hash: string): string | null {
  return idAfter('lab', hash);
}

/** Ссылка на проект лаборатории. */
export function labHref(id: string): string {
  return `#/lab/${encodeURIComponent(id)}`;
}

/** Идентификатор принтера из адреса `#/printers/{id}`; иначе `null`. */
export function parsePrinterId(hash: string): string | null {
  return idAfter('printers', hash);
}

/** Вкладка из адреса `#/settings/{tab}`; без вкладки или с неизвестной — «Оформление». */
export function parseSettingsTab(hash: string): SettingsTab {
  const raw = normalize(hash);
  const tab = raw.startsWith('settings/') ? raw.slice('settings/'.length) : '';
  if (SYSTEM_ALIASES.includes(tab)) return 'system';
  return (SETTINGS_TABS as readonly string[]).includes(tab) ? (tab as SettingsTab) : 'appearance';
}

/** Ссылка на вкладку настроек. */
export function settingsHref(tab: SettingsTab): string {
  return `#/settings/${tab}`;
}

/** Идентификатор принтера из адреса `#/ams-import/{id}`; иначе `null`. */
export function parseAmsImportPrinterId(hash: string): string | null {
  return idAfter('ams-import', hash);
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
  return `#/${route}`;
}

/**
 * Раздел навигации, к которому относится маршрут.
 *
 * Нужен боковой панели: импорт из AMS — подраздел принтеров.
 */
export function routeSection(route: RouteId): RouteId {
  // Импорт из AMS относится к разделу принтеров в боковой панели.
  if (route === 'ams-import') return 'printers';
  return route;
}
