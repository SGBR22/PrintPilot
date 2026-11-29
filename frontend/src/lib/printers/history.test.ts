import { describe, expect, it } from 'vitest';

import type { Telemetry } from '$lib/api/printers';

import {
  appendSample,
  downsample,
  HISTORY_WINDOW_MS,
  sample,
  seriesPath,
  seriesValues,
} from './history';

function point(at: number, nozzle = 200, progress = 10) {
  return {
    at,
    nozzle,
    nozzleTarget: 210,
    bed: 60,
    bedTarget: 60,
    chamber: 30,
    progress,
    speed: 100,
  };
}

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
  ams: null,
};

describe('printer history', () => {
  it('строит замер из телеметрии', () => {
    expect(sample(TELEMETRY, 1000)).toMatchObject({
      at: 1000,
      nozzle: 215,
      bed: 60,
      chamber: 31,
      progress: 42,
      speed: 100,
    });
  });

  it('обновляет последний замер, если интервал не прошёл', () => {
    const points = appendSample([], point(0), 5000);
    const updated = appendSample(points, point(2000, 201), 5000);
    expect(updated).toHaveLength(1);
    expect(updated[0]?.nozzle).toBe(201);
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
    expect(seriesPath([], 'nozzle', 100, 40)).toBe('');
    expect(seriesPath([point(0)], 'nozzle', 100, 40)).toBe('');
    const path = seriesPath([point(0, 200), point(5000, 210)], 'nozzle', 100, 40, {
      min: 200,
      max: 210,
    });
    expect(path.startsWith('M0.0 40.0')).toBe(true);
    expect(path).toContain('L100.0 0.0');
    expect(seriesValues([point(0, 200), point(1, 210)], 'nozzle')).toEqual([200, 210]);
  });
});
