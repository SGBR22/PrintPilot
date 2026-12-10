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

/** Пресеты пользователя, а если их нет — стандартные. */
export function effectivePresets(custom: readonly MaterialPreset[] | null | undefined): readonly MaterialPreset[] {
  return custom && custom.length > 0 ? custom : MATERIAL_PRESETS;
}

/** Пресет по названию материала из AMS или склада (`PLA Basic`, `PETG-CF`…). */
export function presetFor(
  material: string | null | undefined,
  presets: readonly MaterialPreset[] = MATERIAL_PRESETS,
): MaterialPreset | null {
  const name = (material ?? '').trim().toUpperCase();
  if (!name) return null;
  // Сначала длинные названия, чтобы «PETG» не совпал с «PET…», а «PA» — с «PA-CF».
  const ordered = [...presets].sort((a, b) => b.material.length - a.material.length);
  return (
    ordered.find((preset) => {
      const key = preset.material.trim().toUpperCase();
      return name === key || name.startsWith(key);
    }) ?? null
  );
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

/** Ограничения редактора; совпадают с проверкой в ядре. */
export const PRESET_LIMITS = { max: 16, material: 16, nozzle: 350, bed: 130 } as const;

/** Ошибка строки редактора или `null`, если строка корректна. */
export function presetError(preset: { material: string; nozzle: number; bed: number }): 'material' | 'nozzle' | 'bed' | null {
  const name = preset.material.trim();
  if (name.length === 0 || name.length > PRESET_LIMITS.material) return 'material';
  if (!Number.isInteger(preset.nozzle) || preset.nozzle < 0 || preset.nozzle > PRESET_LIMITS.nozzle) return 'nozzle';
  if (!Number.isInteger(preset.bed) || preset.bed < 0 || preset.bed > PRESET_LIMITS.bed) return 'bed';
  return null;
}
