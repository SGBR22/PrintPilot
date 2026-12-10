/**
 * Расчёты «Обзора»: сводка по принтерам, список «Внимание» и расход
 * филамента. Чистые функции — виджеты только отображают результат.
 */

import type { PrinterSnapshot } from '$lib/api/printers';
import type { MaterialType, Spool, SpoolUsage } from '$lib/api/types';
import { dryness } from '$lib/printers/ams';
import { commandsRejected, isPrinting } from '$lib/printers/format';

export type FleetStatus = 'printing' | 'ready' | 'error' | 'offline';

/** Одно состояние принтера для сводки и карточек. */
export function fleetStatus(snapshot: PrinterSnapshot): FleetStatus {
  if (snapshot.connection !== 'connected' || snapshot.stale) return 'offline';
  const telemetry = snapshot.telemetry;
  if ((telemetry.print_error ?? 0) !== 0 || telemetry.state === 'FAILED') return 'error';
  if (isPrinting(snapshot)) return 'printing';
  return 'ready';
}

/** Сколько принтеров в каждом состоянии. */
export function fleetSummary(snapshots: readonly PrinterSnapshot[]): Record<FleetStatus, number> {
  const summary: Record<FleetStatus, number> = { printing: 0, ready: 0, error: 0, offline: 0 };
  for (const snapshot of snapshots) summary[fleetStatus(snapshot)] += 1;
  return summary;
}

/** Принтеры с идущим заданием, раньше всех заканчивающиеся — первыми. */
export function activeJobs(snapshots: readonly PrinterSnapshot[]): PrinterSnapshot[] {
  return snapshots
    .filter((snapshot) => fleetStatus(snapshot) === 'printing')
    .sort(
      (a, b) =>
        (a.telemetry.remaining_minutes ?? Number.POSITIVE_INFINITY) -
        (b.telemetry.remaining_minutes ?? Number.POSITIVE_INFINITY),
    );
}

/** Остаток катушки, ниже которого она попадает во «Внимание», %. */
export const ATTENTION_STOCK_PERCENT = 15;

export type AttentionItem =
  | { kind: 'printer_error'; tone: 'danger'; printerId: string; name: string; code: number; rejected: boolean }
  | { kind: 'printer_offline'; tone: 'warning'; printerId: string; name: string }
  | { kind: 'ams_wet'; tone: 'warning'; printerId: string; name: string; unit: number }
  | { kind: 'low_stock'; tone: 'warning'; spoolId: string; name: string; percent: number };

const TONE_ORDER = { danger: 0, warning: 1 } as const;

/** Всё, что требует внимания: ошибки, офлайн, влажный AMS, кончающийся склад. */
export function attentionItems(snapshots: readonly PrinterSnapshot[], spools: readonly Spool[]): AttentionItem[] {
  const items: AttentionItem[] = [];
  for (const snapshot of snapshots) {
    const { id, name } = snapshot.printer;
    if (fleetStatus(snapshot) === 'offline') {
      items.push({ kind: 'printer_offline', tone: 'warning', printerId: id, name });
      continue;
    }
    const code = snapshot.telemetry.print_error || snapshot.telemetry.hms_codes?.[0] || 0;
    if (code) {
      items.push({
        kind: 'printer_error',
        tone: 'danger',
        printerId: id,
        name,
        code,
        rejected: commandsRejected(snapshot),
      });
    }
    for (const unit of snapshot.telemetry.ams?.units ?? []) {
      if (dryness(unit.humidity)?.tone === 'wet') {
        items.push({ kind: 'ams_wet', tone: 'warning', printerId: id, name, unit: unit.index });
      }
    }
  }
  for (const spool of spools) {
    if (spool.remaining_percent < ATTENTION_STOCK_PERCENT) {
      items.push({
        kind: 'low_stock',
        tone: 'warning',
        spoolId: spool.id,
        name: spool.name,
        percent: spool.remaining_percent,
      });
    }
  }
  return items.sort((a, b) => TONE_ORDER[a.tone] - TONE_ORDER[b.tone]);
}

export interface MaterialUsage {
  material: MaterialType;
  grams: number;
  /** Стоимость в минорных единицах; `null`, если ни у одной катушки нет цены. */
  costMinor: number | null;
  currency: string | null;
}

/**
 * Расход по материалам со стоимостью: цена катушки делится на её номинальный
 * вес. Катушки, удалённые со склада, попадают в «прочее» без цены.
 */
export function usageByMaterial(usage: readonly SpoolUsage[], spools: readonly Spool[]): MaterialUsage[] {
  const byId = new Map(spools.map((spool) => [spool.id, spool]));
  const totals = new Map<MaterialType, MaterialUsage>();
  for (const entry of usage) {
    const spool = byId.get(entry.spool_id);
    const material: MaterialType = spool?.material ?? 'other';
    const total = totals.get(material) ?? { material, grams: 0, costMinor: null, currency: null };
    total.grams += entry.spent_g;
    const cost = spool?.purchase_cost;
    // Валюты не складываются: берётся первая встреченная, остальные без цены.
    if (cost && spool.nominal_weight_g > 0 && (total.currency === null || total.currency === cost.currency)) {
      total.currency = cost.currency;
      total.costMinor =
        (total.costMinor ?? 0) + Math.round((cost.amount_minor * entry.spent_g) / spool.nominal_weight_g);
    }
    totals.set(material, total);
  }
  return [...totals.values()].sort((a, b) => b.grams - a.grams);
}
