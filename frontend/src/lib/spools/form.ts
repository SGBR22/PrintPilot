/**
 * Форма катушки: строки ввода ↔ проверенный документ для API.
 *
 * Проверки повторяют доменные правила ядра, чтобы пользователь видел ошибку
 * рядом с полем, а не только после отказа сервера. Ядро всё равно проверяет
 * данные заново: интерфейс — не граница безопасности.
 */

import type { CurrencyCode, MaterialType, Money, Spool, SpoolInput } from '$lib/api/types';
import type { TranslationKey } from '$lib/i18n';

/** Значения полей формы в том виде, в каком их видит пользователь. */
export interface SpoolFormValues {
  manufacturer: string;
  name: string;
  material: MaterialType;
  colorHex: string;
  colorName: string;
  nominalWeightG: string;
  remainingWeightG: string;
  /** Стоимость в основных единицах; пустая строка — «не указана». */
  cost: string;
  currency: CurrencyCode;
  note: string;
}

/** Поле формы, к которому относится ошибка. */
export type SpoolFormField = keyof SpoolFormValues;

/** Ошибки по полям. */
export type SpoolFormErrors = Partial<Record<SpoolFormField, TranslationKey>>;

/** Результат проверки формы. */
export interface SpoolFormResult {
  errors: SpoolFormErrors;
  /** Документ для API; `null`, если есть ошибки. */
  input: SpoolInput | null;
}

/** Пределы, совпадающие с `pp-domain`. */
export const NOMINAL_MIN_G = 50;
export const NOMINAL_MAX_G = 20_000;
export const MANUFACTURER_MAX_CHARS = 80;
export const NAME_MAX_CHARS = 120;
export const COLOR_NAME_MAX_CHARS = 40;
export const NOTE_MAX_CHARS = 500;
export const COST_MAX = 1_000_000;

/** Пустая форма для новой катушки. */
export function emptyForm(): SpoolFormValues {
  return {
    manufacturer: '',
    name: '',
    material: 'pla',
    // Нейтральный серый: пользователь выбирает цвет сам, а акцентный красный
    // в интерфейсе закреплён за предупреждениями.
    colorHex: '#8a8a86',
    colorName: '',
    nominalWeightG: '1000',
    remainingWeightG: '1000',
    cost: '',
    currency: 'rub',
    note: '',
  };
}

/** Заполняет форму значениями существующей катушки. */
export function formFromSpool(spool: Spool): SpoolFormValues {
  return {
    manufacturer: spool.manufacturer,
    name: spool.name,
    material: spool.material,
    colorHex: spool.color_hex,
    colorName: spool.color_name ?? '',
    nominalWeightG: String(spool.nominal_weight_g),
    remainingWeightG: String(spool.remaining_weight_g),
    cost: spool.purchase_cost ? formatCostInput(spool.purchase_cost) : '',
    currency: spool.purchase_cost?.currency ?? 'rub',
    note: spool.note ?? '',
  };
}

/** Стоимость в виде строки с двумя знаками: 2490 → «24.90». */
function formatCostInput(money: Money): string {
  return (money.amount_minor / 100).toFixed(2);
}

/** Разбирает число, допуская запятую как десятичный разделитель. */
export function parseNumber(raw: string): number | null {
  const normalized = raw.trim().replace(/\s+/g, '').replace(',', '.');
  if (normalized === '') return null;
  const value = Number(normalized);
  return Number.isFinite(value) ? value : null;
}

/** Проверяет форму и собирает документ для ядра. */
export function validate(form: SpoolFormValues): SpoolFormResult {
  const errors: SpoolFormErrors = {};

  const manufacturer = form.manufacturer.trim();
  if (manufacturer === '') errors.manufacturer = 'spool.form.required';
  else if (manufacturer.length > MANUFACTURER_MAX_CHARS) {
    errors.manufacturer = 'spool.form.tooLong';
  }

  const name = form.name.trim();
  if (name === '') errors.name = 'spool.form.required';
  else if (name.length > NAME_MAX_CHARS) errors.name = 'spool.form.tooLong';

  const colorName = form.colorName.trim();
  if (colorName.length > COLOR_NAME_MAX_CHARS) errors.colorName = 'spool.form.tooLong';

  const note = form.note.trim();
  if (note.length > NOTE_MAX_CHARS) errors.note = 'spool.form.tooLong';

  const colorHex = form.colorHex.trim().toLowerCase();
  if (!/^#[0-9a-f]{6}$/.test(colorHex)) errors.colorHex = 'spool.form.colorFormat';

  const nominal = parseNumber(form.nominalWeightG);
  if (nominal === null) errors.nominalWeightG = 'spool.form.number';
  else if (!Number.isInteger(nominal) || nominal < NOMINAL_MIN_G || nominal > NOMINAL_MAX_G) {
    errors.nominalWeightG = 'spool.form.nominalRange';
  }

  const remaining = parseNumber(form.remainingWeightG);
  if (remaining === null) errors.remainingWeightG = 'spool.form.number';
  else if (!Number.isInteger(remaining) || remaining < 0) {
    errors.remainingWeightG = 'spool.form.remainingRange';
  } else if (nominal !== null && remaining > nominal) {
    errors.remainingWeightG = 'spool.form.remainingRange';
  }

  let purchaseCost: Money | null = null;
  const cost = parseNumber(form.cost);
  if (form.cost.trim() !== '') {
    if (cost === null) errors.cost = 'spool.form.number';
    else if (cost < 0 || cost > COST_MAX) errors.cost = 'spool.form.costRange';
    else purchaseCost = { amount_minor: Math.round(cost * 100), currency: form.currency };
  }

  if (Object.keys(errors).length > 0) {
    return { errors, input: null };
  }

  return {
    errors,
    input: {
      manufacturer,
      name,
      material: form.material,
      color_hex: colorHex,
      color_name: colorName === '' ? null : colorName,
      nominal_weight_g: nominal as number,
      remaining_weight_g: remaining as number,
      purchase_cost: purchaseCost,
      note: note === '' ? null : note,
    },
  };
}

/** Процент остатка для предпросмотра в форме. */
export function previewPercent(form: SpoolFormValues): number {
  const nominal = parseNumber(form.nominalWeightG);
  const remaining = parseNumber(form.remainingWeightG);
  if (nominal === null || remaining === null || nominal <= 0) return 0;
  const ratio = (remaining / nominal) * 100;
  return Math.round(Math.min(100, Math.max(0, ratio)) * 10) / 10;
}
