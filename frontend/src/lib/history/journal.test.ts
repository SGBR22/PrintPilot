import { describe, expect, it } from 'vitest';

import type { PrintJob } from '$lib/api/client';

import { activity, daysAgo, groupByDay, planDelta } from './journal';

const job = (started: Date, extra: Partial<PrintJob> = {}): PrintJob => ({
  id: String(started.getTime()),
  printer_id: 'p',
  printer_name: 'P1S',
  name: 'cube',
  plate: 1,
  result: 'finished',
  started_at: started.toISOString(),
  finished_at: null,
  duration_s: 600,
  progress: 100,
  filament_source: null,
  estimated: false,
  filaments: [],
  planned_s: null,
  has_preview: false,
  has_file: false,
  ...extra,
});

const now = new Date(2026, 11, 24, 15, 0);

describe('журнал печати', () => {
  it('делит задания по местным суткам', () => {
    const days = groupByDay([
      job(new Date(2026, 11, 24, 0, 5)),
      job(new Date(2026, 11, 23, 23, 55)),
      job(new Date(2026, 11, 23, 8, 0)),
    ]);
    expect(days.map((day) => day.jobs.length)).toEqual([1, 2]);
    expect(days.map((day) => daysAgo(day.date, now))).toEqual([0, 1]);
  });

  it('каждое задание периода попадает ровно в один столбик', () => {
    const jobs = [job(now), job(new Date(2026, 11, 18, 0, 0)), job(new Date(2026, 10, 30, 12, 0))];
    expect(activity(jobs, 7, now).map((bucket) => bucket.jobs)).toEqual([0, 1, 0, 0, 0, 0, 0, 1]);
    for (const days of [30, 90, 365, null]) {
      expect(activity(jobs, days, now).reduce((sum, bucket) => sum + bucket.jobs, 0)).toBe(3);
    }
    expect(activity(jobs, null, now)).toHaveLength(12);
    // Сутки начала периода неполные, а «всё время» достаёт до самой старой печати.
    expect(activity([job(new Date(2026, 11, 17, 20, 0))], 7, now)[0]?.jobs).toBe(1);
    expect(activity([job(new Date(2026, 0, 2)), job(new Date(2024, 0, 2))], null, now)[0]?.jobs).toBe(1);
    expect(activity([job(new Date(2025, 11, 28))], 365, now)[0]?.jobs).toBe(1);
  });

  it('сравнивает с планом только законченную печать', () => {
    expect(planDelta(job(now, { planned_s: 500 }))).toBe(100);
    expect(planDelta(job(now, { planned_s: 500, result: 'failed' }))).toBeNull();
    expect(planDelta(job(now))).toBeNull();
  });
});
