import { describe, expect, it } from 'vitest';

import type { MaterialType, Spool } from '$lib/api/types';

import { DEFAULT_QUERY, LOW_STOCK_PERCENT, querySpools, summarize } from './query';

function spool(overrides: Partial<Spool> & { id: string }): Spool {
  const spool: Spool = {
    manufacturer: 'Bambu Lab',
    name: 'PLA Basic',
    material: 'pla' as MaterialType,
    color_hex: '#ff8a00',
    color_name: 'Orange',
    nominal_weight_g: 1000,
    remaining_weight_g: 500,
    purchase_cost: null,
    note: null,
    added_at: '2026-11-01T10:00:00.000Z',
    updated_at: '2026-11-01T10:00:00.000Z',
    remaining_percent: 50,
    ...overrides,
  };
  return spool;
}

const STOCK: Spool[] = [
  spool({ id: 'a', name: 'PLA Basic', material: 'pla', added_at: '2026-11-01T10:00:00.000Z' }),
  spool({
    id: 'b',
    manufacturer: 'eSun',
    name: 'PETG Solid',
    material: 'petg',
    color_name: 'Blue',
    added_at: '2026-11-05T10:00:00.000Z',
    remaining_weight_g: 100,
    remaining_percent: 10,
  }),
  spool({
    id: 'c',
    manufacturer: 'Prusament',
    name: 'ASA Orange',
    material: 'asa',
    color_hex: '#ff0000',
    color_name: null,
    note: 'для корпусов',
    added_at: '2026-10-20T10:00:00.000Z',
    remaining_weight_g: 1000,
    remaining_percent: 100,
  }),
];

describe('querySpools', () => {
  it('по умолчанию отдаёт весь склад, сначала новые', () => {
    const result = querySpools(STOCK, DEFAULT_QUERY);
    expect(result.map((item) => item.id)).toEqual(['b', 'a', 'c']);
  });

  it('ищет по производителю, наименованию, цвету и примечанию', () => {
    const search = (text: string): string[] =>
      querySpools(STOCK, { ...DEFAULT_QUERY, search: text }).map((item) => item.id);

    expect(search('esun')).toEqual(['b']);
    expect(search('ASA')).toEqual(['c']);
    expect(search('blue')).toEqual(['b']);
    expect(search('корпус')).toEqual(['c']);
    expect(search('#ff0000')).toEqual(['c']);
  });

  it('понимает несколько слов в любом порядке', () => {
    expect(
      querySpools(STOCK, { ...DEFAULT_QUERY, search: 'petg eSun' }).map((item) => item.id),
    ).toEqual(['b']);
    expect(querySpools(STOCK, { ...DEFAULT_QUERY, search: 'petg никто' })).toHaveLength(0);
  });

  it('игнорирует регистр и лишние пробелы', () => {
    expect(querySpools(STOCK, { ...DEFAULT_QUERY, search: '  PETG   ' })).toHaveLength(1);
  });

  it('фильтрует по типу материала', () => {
    const result = querySpools(STOCK, { ...DEFAULT_QUERY, material: 'petg' });
    expect(result.map((item) => item.id)).toEqual(['b']);
  });

  it('сортирует по остатку и проценту в обе стороны', () => {
    const ids = (sort: (typeof DEFAULT_QUERY)['sort']): string[] =>
      querySpools(STOCK, { ...DEFAULT_QUERY, sort }).map((item) => item.id);

    expect(ids('remaining_desc')).toEqual(['c', 'a', 'b']);
    expect(ids('remaining_asc')).toEqual(['b', 'a', 'c']);
    expect(ids('percent_desc')).toEqual(['c', 'a', 'b']);
    expect(ids('percent_asc')).toEqual(['b', 'a', 'c']);
  });

  it('сортирует по наименованию и производителю', () => {
    const ids = (sort: (typeof DEFAULT_QUERY)['sort']): string[] =>
      querySpools(STOCK, { ...DEFAULT_QUERY, sort }).map((item) => item.id);

    expect(ids('name_asc')).toEqual(['c', 'b', 'a']);
    expect(ids('manufacturer_asc')).toEqual(['a', 'b', 'c']);
  });

  it('сортирует по дате добавления в обе стороны', () => {
    const ids = (sort: (typeof DEFAULT_QUERY)['sort']): string[] =>
      querySpools(STOCK, { ...DEFAULT_QUERY, sort }).map((item) => item.id);

    expect(ids('added_desc')).toEqual(['b', 'a', 'c']);
    expect(ids('added_asc')).toEqual(['c', 'a', 'b']);
  });

  it('не меняет исходный массив', () => {
    const before = STOCK.map((item) => item.id);
    querySpools(STOCK, { ...DEFAULT_QUERY, sort: 'name_asc' });
    expect(STOCK.map((item) => item.id)).toEqual(before);
  });
});

describe('summarize', () => {
  it('считает количество, остаток и процент', () => {
    expect(summarize(STOCK)).toEqual({
      count: 3,
      remaining: 1600,
      nominal: 3000,
      percent: 53.3,
    });
  });

  it('на пустом складе возвращает нули', () => {
    expect(summarize([])).toEqual({ count: 0, remaining: 0, nominal: 0, percent: 0 });
  });
});

describe('порог «мало пластика»', () => {
  it('остаётся положительным и ниже половины', () => {
    expect(LOW_STOCK_PERCENT).toBeGreaterThan(0);
    expect(LOW_STOCK_PERCENT).toBeLessThan(50);
  });
});
