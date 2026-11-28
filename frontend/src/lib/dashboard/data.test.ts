import { describe, expect, it } from 'vitest';

import { EMPTY_SUMMARY } from '$lib/api/types';
import type { LowStockThreshold, Spool } from '$lib/api/types';
import {
  fillPercent,
  findSpool,
  isBelowThreshold,
  lowStockSpools,
  materialBreakdown,
  spoolTitle,
} from './data';

function at<T>(items: readonly T[], index: number): T {
  const value = items[index];
  if (value === undefined) throw new Error(`нет элемента с индексом ${index}`);
  return value;
}

function spool(overrides: Partial<Spool> & { id: string }): Spool {
  return {
    manufacturer: 'Bambu Lab',
    name: 'PLA Basic',
    material: 'pla',
    color_hex: '#ff8a00',
    color_name: null,
    nominal_weight_g: 1000,
    remaining_weight_g: 500,
    purchase_cost: null,
    note: null,
    added_at: '2026-01-01T00:00:00.000Z',
    updated_at: '2026-01-01T00:00:00.000Z',
    remaining_percent: 50,
    ...overrides,
  };
}

describe('materialBreakdown', () => {
  it('группирует остатки по материалам и считает доли', () => {
    const items = [
      spool({ id: 'a', material: 'pla', remaining_weight_g: 600, nominal_weight_g: 1000, remaining_percent: 60 }),
      spool({ id: 'b', material: 'pla', remaining_weight_g: 200, nominal_weight_g: 400, remaining_percent: 50 }),
      spool({ id: 'c', material: 'petg', remaining_weight_g: 200, nominal_weight_g: 1000, remaining_percent: 20 }),
    ];

    const result = materialBreakdown(items);
    expect(result).toHaveLength(2);
    expect(at(result, 0).material).toBe('pla');
    expect(at(result, 0).remaining).toBe(800);
    expect(at(result, 0).count).toBe(2);
    expect(at(result, 0).share).toBeCloseTo(80, 5);
    expect(at(result, 1).material).toBe('petg');
    expect(at(result, 1).share).toBeCloseTo(20, 5);
  });

  it('возвращает пустой список для пустого склада', () => {
    expect(materialBreakdown([])).toEqual([]);
  });

  it('не делит на ноль, когда остатков нет', () => {
    const item = spool({ id: 'a', remaining_weight_g: 0, remaining_percent: 0 });
    const result = materialBreakdown([item]);
    expect(at(result, 0).share).toBe(0);
  });
});

describe('isBelowThreshold', () => {
  const percent: LowStockThreshold = { value: 20, unit: 'percent' };
  const grams: LowStockThreshold = { value: 300, unit: 'grams' };

  it('сравнивает по процентам и по граммам', () => {
    const item = spool({ id: 'a', remaining_percent: 15, remaining_weight_g: 250 });
    expect(isBelowThreshold(item, percent)).toBe(true);
    expect(isBelowThreshold(item, grams)).toBe(true);

    const fuller = spool({ id: 'b', remaining_percent: 25, remaining_weight_g: 400 });
    expect(isBelowThreshold(fuller, percent)).toBe(false);
    expect(isBelowThreshold(fuller, grams)).toBe(false);
  });

  it('строгое неравенство: остаток ровно на пороге не считается низким', () => {
    const item = spool({ id: 'a', remaining_percent: 20 });
    expect(isBelowThreshold(item, percent)).toBe(false);
  });

  it('не падает на нечисловом пороге', () => {
    expect(isBelowThreshold(spool({ id: 'a' }), { value: Number.NaN, unit: 'percent' })).toBe(
      false,
    );
  });
});

describe('lowStockSpools', () => {
  it('фильтрует и сортирует от самого пустого', () => {
    const items = [
      spool({ id: 'a', name: 'A', remaining_percent: 12, remaining_weight_g: 120 }),
      spool({ id: 'b', name: 'B', remaining_percent: 4, remaining_weight_g: 40 }),
      spool({ id: 'c', name: 'C', remaining_percent: 80, remaining_weight_g: 800 }),
    ];
    const result = lowStockSpools(items, { value: 20, unit: 'percent' });
    expect(result.map((item) => item.id)).toEqual(['b', 'a']);
  });

  it('возвращает пустой список, когда все катушки полные', () => {
    const items = [spool({ id: 'a', remaining_percent: 90 })];
    expect(lowStockSpools(items, { value: 20, unit: 'percent' })).toEqual([]);
  });
});

describe('findSpool', () => {
  it('находит катушку по идентификатору и переживает удаление', () => {
    const items = [spool({ id: 'a' })];
    expect(findSpool(items, 'a')?.id).toBe('a');
    expect(findSpool(items, 'gone')).toBeUndefined();
    expect(findSpool(items, undefined)).toBeUndefined();
  });
});

describe('spoolTitle', () => {
  it('не дублирует производителя в наименовании', () => {
    expect(spoolTitle(spool({ id: 'a' }))).toBe('Bambu Lab PLA Basic');
    expect(
      spoolTitle(spool({ id: 'b', manufacturer: 'Bambu Lab', name: 'Bambu Lab PLA Matte' })),
    ).toBe('Bambu Lab PLA Matte');
    expect(spoolTitle(spool({ id: 'c', manufacturer: '  ' }))?.trim()).toBe('PLA Basic');
  });
});

describe('fillPercent', () => {
  it('ограничивает значение и не доверяет мусору', () => {
    expect(fillPercent({ ...EMPTY_SUMMARY, remaining_percent: 42.5 })).toBe(42.5);
    expect(fillPercent({ ...EMPTY_SUMMARY, remaining_percent: 140 })).toBe(100);
    expect(fillPercent({ ...EMPTY_SUMMARY, remaining_percent: -5 })).toBe(0);
    expect(fillPercent({ ...EMPTY_SUMMARY, remaining_percent: Number.NaN })).toBe(0);
  });
});
