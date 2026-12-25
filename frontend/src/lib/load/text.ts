/** Числа нагрузки словами; чего нет — прочерк. */
import type { LocaleCode } from '$lib/api/types';
import { formatNumber } from '$lib/format';
import { getLocale, t } from '$lib/i18n';

import type { LoadSample } from './load.svelte';

const GB = 1024 ** 3;
const MB = 1024 ** 2;

type Maybe = number | null | undefined;

const round = (value: number, digits: number) => formatNumber(Number(value.toFixed(digits)), getLocale() as LocaleCode);

export const percent = (value: Maybe): string => (value == null ? '—' : `${round(value, value < 10 ? 1 : 0)} %`);

export function bytes(value: Maybe): string {
  if (value == null) return '—';
  return value < GB ? `${round(value / MB, 0)} ${t('load.mb')}` : `${round(value / GB, 1)} ${t('load.gb')}`;
}

const degrees = (value: Maybe): string => (value == null ? '—' : `${round(value, 1)} °C`);
const watts = (value: Maybe): string => (value == null ? '—' : `${round(value, 1)} ${t('load.watt')}`);

/** Строки подробного вида: название и значение. */
export function rows(sample: LoadSample | null, onPhone = false): [string, string][] {
  const phone = sample?.phone;
  const memory = sample?.system_memory == null ? '—' : t('load.of', { used: bytes(sample.system_memory), total: bytes(sample.total_memory) });
  const list: [string, string][] = [
    [t('load.app_cpu'), percent(sample?.app_cpu)],
    [t('load.app_memory'), bytes(sample?.app_memory)],
  ];
  if (onPhone) {
    list.push(
      [t('load.power'), phone?.plugged ? t('load.charging') : watts(phone?.watts)],
      [t('load.temperature'), degrees(phone?.temperature)],
      [t('load.thermal'), phone ? t(`load.thermal.${Math.min(4, Math.max(0, phone.thermal)) as 0}`) : '—'],
      [t('load.moving'), phone ? String(phone.moving) : '—'],
    );
  } else list.push([t('load.system_cpu'), percent(sample?.system_cpu)]);
  list.push([t('load.system_memory'), memory]);
  return list;
}

/** Короткая плашка. */
export function brief(sample: LoadSample | null): string {
  const phone = sample?.phone;
  const parts = [`CPU ${percent(sample?.app_cpu)}`, bytes(sample?.app_memory)];
  if (phone) parts.push(degrees(phone.temperature), ...(phone.plugged ? [] : [watts(phone.watts)]));
  return parts.join(' · ');
}
