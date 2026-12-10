import { describe, expect, it } from 'vitest';

import type { PrinterSnapshot } from '$lib/api/printers';
import type { Spool } from '$lib/api/types';

import { activeJobs, attentionItems, fleetStatus, fleetSummary, usageByMaterial } from './overview';

function snap(id: string, over: Record<string, unknown> = {}, connection = 'connected'): PrinterSnapshot {
  return {
    printer: { id, name: id.toUpperCase() },
    connection,
    stale: false,
    telemetry: { state: 'IDLE', print_error: 0, hms_codes: [], remaining_minutes: null, ...over },
  } as unknown as PrinterSnapshot;
}

const spool = (id: string, material: string, percent: number, cost: number | null = null) =>
  ({
    id,
    name: `Spool ${id}`,
    material,
    remaining_percent: percent,
    nominal_weight_g: 1000,
    purchase_cost: cost === null ? null : { amount_minor: cost, currency: 'RUB' },
  }) as unknown as Spool;

describe('overview', () => {
  it('classifies printers', () => {
    expect(fleetStatus(snap('a', { state: 'RUNNING' }))).toBe('printing');
    expect(fleetStatus(snap('a', { print_error: 0x0500400e }))).toBe('error');
    expect(fleetStatus(snap('a', {}, 'disconnected'))).toBe('offline');
    expect(fleetSummary([snap('a', { state: 'RUNNING' }), snap('b'), snap('c', {}, 'disconnected')])).toEqual({
      printing: 1,
      ready: 1,
      error: 0,
      offline: 1,
    });
  });

  it('orders active jobs by time left', () => {
    const jobs = activeJobs([
      snap('slow', { state: 'RUNNING', remaining_minutes: 90 }),
      snap('idle'),
      snap('fast', { state: 'RUNNING', remaining_minutes: 5 }),
    ]);
    expect(jobs.map((job) => job.printer.id)).toEqual(['fast', 'slow']);
  });

  it('collects attention items, errors first', () => {
    const items = attentionItems(
      [
        snap('off', {}, 'disconnected'),
        snap('err', { print_error: 65543, ams: { units: [{ index: 0, humidity: 1, trays: [] }] } }),
      ],
      [spool('s1', 'pla', 8), spool('s2', 'pla', 80)],
    );
    expect(items.map((item) => item.kind)).toEqual(['printer_error', 'printer_offline', 'ams_wet', 'low_stock']);
    expect(items[0]).toMatchObject({ rejected: true, code: 65543 });
  });

  it('sums usage by material with cost per gram', () => {
    const usage = usageByMaterial(
      [
        { spool_id: 'a', spent_g: 100 },
        { spool_id: 'b', spent_g: 50 },
        { spool_id: 'gone', spent_g: 10 },
      ],
      [spool('a', 'pla', 50, 2000_00), spool('b', 'pla', 50), spool('c', 'petg', 50)],
    );
    expect(usage).toEqual([
      { material: 'pla', grams: 150, costMinor: 200_00, currency: 'RUB' },
      { material: 'other', grams: 10, costMinor: null, currency: null },
    ]);
  });
});
