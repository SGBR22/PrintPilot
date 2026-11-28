/**
 * Поиск, фильтрация и сортировка склада.
 *
 * Данные небольшие (это личный склад мастера), поэтому фильтрация живёт в
 * интерфейсе: ядро отдаёт канонический список и сводку, а выбор пользователя
 * применяется мгновенно, без запросов на каждое нажатие клавиши.
 */

import type { MaterialType, Spool } from '$lib/api/types';

/** Способ сортировки. */
export type SpoolSort =
  | 'added_desc'
  | 'added_asc'
  | 'name_asc'
  | 'manufacturer_asc'
  | 'remaining_desc'
  | 'remaining_asc'
  | 'percent_asc'
  | 'percent_desc';

/** Все способы сортировки в порядке показа. */
export const SORTS: readonly SpoolSort[] = [
  'added_desc',
  'added_asc',
  'name_asc',
  'manufacturer_asc',
  'remaining_desc',
  'remaining_asc',
  'percent_asc',
  'percent_desc',
];

/** Состояние выбора пользователя. */
export interface SpoolQuery {
  search: string;
  material: MaterialType | 'all';
  sort: SpoolSort;
}

/** Значения по умолчанию: весь склад, сначала новые. */
export const DEFAULT_QUERY: SpoolQuery = {
  search: '',
  material: 'all',
  sort: 'added_desc',
};

/** Признак «мало пластика» (карточка помечается акцентом). */
export const LOW_STOCK_PERCENT = 15;

/** Текст, по которому идёт поиск. */
export function searchText(spool: Spool): string {
  return [
    spool.manufacturer,
    spool.name,
    spool.color_name ?? '',
    spool.note ?? '',
    spool.material,
    spool.color_hex,
  ]
    .join(' ')
    .toLowerCase();
}

/** Совпадает ли катушка с запросом (без учёта регистра). */
export function matchesQuery(spool: Spool, query: SpoolQuery): boolean {
  if (query.material !== 'all' && spool.material !== query.material) return false;
  const needle = query.search.trim().toLowerCase();
  if (needle === '') return true;
  const haystack = searchText(spool);
  return needle.split(/\s+/).every((token) => haystack.includes(token));
}

function compareBySort(sort: SpoolSort) {
  return (left: Spool, right: Spool): number => {
    switch (sort) {
      case 'added_asc':
        return left.added_at.localeCompare(right.added_at);
      case 'name_asc':
        return left.name.localeCompare(right.name);
      case 'manufacturer_asc':
        return (
          left.manufacturer.localeCompare(right.manufacturer) ||
          left.name.localeCompare(right.name)
        );
      case 'remaining_desc':
        return right.remaining_weight_g - left.remaining_weight_g;
      case 'remaining_asc':
        return left.remaining_weight_g - right.remaining_weight_g;
      case 'percent_asc':
        return left.remaining_percent - right.remaining_percent;
      case 'percent_desc':
        return right.remaining_percent - left.remaining_percent;
      case 'added_desc':
      default:
        return right.added_at.localeCompare(left.added_at);
    }
  };
}

/** Применяет поиск, фильтр по материалу и сортировку. */
export function querySpools(items: readonly Spool[], query: SpoolQuery): Spool[] {
  return items
    .filter((spool) => matchesQuery(spool, query))
    .slice()
    .sort(compareBySort(query.sort));
}

/** Сводка по произвольному набору катушек (для отфильтрованного списка). */
export function summarize(items: readonly Spool[]): {
  count: number;
  remaining: number;
  nominal: number;
  percent: number;
} {
  const remaining = items.reduce((sum, spool) => sum + spool.remaining_weight_g, 0);
  const nominal = items.reduce((sum, spool) => sum + spool.nominal_weight_g, 0);
  return {
    count: items.length,
    remaining,
    nominal,
    percent: nominal > 0 ? Math.round((remaining / nominal) * 1000) / 10 : 0,
  };
}
