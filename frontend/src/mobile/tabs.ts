/** Нижняя панель: от двух до четырёх своих вкладок и «Ещё» в конце. */
import type { RouteId } from '$app/router';

export const SECTIONS = ['dashboard', 'printers', 'materials', 'history', 'lab', 'assistant'] as const;
export type Section = (typeof SECTIONS)[number];

export const TABS_MIN = 2;
export const TABS_MAX = 4;
export const DEFAULT_TABS: readonly Section[] = ['dashboard', 'printers', 'materials', 'history'];

/** Блоки «Обзора» в порядке по умолчанию. */
export const BLOCKS = ['now', 'attention', 'fleet', 'stock', 'usage', 'recent'] as const;
export type Block = (typeof BLOCKS)[number];

const unique = <T extends string>(value: unknown, known: readonly T[]): T[] =>
  Array.isArray(value) ? [...new Set(value)].filter((item): item is T => known.includes(item as T)) : [];

/** Вкладки из сохранённых настроек; испорченная запись даёт набор по умолчанию. */
export function readTabs(value: unknown): Section[] {
  const tabs = unique(value, SECTIONS).slice(0, TABS_MAX);
  return tabs.length >= TABS_MIN ? tabs : [...DEFAULT_TABS];
}

/** Порядок блоков: новые в этой версии добавляются в конец. */
export function readOrder(value: unknown): Block[] {
  const saved = unique(value, BLOCKS);
  return [...saved, ...BLOCKS.filter((block) => !saved.includes(block))];
}

export function readHidden(value: unknown): Block[] {
  return unique(value, BLOCKS);
}

/** Включает или убирает вкладку; `null` — нельзя: слишком мало или слишком много. */
export function toggleTab(tabs: readonly Section[], tab: Section): Section[] | null {
  if (tabs.includes(tab)) return tabs.length > TABS_MIN ? tabs.filter((item) => item !== tab) : null;
  return tabs.length < TABS_MAX ? [...tabs, tab] : null;
}

/** Сдвигает элемент на шаг; у края остаётся на месте. */
export function shift<T>(items: readonly T[], item: T, by: -1 | 1): T[] {
  const next = [...items];
  const from = next.indexOf(item);
  const to = from + by;
  if (from < 0 || to < 0 || to >= next.length) return next;
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

export type BackStep = { kind: 'close' } | { kind: 'go'; hash: string } | { kind: 'leave' };

/** Куда ведёт системная кнопка «Назад». */
export function backStep(hash: string, dialogOpen: boolean, home: RouteId): BackStep {
  if (dialogOpen) return { kind: 'close' };
  const [section = '', id] = hash.replace(/^#\/?/, '').split('?')[0]!.split('/');
  if (section === 'ams-import' && id) return { kind: 'go', hash: `#/printers/${id}` };
  if (section === 'settings') return { kind: 'go', hash: id ? '#/settings' : '#/more' };
  if (id) return { kind: 'go', hash: `#/${section}` };
  return section === '' || section === home ? { kind: 'leave' } : { kind: 'go', hash: `#/${home}` };
}
