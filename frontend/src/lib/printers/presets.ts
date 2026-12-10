import type { PrinterCommand, TemperatureLimits } from '$lib/api/printers';

/** Типовые температуры материала: сопло и стол, °C. */
export interface MaterialPreset {
  material: string;
  nozzle: number;
  bed: number;
}

/**
 * Пресеты прогрева. Значения — середина диапазонов из профилей Bambu Studio;
 * сопло и стол всё равно ограничиваются лимитами конкретного принтера.
 */
export const MATERIAL_PRESETS: readonly MaterialPreset[] = [
  { material: 'PLA', nozzle: 220, bed: 60 },
  { material: 'PETG', nozzle: 250, bed: 70 },
  { material: 'ABS', nozzle: 260, bed: 100 },
  { material: 'ASA', nozzle: 260, bed: 100 },
  { material: 'TPU', nozzle: 230, bed: 35 },
  { material: 'PA', nozzle: 280, bed: 100 },
  { material: 'PC', nozzle: 280, bed: 110 },
];

/** Пресет по названию материала из AMS или склада (`PLA Basic`, `PETG-CF`…). */
export function presetFor(material: string | null | undefined): MaterialPreset | null {
  const name = (material ?? '').trim().toUpperCase();
  if (!name) return null;
  // Сначала длинные названия, чтобы «PETG» не совпал с «PET…», а «PA» — с «PA-CF».
  const ordered = [...MATERIAL_PRESETS].sort((a, b) => b.material.length - a.material.length);
  return ordered.find((preset) => name === preset.material || name.startsWith(preset.material)) ?? null;
}

/** Команды прогрева под пресет в пределах лимитов принтера. */
export function heatCommands(preset: MaterialPreset, limits: TemperatureLimits): PrinterCommand[] {
  return [
    { command: 'set_temperature', heater: 'nozzle', celsius: Math.min(preset.nozzle, limits.nozzle_max) },
    { command: 'set_temperature', heater: 'bed', celsius: Math.min(preset.bed, limits.bed_max) },
  ];
}

/** Остывание: нагрев сопла и стола снимается. */
export const COOLDOWN_COMMANDS: readonly PrinterCommand[] = [
  { command: 'set_temperature', heater: 'nozzle', celsius: 0 },
  { command: 'set_temperature', heater: 'bed', celsius: 0 },
];

/** Температура сопла для смены материала в AMS (границы ядра 180–300 °C). */
export function amsChangeCelsius(material: string | null | undefined): number | undefined {
  const preset = presetFor(material);
  return preset ? Math.min(300, Math.max(180, preset.nozzle)) : undefined;
}
