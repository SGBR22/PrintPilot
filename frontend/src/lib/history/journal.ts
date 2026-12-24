/** Разбивка истории для журнала: дни, столбики активности, отклонение от плана. */
import type { PrintJob } from '$lib/api/client';

const DAY_MS = 86_400_000;

export interface Day {
  /** Начало местных суток. */
  date: Date;
  jobs: PrintJob[];
}

export interface Bucket {
  from: Date;
  /** Конец, не включая. */
  to: Date;
  seconds: number;
  jobs: number;
}

function dayStart(moment: Date): Date {
  return new Date(moment.getFullYear(), moment.getMonth(), moment.getDate());
}

/** Задания по местным дням начала; порядок заданий сохраняется. */
export function groupByDay(jobs: readonly PrintJob[]): Day[] {
  const days: Day[] = [];
  for (const job of jobs) {
    const date = dayStart(new Date(job.started_at));
    const last = days.at(-1);
    if (last?.date.getTime() === date.getTime()) last.jobs.push(job);
    else days.push({ date, jobs: [job] });
  }
  return days;
}

/** Сколько дней назад был этот день; 0 — сегодня. */
export function daysAgo(date: Date, now: Date): number {
  // Округление гасит час перехода на летнее время.
  return Math.round((dayStart(now).getTime() - date.getTime()) / DAY_MS);
}

/**
 * Время печати по дням, а за долгий период — по неделям или месяцам.
 * Первый столбик захватывает неполные сутки в начале периода: итоги их тоже считают.
 */
export function activity(jobs: readonly PrintJob[], days: number | null, now: Date): Bucket[] {
  const today = dayStart(now);
  const shift = (count: number) => new Date(today.getFullYear(), today.getMonth(), today.getDate() - count);
  const starts: Date[] = [];
  if (days !== null && days <= 30) {
    for (let back = days; back >= 0; back -= 1) starts.push(shift(back));
  } else if (days !== null && days <= 90) {
    for (let back = Math.ceil(days / 7) - 1; back >= 0; back -= 1) starts.push(shift(back * 7 + 6));
  } else {
    const oldest = new Date(Math.min(now.getTime(), ...jobs.map((job) => Date.parse(job.started_at))));
    const months = (today.getFullYear() - oldest.getFullYear()) * 12 + today.getMonth() - oldest.getMonth();
    for (let back = days === null ? Math.max(11, months) : 12; back >= 0; back -= 1) starts.push(new Date(today.getFullYear(), today.getMonth() - back, 1));
  }
  const buckets = starts.map((from, index) => ({ from, to: starts[index + 1] ?? shift(-1), seconds: 0, jobs: 0 }));
  for (const job of jobs) {
    const started = new Date(job.started_at);
    const bucket = buckets.find(({ from, to }) => started >= from && started < to);
    if (!bucket) continue;
    bucket.seconds += job.duration_s;
    bucket.jobs += 1;
  }
  return buckets;
}

/** Насколько печать отличилась от расчёта слайсера, секунды; `null` — сравнить нельзя. */
export function planDelta(job: PrintJob): number | null {
  return job.result === 'finished' && job.planned_s ? job.duration_s - job.planned_s : null;
}
