import { afterEach, describe, expect, it } from 'vitest';

import {
  dictionary,
  getLocale,
  listDictionary,
  setLocale,
  t,
  tList,
  type TranslationKey,
} from './index';

afterEach(() => {
  setLocale('ru');
});

describe('i18n', () => {
  it('содержит одинаковый набор ключей в русском и английском', () => {
    const ru = Object.keys(dictionary('ru')).sort();
    const en = Object.keys(dictionary('en')).sort();
    expect(en).toEqual(ru);
  });

  it('содержит одинаковый набор списков и одинаковую их длину', () => {
    const ru = listDictionary('ru');
    const en = listDictionary('en');
    expect(Object.keys(en).sort()).toEqual(Object.keys(ru).sort());

    for (const key of Object.keys(ru) as (keyof typeof ru)[]) {
      expect(en[key].length, `list ${String(key)}`).toBe(ru[key].length);
    }
  });

  it('не содержит пустых значений', () => {
    for (const locale of ['ru', 'en'] as const) {
      for (const [key, value] of Object.entries(dictionary(locale))) {
        expect(value.trim(), `${locale}:${key}`).not.toBe('');
      }
    }
  });

  it('переводит по ключу и переключает язык', () => {
    expect(t('nav.printers')).toBe('Принтеры');
    setLocale('en');
    expect(getLocale()).toBe('en');
    expect(t('nav.printers')).toBe('Printers');
  });

  it('подставляет параметры', () => {
    expect(t('dashboard.events.total', { count: 3 })).toBe('Всего событий');
    expect(t('unit.hour')).toBe(' ч');
  });

  it('возвращает списки и меняет их вместе с языком', () => {
    expect(tList('printers').length).toBeGreaterThan(0);
    const ruFirst = tList('materials')[0];
    setLocale('en');
    expect(tList('materials')[0]).not.toBe(ruFirst);
  });

  it('не падает на неизвестном ключе (устойчивость к рассинхрону)', () => {
    expect(t('missing.key' as TranslationKey)).toBe('missing.key');
  });
});
