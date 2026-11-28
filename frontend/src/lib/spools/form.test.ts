import { describe, expect, it } from 'vitest';

import type { Spool } from '$lib/api/types';

import {
  COST_MAX,
  NOMINAL_MAX_G,
  NOMINAL_MIN_G,
  emptyForm,
  formFromSpool,
  parseNumber,
  previewPercent,
  validate,
} from './form';

const SPOOL: Spool = {
  id: 'a',
  manufacturer: 'Bambu Lab',
  name: 'PLA Basic',
  material: 'pla',
  color_hex: '#ff8a00',
  color_name: 'Orange',
  nominal_weight_g: 1000,
  remaining_weight_g: 740,
  purchase_cost: { amount_minor: 2490, currency: 'rub' },
  note: 'полка A',
  added_at: '2026-11-01T10:00:00.000Z',
  updated_at: '2026-11-01T10:00:00.000Z',
  remaining_percent: 74,
};

describe('parseNumber', () => {
  it('принимает запятую и пробелы', () => {
    expect(parseNumber('1 990,50')).toBe(1990.5);
    expect(parseNumber(' 42 ')).toBe(42);
  });

  it('возвращает null для пустого и нечислового значения', () => {
    expect(parseNumber('')).toBeNull();
    expect(parseNumber('abc')).toBeNull();
  });
});

describe('formFromSpool / emptyForm', () => {
  it('переносит катушку в форму без потерь', () => {
    const form = formFromSpool(SPOOL);
    expect(form.manufacturer).toBe('Bambu Lab');
    expect(form.nominalWeightG).toBe('1000');
    expect(form.remainingWeightG).toBe('740');
    expect(form.cost).toBe('24.90');
    expect(form.currency).toBe('rub');
    expect(form.note).toBe('полка A');
  });

  it('пустая форма заполнена разумными значениями', () => {
    const form = emptyForm();
    expect(form.nominalWeightG).toBe('1000');
    expect(form.remainingWeightG).toBe('1000');
    expect(form.cost).toBe('');
    expect(validate(form).errors.name).toBe('spool.form.required');
  });

  it('переживает круговой путь через форму', () => {
    const result = validate(formFromSpool(SPOOL));
    expect(result.errors).toEqual({});
    expect(result.input).toEqual({
      manufacturer: 'Bambu Lab',
      name: 'PLA Basic',
      material: 'pla',
      color_hex: '#ff8a00',
      color_name: 'Orange',
      nominal_weight_g: 1000,
      remaining_weight_g: 740,
      purchase_cost: { amount_minor: 2490, currency: 'rub' },
      note: 'полка A',
    });
  });

  it('без стоимости отправляет null, а не нулевую цену', () => {
    const result = validate(formFromSpool({ ...SPOOL, purchase_cost: null }));
    expect(result.input?.purchase_cost).toBeNull();
  });
});

describe('validate', () => {
  it('требует производителя и наименование', () => {
    const form = { ...formFromSpool(SPOOL), manufacturer: '  ', name: '' };
    const result = validate(form);
    expect(result.errors.manufacturer).toBe('spool.form.required');
    expect(result.errors.name).toBe('spool.form.required');
    expect(result.input).toBeNull();
  });

  it('отклоняет пустые необязательные строки как null', () => {
    const result = validate({
      ...formFromSpool(SPOOL),
      colorName: '   ',
      note: '',
    });
    expect(result.input?.color_name).toBeNull();
    expect(result.input?.note).toBeNull();
  });

  it('держит массу в допустимом диапазоне ядра', () => {
    const low = validate({ ...formFromSpool(SPOOL), nominalWeightG: String(NOMINAL_MIN_G - 1) });
    expect(low.errors.nominalWeightG).toBe('spool.form.nominalRange');

    const high = validate({ ...formFromSpool(SPOOL), nominalWeightG: String(NOMINAL_MAX_G + 1) });
    expect(high.errors.nominalWeightG).toBe('spool.form.nominalRange');

    const ok = validate({
      ...formFromSpool(SPOOL),
      nominalWeightG: String(NOMINAL_MAX_G),
      remainingWeightG: String(NOMINAL_MAX_G),
    });
    expect(ok.errors).toEqual({});
  });

  it('не даёт остатку превысить номинал или уйти в минус', () => {
    const above = validate({ ...formFromSpool(SPOOL), remainingWeightG: '1001' });
    expect(above.errors.remainingWeightG).toBe('spool.form.remainingRange');

    const negative = validate({ ...formFromSpool(SPOOL), remainingWeightG: '-1' });
    expect(negative.errors.remainingWeightG).toBe('spool.form.remainingRange');
  });

  it('отклоняет дробную массу', () => {
    const result = validate({ ...formFromSpool(SPOOL), nominalWeightG: '1000,5' });
    expect(result.errors.nominalWeightG).toBe('spool.form.nominalRange');
  });

  it('проверяет формат цвета', () => {
    const result = validate({ ...formFromSpool(SPOOL), colorHex: 'orange' });
    expect(result.errors.colorHex).toBe('spool.form.colorFormat');

    const normalized = validate({ ...formFromSpool(SPOOL), colorHex: '#FF8A00' });
    expect(normalized.input?.color_hex).toBe('#ff8a00');
  });

  it('проверяет стоимость', () => {
    const negative = validate({ ...formFromSpool(SPOOL), cost: '-1' });
    expect(negative.errors.cost).toBe('spool.form.costRange');

    const huge = validate({ ...formFromSpool(SPOOL), cost: String(COST_MAX + 1) });
    expect(huge.errors.cost).toBe('spool.form.costRange');

    const parsed = validate({ ...formFromSpool(SPOOL), cost: '1990', currency: 'usd' });
    expect(parsed.input?.purchase_cost).toEqual({ amount_minor: 199000, currency: 'usd' });
  });

  it('ограничивает длину строк', () => {
    const result = validate({
      ...formFromSpool(SPOOL),
      manufacturer: 'x'.repeat(81),
      name: 'x'.repeat(121),
      colorName: 'x'.repeat(41),
      note: 'x'.repeat(501),
    });
    expect(result.errors.manufacturer).toBe('spool.form.tooLong');
    expect(result.errors.name).toBe('spool.form.tooLong');
    expect(result.errors.colorName).toBe('spool.form.tooLong');
    expect(result.errors.note).toBe('spool.form.tooLong');
  });
});

describe('previewPercent', () => {
  it('считает процент для предпросмотра', () => {
    expect(previewPercent(formFromSpool(SPOOL))).toBe(74);
    expect(previewPercent({ ...formFromSpool(SPOOL), remainingWeightG: '1' })).toBe(0.1);
  });

  it('не делит на ноль и не выходит за диапазон', () => {
    expect(previewPercent({ ...emptyForm(), nominalWeightG: '0' })).toBe(0);
    expect(previewPercent({ ...formFromSpool(SPOOL), remainingWeightG: '5000' })).toBe(100);
  });
});
