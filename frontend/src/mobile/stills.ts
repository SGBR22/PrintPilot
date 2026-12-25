/** Фоны тем и их уменьшенные копии для выбора темы; рисует `scripts/phone-stills.mjs`. */
import type { PhonePalette } from '$lib/api/types';

const FILES = import.meta.glob<string>('./stills/*.webp', { eager: true, query: '?url', import: 'default' });

export function still(palette: PhonePalette, mode: 'dark' | 'light', small = false): string {
  return FILES[`./stills/${palette}-${mode}${small ? '-s' : ''}.webp`] ?? '';
}
