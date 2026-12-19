import { describe, expect, it } from 'vitest';

import type { PrinterCommand, PrinterSnapshot } from '$lib/api/printers';

import { widgetAvailable } from './format';
import { builtinMacros, coldPullCelsius, MacroCancelled, MacroTimeout, runMacro, type BuiltinMacro } from './macros';

function snap(over: { state?: string; nozzle?: number; bed?: number; active?: boolean } = {}): PrinterSnapshot {
  return {
    connection: 'connected',
    capabilities: { controls: true, jog: true, limits: { nozzle_max: 300, bed_max: 100 }, macros: [] },
    telemetry: {
      state: over.state ?? 'IDLE',
      nozzle_celsius: over.nozzle ?? 25,
      bed_celsius: over.bed ?? 25,
      fans: [{ id: 'part' }, { id: 'aux' }, { id: 'chamber' }],
      lights: [{ node: 'chamber_light' }],
      ams: { units: [{ trays: [{ material: 'PETG', active: over.active ?? true }] }] },
    },
  } as unknown as PrinterSnapshot;
}

const commands = (macro: BuiltinMacro) => macro.steps.flatMap((step) => (step.kind === 'command' ? step.commands : []));
const byId = (id: BuiltinMacro['id'], s = snap()) => builtinMacros(s).find((macro) => macro.id === id)!;

describe('builtin macros', () => {
  it('are hidden while printing or without control', () => {
    expect(builtinMacros(snap({ state: 'RUNNING' }))).toEqual([]);
    expect(builtinMacros({ ...snap(), connection: 'disconnected' } as PrinterSnapshot)).toEqual([]);
    expect(builtinMacros(snap()).map((macro) => macro.id)).toEqual([
      'chamber_preheat',
      'cold_pull',
      'cooldown',
      'filament_change',
      'maintenance',
    ]);
  });

  it('preheats the chamber: bed at max, chamber fans off, light on', () => {
    expect(commands(byId('chamber_preheat'))).toEqual<PrinterCommand[]>([
      { command: 'set_temperature', heater: 'bed', celsius: 100 },
      { command: 'set_fan_speed', fan: 'chamber', percent: 0 },
      { command: 'set_fan_speed', fan: 'aux', percent: 0 },
      { command: 'set_light', node: 'chamber_light', on: true },
    ]);
  });

  it('cold pull heats for the active material and cools to the pull temperature', () => {
    const macro = byId('cold_pull');
    expect(commands(macro)[0]).toEqual({ command: 'set_temperature', heater: 'nozzle', celsius: 250 });
    expect(coldPullCelsius({ material: 'PETG', nozzle: 250, bed: 70 })).toBe(120);
    expect(coldPullCelsius({ material: 'PLA', nozzle: 220, bed: 60 })).toBe(90);
    expect(macro.onCancel).toContainEqual({ command: 'set_temperature', heater: 'nozzle', celsius: 0 });
  });

  it('cooldown switches heaters off and fans on, then off', () => {
    expect(commands(byId('cooldown'))).toEqual<PrinterCommand[]>([
      { command: 'set_temperature', heater: 'nozzle', celsius: 0 },
      { command: 'set_temperature', heater: 'bed', celsius: 0 },
      { command: 'set_fan_speed', fan: 'part', percent: 100 },
      { command: 'set_fan_speed', fan: 'aux', percent: 100 },
      { command: 'set_fan_speed', fan: 'part', percent: 0 },
      { command: 'set_fan_speed', fan: 'aux', percent: 0 },
    ]);
  });

  it('filament change needs a loaded tray', () => {
    expect(builtinMacros(snap({ active: false })).some((macro) => macro.id === 'filament_change')).toBe(false);
  });
});

describe('runMacro', () => {
  const hooks = (current: () => PrinterSnapshot, sent: PrinterCommand[], signal = new AbortController().signal) => ({
    send: async (command: PrinterCommand) => void sent.push(command),
    snapshot: current,
    confirm: async () => undefined,
    onStep: () => undefined,
    signal,
    pollMs: 1,
  });

  it('waits for telemetry before going on', async () => {
    let bed = 90;
    const sent: PrinterCommand[] = [];
    const run = runMacro(byId('cooldown', snap({ bed })), hooks(() => snap({ bed: (bed -= 10) }), sent));
    await run;
    expect(sent.at(-1)).toEqual({ command: 'set_fan_speed', fan: 'aux', percent: 0 });
  });

  it('sends the cleanup commands on cancel', async () => {
    const controller = new AbortController();
    const sent: PrinterCommand[] = [];
    const run = runMacro(byId('cold_pull'), { ...hooks(() => snap(), sent, controller.signal) });
    setTimeout(() => controller.abort(), 5);
    await expect(run).rejects.toBeInstanceOf(MacroCancelled);
    expect(sent).toContainEqual({ command: 'set_temperature', heater: 'nozzle', celsius: 0 });
    expect(sent.at(-1)).toEqual({ command: 'set_fan_speed', fan: 'part', percent: 0 });
  });

  it('times out instead of waiting forever', async () => {
    const macro = byId('chamber_preheat');
    const wait = macro.steps.find((step) => step.kind === 'wait')!;
    if (wait.kind === 'wait') wait.timeoutMs = 5;
    const sent: PrinterCommand[] = [];
    await expect(runMacro(macro, hooks(() => snap(), sent))).rejects.toBeInstanceOf(MacroTimeout);
    expect(sent.at(-1)).toEqual({ command: 'set_temperature', heater: 'bed', celsius: 0 });
  });
});

describe('macros widget availability', () => {
  it('is offered for a printer with controls but no firmware macros (Bambu)', () => {
    expect(widgetAvailable('macros', snap())).toBe(true);
  });
});
