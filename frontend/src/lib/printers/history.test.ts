import { describe, expect, it } from 'vitest';

import type { Telemetry } from '$lib/api/printers';

import {
  appendSample,
  axisBounds,
  downsample,
  HISTORY_WINDOW_MS,
  sample,
  realtimeTicks,
  seriesPath,
  seriesValues,
  timeLabels,
  type HistorySample,
} from './history';

const TELEMETRY: Telemetry = {
  state: 'RUNNING',
  job: 'bench.gcode',
  progress_percent: 42,
  remaining_minutes: 30,
  current_layer: 10,
  total_layers: 20,
  nozzle_celsius: 215,
  nozzle_target_celsius: 215,
  bed_celsius: 60,
  bed_target_celsius: 60,
  chamber_celsius: 31,
  speed_percent: 100,
  part_fan_level: 50,
  auxiliary_fan_level: null,
  chamber_fan_level: null,
  print_error: null,
  hms_codes: null,
  sensors: [
    { id: 'nozzle', actual: 215, target: 215 },
    { id: 'bed', actual: 60, target: 60 },
    { id: 'chamber', actual: 31, target: null },
  ],
  fans: [
    { id: 'part', name: 'part', percent: 50, controllable: true },
    { id: 'heatbreak', name: 'heatbreak', percent: 100, controllable: false },
  ],
  velocity_mm_s: 120,
  wifi_signal_dbm: -55,
  ams: {
    units: [{ index: 0, humidity: 12, temperature: 29, trays: [] }],
  },
};

function point(at: number, nozzle = 200, progress = 10): HistorySample {
  return {
    at,
    values: {
      'sensor:nozzle:actual': nozzle,
      'sensor:nozzle:target': 210,
      'sensor:bed:actual': 60,
      'sensor:bed:target': 60,
      'print:progress': progress,
    },
  };
}

describe('printer history', () => {
  it('строит замер из всех серий телеметрии', () => {
    const entry = sample(TELEMETRY, 1000);
    expect(entry.at).toBe(1000);
    expect(entry.values['sensor:nozzle:actual']).toBe(215);
    expect(entry.values['sensor:chamber:target']).toBeNull();
    expect(entry.values['fan:part']).toBe(50);
    expect(entry.values['print:progress']).toBeUndefined();
    expect(entry.values['print:velocity']).toBe(120);
    expect(entry.values['print:wifi']).toBe(-55);
    expect(entry.values['ams:0:humidity']).toBe(12);
  });

  it('строит замер из старых полей, если sensors ещё нет', () => {
    const entry = sample({ ...TELEMETRY, sensors: [] }, 1);
    expect(entry.values['sensor:nozzle:actual']).toBe(215);
    expect(entry.values['sensor:bed:target']).toBe(60);
  });

  it('обновляет последний замер, если интервал не прошёл', () => {
    const points = appendSample([], point(0), 5000);
    const updated = appendSample(points, point(2000, 201), 5000);
    expect(updated).toHaveLength(1);
    expect(updated[0]?.at).toBe(0);
    expect(updated[0]?.values['sensor:nozzle:actual']).toBe(201);
  });

  it('добавляет точку, когда от последнего замера прошёл интервал', () => {
    let points = appendSample([], point(0), 5000);
    for (let at = 1000; at <= 5000; at += 1000) {
      points = appendSample(points, point(at, 200 + at / 1000), 5000);
    }
    expect(points).toHaveLength(2);
    expect(points.at(-1)?.at).toBe(5000);
  });

  it('добавляет новый замер и обрезает окно', () => {
    const first = appendSample([], point(0), 5000);
    const second = appendSample(first, point(6000), 5000);
    expect(second).toHaveLength(2);
    const old = appendSample([point(0)], point(HISTORY_WINDOW_MS + 10), 0);
    expect(old.map((entry) => entry.at)).toEqual([HISTORY_WINDOW_MS + 10]);
  });

  it('прореживает длинную серию и сохраняет края', () => {
    const points = Array.from({ length: 1000 }, (_, index) => point(index * 1000));
    const thinned = downsample(points, 50);
    expect(thinned).toHaveLength(50);
    expect(thinned[0]?.at).toBe(0);
    expect(thinned.at(-1)?.at).toBe(999 * 1000);
  });

  it('не рисует путь без данных и строит его для серии', () => {
    expect(seriesPath([], 'sensor:nozzle:actual', 100, 40)).toBe('');
    expect(seriesPath([point(0)], 'sensor:nozzle:actual', 100, 40)).toBe('');
    const path = seriesPath(
      [point(0, 200), point(5000, 210)],
      'sensor:nozzle:actual',
      100,
      40,
      { min: 200, max: 210 },
    );
    expect(path.startsWith('M0.0 40.0')).toBe(true);
    expect(path).toContain('L100.0 0.0');
    expect(
      seriesValues([point(0, 200), point(1, 210)], 'sensor:nozzle:actual'),
    ).toEqual([200, 210]);
  });

  it('разрывает линию на пропуске и рисует прогресс', () => {
    const gap: HistorySample = {
      at: 2500,
      values: { 'sensor:nozzle:actual': null, 'print:progress': 30 },
    };
    const path = seriesPath(
      [point(0, 200, 0), gap, point(5000, 210, 50)],
      'sensor:nozzle:actual',
      100,
      40,
      { min: 200, max: 210 },
    );
    expect(path.match(/M/g)).toHaveLength(2);
    const progress = seriesPath(
      [point(0, 200, 0), point(5000, 200, 50)],
      'print:progress',
      100,
      40,
      { min: 0, max: 100 },
    );
    expect(progress).toContain('L100.0 20.0');
  });

  it('строит метки времени и границы осей', () => {
    const labels = timeLabels([point(0), point(60_000)], 3);
    expect(labels).toHaveLength(3);
    expect(labels[0]?.at).toBe(0);
    expect(axisBounds([215, 60], 'celsius')).toEqual({ min: 50, max: 250, step: 50 });
    expect(axisBounds([], 'celsius')).toEqual({ min: 0, max: 100, step: 20 });
    expect(axisBounds([10, 90], 'percent')).toEqual({ min: 0, max: 100, step: 20 });
  });
});

describe('realtime axis', () => {
  it('places 3–6 ticks on round marks inside the window', () => {
    const to = Date.UTC(2026, 0, 1, 12, 7, 30);
    const from = to - 5 * 60_000;
    const ticks = realtimeTicks(from, to);
    expect(ticks.length).toBeGreaterThanOrEqual(3);
    expect(ticks.length).toBeLessThanOrEqual(6);
    for (const tick of ticks) {
      expect(tick.at % 60_000).toBe(0);
      expect(tick.x).toBeGreaterThanOrEqual(0);
      expect(tick.x).toBeLessThanOrEqual(1);
    }
  });

  it('draws only points inside the window, measured from its edges', () => {
    const at = (ms: number, v: number) => ({ at: ms, values: { k: v } });
    const path = seriesPath([at(0, 1), at(1_000, 1), at(2_000, 2)], 'k', 100, 10, { min: 0, max: 2 }, { from: 1_000, to: 3_000 });
    expect(path.startsWith('M0.0')).toBe(true);
    expect(path).toContain('L50.0 0.0');
  });
});
