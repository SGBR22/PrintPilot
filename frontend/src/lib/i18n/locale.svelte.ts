/**
 * Реактивное состояние языка.
 *
 * Runes доступны только в `.svelte.ts`, поэтому язык живёт здесь, а функции
 * перевода — в `index.ts`. Благодаря `$state` любой вызов `t()` внутри
 * разметки автоматически пересчитывается при смене языка.
 */

import type { LocaleCode } from '$lib/api/types';

export const localeState = $state<{ code: LocaleCode }>({ code: 'ru' });

/** Переключает язык и синхронизирует атрибут `lang` документа. */
export function setLocale(locale: LocaleCode): void {
  localeState.code = locale;
  if (typeof document !== 'undefined') {
    document.documentElement.lang = locale;
  }
}

/** Текущий язык интерфейса. */
export function getLocale(): LocaleCode {
  return localeState.code;
}
