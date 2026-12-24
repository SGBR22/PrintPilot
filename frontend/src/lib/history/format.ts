/** Подписи истории печати: длительность, граммы и доля неудач. */
import type { PrintHistory, PrintJob } from '$lib/api/client';
import type { LocaleCode } from '$lib/api/types';
import { formatDuration, formatNumber } from '$lib/format';
import { t } from '$lib/i18n';

export function jobTime(seconds: number): string {
  return formatDuration(seconds * 1000, {
    day: t('unit.day'),
    hour: t('unit.hour'),
    minute: t('unit.minute'),
    second: t('unit.second'),
  });
}

/** Граммы задания; `null`, если вес неизвестен хотя бы у одного филамента. */
export function jobGrams(job: PrintJob): number | null {
  if (job.filaments.length === 0) return null;
  let sum = 0;
  for (const filament of job.filaments) {
    if (filament.grams === null) return null;
    sum += filament.grams;
  }
  return sum;
}

/** Граммы для показа: до десятых, крупные — целыми. */
export function gramsText(grams: number, locale: LocaleCode): string {
  const value = grams >= 100 ? Math.round(grams) : Math.round(grams * 10) / 10;
  return `${formatNumber(value, locale)} ${t('unit.grams')}`;
}

/** Доля неудачных и отменённых среди законченных, %. */
export function failureShare(totals: PrintHistory['totals']): number {
  return totals.jobs === 0 ? 0 : ((totals.failed + totals.cancelled) / totals.jobs) * 100;
}
