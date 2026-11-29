import { describe, expect, it } from 'vitest';

import type { Telemetry } from '$lib/api/printers';

import {
  appendSample,
  downsample,
  HISTORY_WINDOW_MS,
  progressPath,
  sample,
  sensorIds,
  seriesPath,
  seriesValues,
  temperatureBounds,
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
};

function point(at: number, nozzle = 200, progress = 10): HistorySample {
  return {
    at,
    sensors: {
      nozzle: { actual: nozzle, target: 210 },
      bed: { actual: 60, target: 60 },
    },
    progress,
  };
}

describe('printer history', () => {
  it('строит замер из датчиков телеметрии', () => {
    const entry = sample(TELEMETRY, 1000);
    expect(entry.at).toBe(1000);
    expect(entry.progress).toBe(42);
    expect(entry.sensors.nozzle).toEqual({ actual: 215, target: 215 });
    expect(entry.sensors.chamber).toEqual({ actual: 31, target: null });
    expect(sensorIds([entry])).toEqual(['nozzle', 'bed', 'chamber']);
  });

  it('строит замер из старых полей, если sensors ещё нет', () => {
    const entry = sample({ ...TELEMETRY, sensors: [] }, 1);
    expect(entry.sensors.nozzle).toEqual({ actual: 215, target: 215 });
    expect(entry.sensors.bed).toEqual({ actual: 60, target: 60 });
  });

  it('обновляет последний замер, если интервал не прошёл', () => {
    const points = appendSample([], point(0), 5000);
    const updated = appendSample(points, point(2000, 201), 5000);
    expect(updated).toHaveLength(1);
    expect(updated[0]?.at).toBe(0);
    expect(updated[0]?.sensors.nozzle?.actual).toBe(201);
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
    expect(seriesPath([], 'nozzle', 'actual', 100, 40)).toBe('');
    expect(seriesPath([point(0)], 'nozzle', 'actual', 100, 40)).toBe('');
    const path = seriesPath([point(0, 200), point(5000, 210)], 'nozzle', 'actual', 100, 40, {
      min: 200,
      max: 210,
    });
    expect(path.startsWith('M0.0 40.0')).toBe(true);
    expect(path).toContain('L100.0 0.0');
    expect(seriesValues([point(0, 200), point(1, 210)], 'nozzle', 'actual')).toEqual([200, 210]);
  });

  it('рисует цель отдельной серией и прогресс в процентах', () => {
    const target = seriesPath([point(0), point(5000)], 'nozzle', 'target', 100, 40, {
      min: 200,
      max: 210,
    });
    expect(target.length).toBeGreaterThan(0);
    const progress = progressPath([point(0, 200, 0), point(5000, 200, 50)], 100, 40);
    expect(progress).toContain('L100.0 20.0');
  });

  it('строит метки времени и границы температуры', () => {
    const labels = timeLabels([point(0), point(60_000)], 3);
    expect(labels).toHaveLength(3);
    expect(labels[0]?.at).toBe(0);
    expect(temperatureBounds([215, 60])).toEqual({ min: 50, max: 230 });
    expect(temperatureBounds([])).toEqual({ min: 0, max: 100 });
  });
});
