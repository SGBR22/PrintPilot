import { describe, expect, it } from 'vitest';

import type { Telemetry } from '$lib/api/printers';

import { sampleValues, seriesCatalog } from './series';

const BASE: Telemetry = {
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
  chamber_celsius: null,
  speed_percent: 100,
  part_fan_level: null,
  auxiliary_fan_level: null,
  chamber_fan_level: null,
  print_error: null,
  hms_codes: null,
  sensors: [
    { id: 'nozzle', actual: 215, target: 215 },
    { id: 'bed', actual: 60, target: null },
  ],
  fans: [
    { id: 'part', name: 'part', percent: 50, controllable: true },
    { id: 'heatbreak', name: 'heatbreak', percent: null, controllable: false },
  ],
  velocity_mm_s: 120,
  wifi_signal_dbm: -55,
  ams: { units: [{ index: 0, humidity: 12, temperature: 29, trays: [] }] },
};

describe('printer chart series', () => {
  it('строит каталог только из отданных полей', () => {
    const keys = seriesCatalog(BASE).map((series) => series.key);
    expect(keys).toContain('sensor:nozzle:actual');
    expect(keys).toContain('sensor:nozzle:target');
    expect(keys).toContain('sensor:bed:actual');
    expect(keys).not.toContain('sensor:bed:target');
    expect(keys).toContain('fan:part');
    expect(keys).not.toContain('fan:heatbreak');
    expect(keys).toContain('print:velocity');
    expect(keys).toContain('print:wifi');
    expect(keys).toContain('ams:0:humidity');
  });

  it('не выдумывает серии без телеметрии', () => {
    const empty = seriesCatalog({
      ...BASE,
      sensors: [],
      fans: [],
      nozzle_celsius: null,
      nozzle_target_celsius: null,
      bed_celsius: null,
      bed_target_celsius: null,
      progress_percent: null,
      current_layer: null,
      speed_percent: null,
      velocity_mm_s: null,
      wifi_signal_dbm: null,
      ams: null,
    });
    expect(empty).toEqual([]);
  });

  it('собирает значения по тем же ключам', () => {
    const values = sampleValues(BASE);
    expect(values['sensor:nozzle:actual']).toBe(215);
    expect(values['sensor:bed:target']).toBeNull();
    expect(values['fan:part']).toBe(50);
    expect(values['fan:heatbreak']).toBeNull();
    expect(values['print:progress']).toBeUndefined();
  });

  it('делает ключи безопасными для имён объектов Klipper', () => {
    const keys = seriesCatalog({
      ...BASE,
      sensors: [{ id: 'temperature_sensor CHAMBER', actual: 30, target: null }],
      fans: [{ id: 'fan_generic Aux', name: 'Aux', percent: 20, controllable: true }],
    }).map((series) => series.key);
    expect(keys).toContain('sensor:temperature_sensor-chamber:actual');
    expect(keys).toContain('fan:fan_generic-aux');
  });
});
