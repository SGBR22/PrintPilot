import type { Spool } from '$lib/api/types';
import { materialLabel } from '$lib/spools/labels';

export function spoolName(spool: Spool): string {
  return `${spool.manufacturer} ${materialLabel(spool.material)}, ${spool.color_name ?? spool.color_hex}`;
}
