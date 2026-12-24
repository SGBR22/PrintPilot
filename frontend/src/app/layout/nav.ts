/** Разделы программы: общие для боковой панели и мобильного меню. */
import type { RouteId } from '$app/router';
import type { TranslationKey } from '$lib/i18n';

export interface NavItem {
  route: RouteId;
  labelKey: TranslationKey;
  icon: string;
}

export const NAV_ITEMS: readonly NavItem[] = [
  {
    route: 'dashboard',
    labelKey: 'nav.dashboard',
    icon: 'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
  },
  {
    route: 'printers',
    labelKey: 'nav.printers',
    icon: 'M5 4h14v7H5z M3 11h18v6h-4 M7 17h10v4H7z',
  },
  {
    route: 'materials',
    labelKey: 'nav.materials',
    icon: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18 M12 7.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9',
  },
  {
    route: 'history',
    labelKey: 'nav.history',
    icon: 'M4 12a8 8 0 1 0 2.5-5.8 M4 4v4h4 M12 8v4.5l3 2',
  },
  {
    route: 'lab',
    labelKey: 'nav.lab',
    icon: 'M9 3h6 M10 3v6L4.5 19a1.5 1.5 0 0 0 1.3 2h12.4a1.5 1.5 0 0 0 1.3-2L14 9V3 M7 15h10',
  },
  {
    route: 'assistant',
    labelKey: 'nav.assistant',
    icon: 'M4 5h16v11H10l-5 4v-4H4z M8 9.5h8 M8 12.5h5',
  },
  {
    route: 'settings',
    labelKey: 'nav.settings',
    icon: 'M4 7h9 M17 7h3 M4 17h5 M13 17h7 M15 4v6 M9 14v6',
  },
];
