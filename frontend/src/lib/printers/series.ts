/**
 * Каталог серий для графиков принтера.
 *
 * Ключ серии стабилен и хранится в настройках виджета. Значения берутся
 * только из отчёта принтера: если поля нет — серии нет, а не ноль.
 */

import type { AmsState, Telemetry } from '$lib/api/printers';
import { t } from '$lib/i18n';

import { fanLabel, sensorLabel } from './format';

/** Единица измерения серии: определяет отдельную шкалу графика. */
export type SeriesUnit = 'celsius' | 'percent' | 'mm_s' | 'dbm' | 'count';

/** Группа серий в селекторе. */
export type SeriesGroup = 'temperature' | 'fan' | 'print' | 'network' | 'ams';

export interface SeriesDescriptor {
  key: string;
  label: string;
  unit: SeriesUnit;
  group: SeriesGroup;
}

const finite = (value: number | null | undefined): number | null =>
  typeof value === 'number' && Number.isFinite(value) ? value : null;

/** Стабильный ключ серии: только строчные буквы, цифры и `_.-`. */
export function seriesToken(value: string): string {
  const token = value
    .toLowerCase()
    .replace(/[^a-z0-9_.-]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return token || 'sensor';
}

interface SensorLike {
  id: string;
  name?: string | null;
  actual: number | null;
  target: number | null;
}

function sensorsOf(telemetry: Telemetry): SensorLike[] {
  if (telemetry.sensors?.length) {
    return telemetry.sensors.map((sensor) => ({
      id: sensor.id,
      name: sensor.name,
      actual: finite(sensor.actual),
      target: finite(sensor.target),
    }));
  }
  const fallback: SensorLike[] = [
    {
      id: 'nozzle',
      actual: finite(telemetry.nozzle_celsius),
      target: finite(telemetry.nozzle_target_celsius),
    },
    {
      id: 'bed',
      actual: finite(telemetry.bed_celsius),
      target: finite(telemetry.bed_target_celsius),
    },
  ];
  if (finite(telemetry.chamber_celsius) !== null) {
    fallback.push({ id: 'chamber', actual: finite(telemetry.chamber_celsius), target: null });
  }
  return fallback;
}

function humidityOf(ams: AmsState | null | undefined): Array<{ index: number; value: number }> {
  if (!ams?.units?.length) return [];
  return ams.units
    .map((unit, index) => ({ index, value: finite(unit.humidity) }))
    .filter((item): item is { index: number; value: number } => item.value !== null);
}

/** Все серии, которые реально отдаёт принтер в этом снимке. */
export function seriesCatalog(telemetry: Telemetry): SeriesDescriptor[] {
  const series: SeriesDescriptor[] = [];
  for (const sensor of sensorsOf(telemetry)) {
    const token = seriesToken(sensor.id);
    if (sensor.actual !== null) {
      series.push({
        key: `sensor:${token}:actual`,
        label: sensorLabel({ id: sensor.id, name: sensor.name }),
        unit: 'celsius',
        group: 'temperature',
      });
    }
    if (sensor.target !== null) {
      series.push({
        key: `sensor:${token}:target`,
        label: `${sensorLabel({ id: sensor.id, name: sensor.name })} · ${t('printers.series.target')}`,
        unit: 'celsius',
        group: 'temperature',
      });
    }
  }
  for (const fan of telemetry.fans ?? []) {
    if (fan.percent === null) continue;
    series.push({
      key: `fan:${seriesToken(fan.id)}`,
      label: fanLabel({ id: fan.id, name: fan.name }),
      unit: 'percent',
      group: 'fan',
    });
  }
  if (finite(telemetry.progress_percent) !== null) {
    series.push({
      key: 'print:progress',
      label: t('printers.series.progress'),
      unit: 'percent',
      group: 'print',
    });
  }
  if (finite(telemetry.current_layer) !== null) {
    series.push({
      key: 'print:layer',
      label: t('printers.series.layer'),
      unit: 'count',
      group: 'print',
    });
  }
  if (finite(telemetry.speed_percent) !== null) {
    series.push({
      key: 'print:speed',
      label: t('printers.series.speed'),
      unit: 'percent',
      group: 'print',
    });
  }
  if (finite(telemetry.velocity_mm_s) !== null) {
    series.push({
      key: 'print:velocity',
      label: t('printers.series.velocity'),
      unit: 'mm_s',
      group: 'print',
    });
  }
  if (finite(telemetry.wifi_signal_dbm) !== null) {
    series.push({
      key: 'print:wifi',
      label: t('printers.series.wifi'),
      unit: 'dbm',
      group: 'network',
    });
  }
  for (const item of humidityOf(telemetry.ams)) {
    series.push({
      key: `ams:${item.index}:humidity`,
      label: t('printers.series.humidity', { unit: item.index + 1 }),
      unit: 'percent',
      group: 'ams',
    });
  }
  return series;
}

/** Значения всех серий одного замера. */
export function sampleValues(telemetry: Telemetry): Record<string, number | null> {
  const values: Record<string, number | null> = {};
  for (const sensor of sensorsOf(telemetry)) {
    const token = seriesToken(sensor.id);
    values[`sensor:${token}:actual`] = sensor.actual;
    values[`sensor:${token}:target`] = sensor.target;
  }
  for (const fan of telemetry.fans ?? []) {
    values[`fan:${seriesToken(fan.id)}`] = fan.percent;
  }
  values['print:progress'] = finite(telemetry.progress_percent);
  values['print:layer'] = finite(telemetry.current_layer);
  values['print:speed'] = finite(telemetry.speed_percent);
  values['print:velocity'] = finite(telemetry.velocity_mm_s);
  values['print:wifi'] = finite(telemetry.wifi_signal_dbm);
  for (const item of humidityOf(telemetry.ams)) {
    values[`ams:${item.index}:humidity`] = item.value;
  }
  return values;
}

/** Подпись единицы для оси и легенды. */
export function unitLabel(unit: SeriesUnit): string {
  switch (unit) {
    case 'celsius':
      return '°C';
    case 'percent':
      return '%';
    case 'mm_s':
      return t('printers.series.mm_s');
    case 'dbm':
      return 'dBm';
    case 'count':
      return t('printers.series.count');
  }
}

/** Групповые подписи селектора. */
export function groupLabel(group: SeriesGroup): string {
  return t(`printers.series.group.${group}`);
}
