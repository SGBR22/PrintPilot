/**
 * Минимальная локализация без внешних зависимостей.
 *
 * Словари плоские, ключи типизированы из `ru.json`: если ключ добавлен только
 * в один язык, TypeScript и тест паритета это поймают.
 */

import en from './en.json';
import { getLocale } from './locale.svelte';
import ru from './ru.json';

export { getLocale, localeState, setLocale } from './locale.svelte';

export type LocaleCode = 'ru' | 'en';
export type TranslationKey = keyof typeof ru.translations;
export type ListKey = keyof typeof ru.lists;

type Dictionary = Record<TranslationKey, string>;
type ListDictionary = Record<ListKey, readonly string[]>;

const TRANSLATIONS: Record<LocaleCode, Dictionary> = {
  ru: ru.translations,
  en: en.translations as Dictionary,
};

const LISTS: Record<LocaleCode, ListDictionary> = {
  ru: ru.lists,
  en: en.lists as ListDictionary,
};

/** Список поддерживаемых языков. */
export const SUPPORTED_LOCALES: readonly LocaleCode[] = ['ru', 'en'];

/** Перевод по ключу с подстановкой `{name}`-параметров. */
export function t(key: TranslationKey, params?: Record<string, string | number>): string {
  const locale = getLocale();
  const template = TRANSLATIONS[locale][key] ?? TRANSLATIONS.ru[key] ?? key;
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name];
    return value === undefined ? match : String(value);
  });
}

const PLURAL_ORDER = ['one', 'few', 'many'];

/**
 * Подпись к числу. Формы в словаре идут через `|`: «один|два|пять»; если форма
 * одна, она подходит любому числу.
 */
export function tn(key: TranslationKey, count: number, params?: Record<string, string | number>): string {
  const forms = t(key, params).split('|');
  const at = PLURAL_ORDER.indexOf(new Intl.PluralRules(getLocale()).select(count));
  return forms[at] ?? forms[forms.length - 1] ?? key;
}

/** Элемент списка (для заглушек и подсказок). */
export function tList(key: ListKey): readonly string[] {
  return LISTS[getLocale()][key] ?? LISTS.ru[key] ?? [];
}

/** Словарь конкретного языка — для тестов и проверок паритета. */
export function dictionary(locale: LocaleCode): Dictionary {
  return TRANSLATIONS[locale];
}

/** Словари-списки конкретного языка. */
export function listDictionary(locale: LocaleCode): ListDictionary {
  return LISTS[locale];
}

// Экспорт используется в диагностике, чтобы TypeScript не считал модуль
// неиспользуемым при включённых строгих проверках.
export type { Dictionary, ListDictionary };
