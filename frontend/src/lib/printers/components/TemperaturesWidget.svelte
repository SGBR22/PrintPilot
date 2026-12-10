<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { Heater, PrinterCommand, PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { canControl, isPrinting, sensorLabel, temperature } from '../format';
  import { COOLDOWN_COMMANDS, heatCommands, MATERIAL_PRESETS, presetFor, type MaterialPreset } from '../presets';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  const telemetry = $derived(snapshot.telemetry);
  const limits = $derived(snapshot.capabilities.limits);
  const enabled = $derived(canControl(snapshot));

  let nozzleInput = $state('');
  let bedInput = $state('');
  let nozzleError = $state('');
  let bedError = $state('');
  let busy = $state<Heater | null>(null);
  let nozzleEl = $state<HTMLInputElement | null>(null);
  let bedEl = $state<HTMLInputElement | null>(null);

  // Значение в поле обновляется из отчёта, только пока пользователь его не правит.
  $effect(() => {
    if (nozzleEl && document.activeElement !== nozzleEl) {
      nozzleInput = telemetry.nozzle_target_celsius?.toString() ?? '';
    }
  });
  $effect(() => {
    if (bedEl && document.activeElement !== bedEl) {
      bedInput = telemetry.bed_target_celsius?.toString() ?? '';
    }
  });

  const circumference = 2 * Math.PI * 34;
  const needle = (actual: number | null, max: number) => {
    const fraction = actual === null ? 0 : Math.min(1, Math.max(0, actual / max));
    return (circumference * fraction).toFixed(1);
  };

  async function apply(heater: Heater, raw: string) {
    const max = heater === 'nozzle' ? limits.nozzle_max : limits.bed_max;
    const parsed = Number.parseFloat(raw.replace(',', '.'));
    const error = (message: string) => (heater === 'nozzle' ? (nozzleError = message) : (bedError = message));
    if (!Number.isFinite(parsed) || parsed < 0) {
      error(t('printers.temperature_invalid'));
      return;
    }
    if (parsed > max) {
      error(t('printers.temperature_range', { max }));
      return;
    }
    error('');
    busy = heater;
    try {
      await sendPrinterCommand(snapshot.printer.id, {
        command: 'set_temperature',
        heater,
        celsius: Math.round(parsed),
      });
    } catch (cause) {
      error(errorMessage(cause));
    } finally {
      busy = null;
    }
  }

  /** Пресеты — вне печати: смена температур посреди задания портит деталь. */
  const presetsEnabled = $derived(enabled && !isPrinting(snapshot));
  const amsPreset = $derived.by(() => {
    const tray = (snapshot.telemetry.ams?.units ?? [])
      .flatMap((unit) => unit.trays)
      .find((entry) => entry.active);
    return presetFor(tray?.material);
  });
  let presetError = $state('');

  async function runPreset(commands: readonly PrinterCommand[]) {
    presetError = '';
    busy = 'nozzle';
    try {
      for (const command of commands) await sendPrinterCommand(snapshot.printer.id, command);
    } catch (cause) {
      presetError = errorMessage(cause);
    } finally {
      busy = null;
    }
  }

  const heat = (preset: MaterialPreset) => runPreset(heatCommands(preset, limits));

  const extra = $derived(
    (telemetry.sensors ?? []).filter((sensor) => sensor.id !== 'nozzle' && sensor.id !== 'bed'),
  );
</script>

{#snippet dial(heater: Heater, label: string, actual: number | null, target: number | null, max: number, error: string)}
  <div class="dial">
    <span class="pp-label">{label}</span>
    <span class="dial__ring" class:is-heating={target !== null && target > 0}>
      <svg viewBox="0 0 84 84" aria-hidden="true">
        <circle class="dial__track" cx="42" cy="42" r="34" />
        {#if target !== null && target > 0}
          <circle
            class="dial__target"
            cx="42"
            cy="42"
            r="34"
            style="stroke-dasharray: 1.5 {circumference}; stroke-dashoffset: {-Number(needle(target, max))}"
          />
        {/if}
        <circle
          class="dial__value"
          cx="42"
          cy="42"
          r="34"
          style="stroke-dasharray: {needle(actual, max)} {circumference}"
        />
      </svg>
      <span class="dial__center">
        <span class="dial__actual">{actual === null ? '—' : Math.round(actual)}<small>°C</small></span>
        <span class="dial__goal">{target !== null && target > 0 ? `→ ${Math.round(target)}°` : t('printers.temperature_off')}</span>
      </span>
    </span>
    <form
      class="dial__set"
      onsubmit={(event) => {
        event.preventDefault();
        void apply(heater, heater === 'nozzle' ? nozzleInput : bedInput);
      }}
    >
      <span>{t('printers.temperature_goal')}</span>
      {#if heater === 'nozzle'}
        <input
          bind:this={nozzleEl}
          bind:value={nozzleInput}
          type="text"
          inputmode="decimal"
          disabled={busy !== null || !enabled}
          aria-label={t('printers.temperature_target', { heater: label })}
        />
      {:else}
        <input
          bind:this={bedEl}
          bind:value={bedInput}
          type="text"
          inputmode="decimal"
          disabled={busy !== null || !enabled}
          aria-label={t('printers.temperature_target', { heater: label })}
        />
      {/if}
      <button type="submit" disabled={busy !== null || !enabled} title={t('printers.control_apply')} aria-label={t('printers.control_apply')}>✓</button>
    </form>
    {#if error}<span class="dial__error" role="alert">{error}</span>{/if}
  </div>
{/snippet}

<div class="temps">
  <div class="dials">
    {@render dial('nozzle', t('printers.nozzle'), telemetry.nozzle_celsius, telemetry.nozzle_target_celsius, limits.nozzle_max, nozzleError)}
    {@render dial('bed', t('printers.bed'), telemetry.bed_celsius, telemetry.bed_target_celsius, limits.bed_max, bedError)}
  </div>

  <div class="presets" role="group" aria-label={t('printers.presets_title')}>
    {#if amsPreset}
      <button
        type="button"
        class="chip chip--ams"
        disabled={busy !== null || !presetsEnabled}
        title={t('printers.preset_ams_title', { material: amsPreset.material })}
        onclick={() => amsPreset && heat(amsPreset)}
      >AMS · {amsPreset.material}</button>
    {/if}
    {#each MATERIAL_PRESETS as preset (preset.material)}
      <button
        type="button"
        class="chip"
        disabled={busy !== null || !presetsEnabled}
        title={t('printers.preset_title', { material: preset.material, nozzle: Math.min(preset.nozzle, limits.nozzle_max), bed: Math.min(preset.bed, limits.bed_max) })}
        onclick={() => heat(preset)}
      >{preset.material}</button>
    {/each}
    <button
      type="button"
      class="chip chip--cool"
      disabled={busy !== null || !enabled}
      title={t('printers.preset_cooldown_title')}
      onclick={() => runPreset(COOLDOWN_COMMANDS)}
    >❄ {t('printers.preset_cooldown')}</button>
  </div>
  {#if presetError}<span class="dial__error" role="alert">{presetError}</span>{/if}

  {#if extra.length > 0}
    <ul class="extra">
      {#each extra as sensor (sensor.id)}
        <li>
          <span class="extra__name">{sensorLabel(sensor)}</span>
          <span class="extra__value">{temperature(sensor.actual)}</span>
          {#if sensor.target !== null}<span class="extra__target">→ {temperature(sensor.target)}</span>{/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .temps {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  /* Кольца растут вместе с виджетом: размер берётся от контейнера. */
  .dials {
    flex: 1 1 auto;
    min-height: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--pp-space-3);
    container-type: size;
  }

  .dial {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 0;
  }

  .dial__ring {
    position: relative;
    width: clamp(84px, min(44cqw, 62cqh), 200px);
    aspect-ratio: 1;
  }

  .dial__ring svg {
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }

  .dial__track,
  .dial__value,
  .dial__target {
    fill: none;
    stroke-width: 5;
  }

  .dial__track {
    stroke: var(--pp-line);
  }

  .dial__value {
    stroke: var(--pp-ink-muted);
    stroke-linecap: round;
    transition: stroke-dasharray var(--pp-motion-base) var(--pp-ease);
  }

  .is-heating .dial__value {
    stroke: var(--pp-accent);
  }

  .dial__target {
    stroke: var(--pp-ink);
    stroke-width: 9;
  }

  .dial__center {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 2px;
  }

  .dial__actual {
    font-family: var(--pp-font-display);
    font-size: clamp(20px, 11cqh, 36px);
    font-variant-numeric: tabular-nums;
    line-height: 1;
    color: var(--pp-ink);
  }

  .dial__actual small {
    font-size: 0.45em;
    margin-inline-start: 2px;
    color: var(--pp-ink-muted);
  }

  .dial__goal {
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .is-heating .dial__goal {
    color: var(--pp-accent);
  }

  .dial__set {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 2px 2px 8px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .dial__set input {
    width: 4ch;
    border: 0;
    background: transparent;
    color: var(--pp-ink);
    text-align: end;
    font: inherit;
    font-variant-numeric: tabular-nums;
  }

  .dial__set input:focus-visible {
    outline: none;
  }

  .dial__set:focus-within {
    border-color: var(--pp-accent);
  }

  .dial__set button {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
    font-size: 11px;
  }

  .dial__set button:disabled,
  .dial__set input:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .dial__error {
    color: var(--pp-danger);
    font-size: 11px;
    text-align: center;
  }

  /* Пресеты прогрева — строка «таблеток», переносится на узком виджете. */
  .presets {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .chip {
    padding: 3px 9px;
    border-radius: 999px;
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    font-family: var(--pp-font-data);
    font-size: 11px;
    transition: background var(--pp-motion-fast) var(--pp-ease);
  }

  .chip:hover:not(:disabled) {
    background: color-mix(in srgb, var(--pp-accent) 18%, var(--pp-surface-2));
  }

  .chip--ams {
    box-shadow: inset 0 0 0 1px var(--pp-accent);
  }

  .chip--cool {
    margin-inline-start: auto;
    color: var(--pp-data-3, #6fa8dc);
  }

  .chip:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* Дополнительные датчики — компактные плашки. */
  .extra {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding-block-start: var(--pp-space-2);
    border-top: 1px solid var(--pp-line);
  }

  .extra li {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    padding: 3px 10px;
    border-radius: 999px;
    background: var(--pp-surface-2);
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .extra__value {
    color: var(--pp-ink);
  }
</style>
