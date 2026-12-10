/**
 * Встроенные сценарии (макросы) для принтеров без макросов в прошивке.
 *
 * Сценарий собирается только из уже разрешённых команд ядра: произвольный
 * G-code не отправляется. Шаг — команда, ожидание условия по телеметрии или
 * подсказка, которую пользователь подтверждает кнопкой «Далее».
 */

import type { PrinterCommand, PrinterSnapshot } from '$lib/api/printers';
import type { TranslationKey } from '$lib/i18n';

import { canControl, isPrinting } from './format';
import { MATERIAL_PRESETS, presetFor, type MaterialPreset } from './presets';

export type MacroStep =
  | { kind: 'command'; label: TranslationKey; commands: PrinterCommand[] }
  | {
      kind: 'wait';
      label: TranslationKey;
      /** Текущее и целевое значение, °C — для строки прогресса. */
      progress: (snapshot: PrinterSnapshot) => { value: number | null; target: number };
      done: (snapshot: PrinterSnapshot) => boolean;
      timeoutMs: number;
    }
  | { kind: 'prompt'; label: TranslationKey };

export interface BuiltinMacro {
  id: 'chamber_preheat' | 'cold_pull' | 'cooldown' | 'filament_change' | 'maintenance';
  steps: MacroStep[];
  /** Команды, которые возвращают принтер в безопасное состояние при отмене. */
  onCancel: PrinterCommand[];
}

const MINUTE = 60_000;
/** Стол считается остывшим, когда его можно трогать рукой. */
export const COOL_BED_CELSIUS = 40;

const nozzle = (snapshot: PrinterSnapshot) => snapshot.telemetry.nozzle_celsius ?? null;
const bed = (snapshot: PrinterSnapshot) => snapshot.telemetry.bed_celsius ?? null;
const hasFan = (snapshot: PrinterSnapshot, id: string) => (snapshot.telemetry.fans ?? []).some((fan) => fan.id === id);
const activeTray = (snapshot: PrinterSnapshot) =>
  (snapshot.telemetry.ams?.units ?? []).flatMap((unit) => unit.trays).find((tray) => tray.active) ?? null;

/** Температура, при которой филамент вытягивают при холодной протяжке. */
export function coldPullCelsius(preset: MaterialPreset): number {
  return Math.max(90, preset.nozzle - 130);
}

function fanCommands(snapshot: PrinterSnapshot, ids: readonly string[], percent: number): PrinterCommand[] {
  return ids.filter((id) => hasFan(snapshot, id)).map((id) => ({ command: 'set_fan_speed', fan: id, percent }));
}

/** Один шаг на все вентиляторы; пустой список, если таких вентиляторов нет. */
function fanSteps(snapshot: PrinterSnapshot, ids: readonly string[], percent: number): MacroStep[] {
  const commands = fanCommands(snapshot, ids, percent);
  if (commands.length === 0) return [];
  return [{ kind: 'command', label: percent > 0 ? 'macro.step.fan_on' : 'macro.step.fan_off', commands }];
}

/** Сценарии, доступные для принтера сейчас; пустой список — управление недоступно. */
export function builtinMacros(
  snapshot: PrinterSnapshot,
  presets: readonly MaterialPreset[] = MATERIAL_PRESETS,
): BuiltinMacro[] {
  if (!canControl(snapshot) || isPrinting(snapshot)) return [];
  const limits = snapshot.capabilities.limits;
  const preset = presetFor(activeTray(snapshot)?.material, presets) ?? presets[0] ?? MATERIAL_PRESETS[0]!;
  const pullNozzle = Math.min(preset.nozzle, limits.nozzle_max);
  const pullAt = coldPullCelsius(preset);
  const bedMax = limits.bed_max;
  const light = (snapshot.telemetry.lights ?? [])[0]?.node;
  const macros: BuiltinMacro[] = [];

  macros.push({
    id: 'chamber_preheat',
    steps: [
      {
        kind: 'command',
        label: 'macro.step.bed_max',
        commands: [{ command: 'set_temperature', heater: 'bed', celsius: bedMax }],
      },
      ...fanSteps(snapshot, ['chamber', 'aux'], 0),
      ...(light
        ? [
            {
              kind: 'command',
              label: 'macro.step.light_on',
              commands: [{ command: 'set_light', node: light, on: true }],
            } satisfies MacroStep,
          ]
        : []),
      {
        kind: 'wait',
        label: 'macro.step.wait_bed',
        progress: (s) => ({ value: bed(s), target: bedMax }),
        done: (s) => (bed(s) ?? 0) >= bedMax - 2,
        timeoutMs: 20 * MINUTE,
      },
    ],
    onCancel: [{ command: 'set_temperature', heater: 'bed', celsius: 0 }],
  });

  macros.push({
    id: 'cold_pull',
    steps: [
      {
        kind: 'command',
        label: 'macro.step.nozzle_heat',
        commands: [{ command: 'set_temperature', heater: 'nozzle', celsius: pullNozzle }],
      },
      {
        kind: 'wait',
        label: 'macro.step.wait_nozzle_hot',
        progress: (s) => ({ value: nozzle(s), target: pullNozzle }),
        done: (s) => (nozzle(s) ?? 0) >= pullNozzle - 3,
        timeoutMs: 10 * MINUTE,
      },
      { kind: 'prompt', label: 'macro.prompt.push_filament' },
      {
        kind: 'command',
        label: 'macro.step.nozzle_off',
        commands: [{ command: 'set_temperature', heater: 'nozzle', celsius: 0 }],
      },
      ...fanSteps(snapshot, ['part'], 100),
      {
        kind: 'wait',
        label: 'macro.step.wait_nozzle_cold',
        progress: (s) => ({ value: nozzle(s), target: pullAt }),
        done: (s) => (nozzle(s) ?? Number.POSITIVE_INFINITY) <= pullAt,
        timeoutMs: 15 * MINUTE,
      },
      ...fanSteps(snapshot, ['part'], 0),
      { kind: 'prompt', label: 'macro.prompt.pull_filament' },
    ],
    onCancel: [
      { command: 'set_temperature', heater: 'nozzle', celsius: 0 },
      ...fanCommands(snapshot, ['part'], 0),
    ],
  });

  macros.push({
    id: 'cooldown',
    steps: [
      {
        kind: 'command',
        label: 'macro.step.nozzle_off',
        commands: [{ command: 'set_temperature', heater: 'nozzle', celsius: 0 }],
      },
      {
        kind: 'command',
        label: 'macro.step.bed_off',
        commands: [{ command: 'set_temperature', heater: 'bed', celsius: 0 }],
      },
      ...fanSteps(snapshot, ['part', 'aux'], 100),
      {
        kind: 'wait',
        label: 'macro.step.wait_bed_cold',
        progress: (s) => ({ value: bed(s), target: COOL_BED_CELSIUS }),
        done: (s) => (bed(s) ?? Number.POSITIVE_INFINITY) <= COOL_BED_CELSIUS,
        timeoutMs: 40 * MINUTE,
      },
      ...fanSteps(snapshot, ['part', 'aux'], 0),
    ],
    onCancel: fanCommands(snapshot, ['part', 'aux'], 0),
  });

  if (activeTray(snapshot)) {
    macros.push({
      id: 'filament_change',
      steps: [
        { kind: 'command', label: 'macro.step.ams_unload', commands: [{ command: 'ams_unload' }] },
        {
          kind: 'wait',
          label: 'macro.step.wait_unload',
          progress: () => ({ value: null, target: 0 }),
          done: (s) => activeTray(s) === null,
          timeoutMs: 5 * MINUTE,
        },
        { kind: 'prompt', label: 'macro.prompt.pick_tray' },
      ],
      onCancel: [],
    });
  }

  if (snapshot.capabilities.jog) {
    macros.push({
      id: 'maintenance',
      steps: [
        { kind: 'command', label: 'macro.step.home', commands: [{ command: 'home' }] },
        { kind: 'prompt', label: 'macro.prompt.wait_home' },
        { kind: 'command', label: 'macro.step.motors_off', commands: [{ command: 'motors_off' }] },
      ],
      onCancel: [],
    });
  }
  return macros;
}

export interface MacroRunHooks {
  send: (command: PrinterCommand) => Promise<unknown>;
  /** Свежий снимок принтера: телеметрия меняется, пока сценарий идёт. */
  snapshot: () => PrinterSnapshot;
  /** Ждёт, пока пользователь нажмёт «Далее». */
  confirm: () => Promise<void>;
  onStep: (index: number) => void;
  signal: AbortSignal;
  /** Шаг опроса телеметрии; меньше — в тестах. */
  pollMs?: number;
}

export class MacroTimeout extends Error {}
export class MacroCancelled extends Error {}

function abortable<T>(promise: Promise<T>, signal: AbortSignal): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    if (signal.aborted) return reject(new MacroCancelled());
    signal.addEventListener('abort', () => reject(new MacroCancelled()), { once: true });
    promise.then(resolve, reject);
  });
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * Выполняет шаги по порядку. При отмене, тайм-ауте или ошибке отправляет
 * `onCancel`, чтобы не оставить нагреватель или обдув включённым.
 */
export async function runMacro(macro: BuiltinMacro, hooks: MacroRunHooks): Promise<void> {
  const poll = hooks.pollMs ?? 500;
  try {
    for (const [index, step] of macro.steps.entries()) {
      if (hooks.signal.aborted) throw new MacroCancelled();
      hooks.onStep(index);
      if (step.kind === 'command') {
        for (const command of step.commands) await hooks.send(command);
      } else if (step.kind === 'prompt') {
        await abortable(hooks.confirm(), hooks.signal);
      } else {
        const deadline = Date.now() + step.timeoutMs;
        while (!step.done(hooks.snapshot())) {
          if (Date.now() > deadline) throw new MacroTimeout();
          await abortable(sleep(poll), hooks.signal);
        }
      }
    }
  } catch (cause) {
    for (const command of macro.onCancel) {
      // Аварийная очистка: ошибка одной команды не отменяет остальные.
      await hooks.send(command).catch(() => undefined);
    }
    throw cause;
  }
}
