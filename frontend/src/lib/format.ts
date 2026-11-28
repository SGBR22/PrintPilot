/** Форматирование значений для интерфейса (без DOM и без сторонних библиотек). */

import type { LocaleCode } from '$lib/api/types';

const LOCALE_TAGS: Record<LocaleCode, string> = {
  ru: 'ru-RU',
  en: 'en-US',
};

/** Разложение длительности на компоненты. */
export interface DurationParts {
  days: number;
  hours: number;
  minutes: number;
  seconds: number;
}

/** Разлагает миллисекунды на дни/часы/минуты/секунды. */
export function durationParts(milliseconds: number): DurationParts {
  const safe = Number.isFinite(milliseconds) && milliseconds > 0 ? milliseconds : 0;
  const totalSeconds = Math.floor(safe / 1000);
  return {
    days: Math.floor(totalSeconds / 86_400),
    hours: Math.floor((totalSeconds % 86_400) / 3_600),
    minutes: Math.floor((totalSeconds % 3_600) / 60),
    seconds: totalSeconds % 60,
  };
}

/** Подписи единиц времени для компактной строки. */
export interface DurationUnits {
  day: string;
  hour: string;
  minute: string;
  second: string;
}

/** Компактная строка длительности: две старшие непустые единицы. */
export function formatDuration(milliseconds: number, units: DurationUnits): string {
  const parts = durationParts(milliseconds);
  const chunks: string[] = [];

  if (parts.days > 0) chunks.push(`${parts.days}${units.day}`);
  if (parts.hours > 0) chunks.push(`${parts.hours}${units.hour}`);
  if (parts.days === 0 && parts.minutes > 0) chunks.push(`${parts.minutes}${units.minute}`);
  if (parts.days === 0 && parts.hours === 0 && parts.seconds > 0) {
    chunks.push(`${parts.seconds}${units.second}`);
  }

  return chunks.length > 0 ? chunks.slice(0, 2).join(' ') : `0${units.second}`;
}

/** Дата и время в локали пользователя; пустое/невалидное значение → прочерк. */
export function formatDateTime(value: string | null | undefined, locale: LocaleCode): string {
  if (!value) return '—';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return '—';
  return new Intl.DateTimeFormat(LOCALE_TAGS[locale], {
    dateStyle: 'short',
    timeStyle: 'medium',
  }).format(date);
}

/** Укороченный путь: длинные пути не должны ломать вёрстку.
 *
 * Сохраняем хвост (имя файла и ближайшие каталоги) и помечаем пропуск
 * многоточием: `…\data\studio.sqlite3` читается лучше, чем обрез конца.
 */
export function shortenPath(path: string, maxLength = 40): string {
  if (path.length <= maxLength) return path;

  const separator = path.includes('\\') ? '\\' : '/';
  const parts = path.split(/[\\/]+/).filter(Boolean);
  const prefix = `…${separator}`;
  const kept: string[] = [];

  for (let index = parts.length - 1; index >= 0; index -= 1) {
    const segment = parts[index];
    if (segment === undefined) continue;
    const candidate = [segment, ...kept];
    const rendered = prefix + candidate.join(separator);
    if (rendered.length > maxLength && kept.length > 0) break;
    kept.unshift(segment);
  }

  return prefix + kept.join(separator);
}

/** Число с разделителями разрядов. */
export function formatNumber(value: number, locale: LocaleCode): string {
  if (!Number.isFinite(value)) return '—';
  return new Intl.NumberFormat(LOCALE_TAGS[locale]).format(value);
}

/** Дата без времени: для списков, где важны сутки, а не секунды. */
export function formatDate(value: string | null | undefined, locale: LocaleCode): string {
  if (!value) return '—';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return '—';
  return new Intl.DateTimeFormat(LOCALE_TAGS[locale], { dateStyle: 'medium' }).format(date);
}

/**
 * Процент с локализованным разделителем: 61.2 → «61,2%» в русском.
 *
 * Целое значение печатается без дробной части, чтобы «74%» не превращалось
 * в «74,0%».
 */
export function formatPercent(value: number, locale: LocaleCode): string {
  const formatted = formatPercentValue(value, locale);
  return formatted === '—' ? formatted : `${formatted}%`;
}

/** Только число процента, без знака: нужно для вёрстки значка. */
export function formatPercentValue(value: number, locale: LocaleCode): string {
  if (!Number.isFinite(value)) return '—';
  const rounded = Math.round(value * 10) / 10;
  const digits = Number.isInteger(rounded) ? 0 : 1;
  return new Intl.NumberFormat(LOCALE_TAGS[locale], {
    minimumFractionDigits: digits,
    maximumFractionDigits: 1,
  }).format(rounded);
}

/**
 * Размер в мегабайтах: для индикатора загрузки обновления.
 *
 * Байты приходят из плагина, но пользователю нужен сопоставимый масштаб,
 * поэтому всё показывается в мегабайтах с одним знаком после запятой.
 */
export function formatMegabytes(
  bytes: number,
  locale: LocaleCode,
  megabyteLabel: string,
): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—';
  const megabytes = Math.round((bytes / (1024 * 1024)) * 10) / 10;
  return `${formatNumber(megabytes, locale)} ${megabyteLabel}`;
}

/** Стоимость в валюте катушки; сумма хранится в минорных единицах. */
export function formatMoney(
  amountMinor: number,
  currency: string,
  locale: LocaleCode,
): string {
  if (!Number.isFinite(amountMinor)) return '—';
  try {
    return new Intl.NumberFormat(LOCALE_TAGS[locale], {
      style: 'currency',
      currency: currency.toUpperCase(),
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    }).format(amountMinor / 100);
  } catch {
    return `${(amountMinor / 100).toFixed(2)} ${currency.toUpperCase()}`;
  }
}
