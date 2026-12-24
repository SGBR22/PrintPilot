import { describe, expect, it } from 'vitest';

import type { PrintJob } from '$lib/api/client';
import { failureShare, jobGrams } from './format';

const filament = (grams: number | null) => ({
  spool_id: null,
  material: null,
  color_hex: null,
  grams,
  meters: 1,
});
const job = (...grams: (number | null)[]) => ({ filaments: grams.map(filament) }) as PrintJob;

describe('история печати', () => {
  it('не выдаёт частичный вес за полный', () => {
    expect(jobGrams(job(1.5, 2))).toBe(3.5);
    expect(jobGrams(job(1.5, null))).toBeNull();
    expect(jobGrams(job())).toBeNull();
  });

  it('считает долю неудач и не делит на ноль', () => {
    const totals = { jobs: 4, seconds: 0, grams: 0, failed: 1, cancelled: 1 };
    expect(failureShare(totals)).toBe(50);
    expect(failureShare({ ...totals, jobs: 0 })).toBe(0);
  });
});
