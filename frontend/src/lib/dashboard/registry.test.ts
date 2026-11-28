import { describe, expect, it } from 'vitest';

import { WIDGET_KINDS } from '$lib/api/types';
import { dictionary } from '$lib/i18n';
import { definitionFor, WIDGET_LIBRARY } from './registry';

describe('WIDGET_LIBRARY', () => {
  it('описывает каждый тип виджета ровно один раз', () => {
    expect(WIDGET_LIBRARY).toHaveLength(WIDGET_KINDS.length);
    const kinds = WIDGET_LIBRARY.map((entry) => entry.kind);
    expect(new Set(kinds).size).toBe(kinds.length);
    expect(kinds.sort()).toEqual([...WIDGET_KINDS].sort());
  });

  it('для каждой записи есть заголовок и описание на обоих языках', () => {
    for (const entry of WIDGET_LIBRARY) {
      for (const locale of ['ru', 'en'] as const) {
        const translations = dictionary(locale);
        expect(translations[entry.titleKey]?.trim(), `${locale}:${entry.titleKey}`).toBeTruthy();
        expect(
          translations[entry.descriptionKey]?.trim(),
          `${locale}:${entry.descriptionKey}`,
        ).toBeTruthy();
      }
    }
  });

  it('возвращает нейтральную подпись для неизвестного типа', () => {
    const unknown = definitionFor('printer_status' as never);
    expect(unknown.titleKey).toBe('dashboard.widget.empty');
  });
});
