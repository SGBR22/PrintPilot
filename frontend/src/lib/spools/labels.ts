/** Подписи предметных значений склада (тип материала). */

import type { MaterialType } from '$lib/api/types';
import { t } from '$lib/i18n';
import type { TranslationKey } from '$lib/i18n';

const MATERIAL_KEYS: Record<MaterialType, TranslationKey> = {
  pla: 'material.pla',
  petg: 'material.petg',
  abs: 'material.abs',
  asa: 'material.asa',
  tpu: 'material.tpu',
  pa: 'material.pa',
  pc: 'material.pc',
  hips: 'material.hips',
  support: 'material.support',
  other: 'material.other',
};

/** Короткая подпись типа материала. */
export function materialLabel(material: MaterialType): string {
  return t(MATERIAL_KEYS[material]);
}

/** Короткий серийный номер катушки: хвост UUID, чтобы различать дубли. */
export function spoolSerial(id: string): string {
  return id.slice(-4).toUpperCase();
}
