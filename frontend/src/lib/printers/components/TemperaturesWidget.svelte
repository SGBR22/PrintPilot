<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { Heater, PrinterCommand, PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { canControl, isPrinting, sensorLabel, temperature } from '../format';
  import { arcLength, celsiusAt, DIAL_STEP, keyStep, parseTarget, pointAt, sanitizeTarget } from '../dial';
  import { COOLDOWN_COMMANDS, heatCommands, MATERIAL_PRESETS, presetFor, type MaterialPreset } from '../presets';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  const telemetry = $derived(snapshot.telemetry);
  const limits = $derived(snapshot.capabilities.limits);
  const enabled = $derived(canControl(snapshot));

  let inputs = $state<Record<Heater, string>>({ nozzle: '', bed: '' });
  let errors = $state<Record<Heater, string>>({ nozzle: '', bed: '' });
  let fields = $state<Record<Heater, HTMLInputElement | null>>({ nozzle: null, bed: null });
  let busy = $state<Heater | null>(null);
  /** Цель, выбранная на кольце, но ещё не отправленная на принтер. */
  let draft = $state<{ heater: Heater; value: number } | null>(null);
  let dragging = $state(false);

  const targetOf = (heater: Heater) =>
    heater === 'nozzle' ? telemetry.nozzle_target_celsius : telemetry.bed_target_celsius;
  const maxOf = (heater: Heater) => (heater === 'nozzle' ? limits.nozzle_max : limits.bed_max);
  const shown = (target: number | null) => (target !== null && target > 0 ? String(Math.round(target)) : '');

  // Поле обновляется из отчёта, только пока пользователь его не правит.
  $effect(() => {
    for (const heater of ['nozzle', 'bed'] as const) {
      const target = targetOf(heater);
      if (fields[heater] && document.activeElement !== fields[heater]) inputs[heater] = shown(target);
    }
  });

  const RADIUS = 34;
  const circumference = 2 * Math.PI * RADIUS;

  async function send(heater: Heater, celsius: number) {
    errors[heater] = '';
    busy = heater;
    try {
      await sendPrinterCommand(snapshot.printer.id, { command: 'set_temperature', heater, celsius });
      inputs[heater] = celsius > 0 ? String(celsius) : '';
    } catch (cause) {
      errors[heater] = errorMessage(cause);
    } finally {
      busy = null;
      if (draft?.heater === heater) draft = null;
    }
  }

  function apply(heater: Heater) {
    const parsed = parseTarget(inputs[heater], maxOf(heater));
    if (!parsed.ok) {
      errors[heater] =
        parsed.reason === 'range'
          ? t('printers.temperature_range', { max: maxOf(heater) })
          : t('printers.temperature_invalid');
      return;
    }
    void send(heater, parsed.value);
  }

  /** Значение под курсором относительно центра кольца. */
  function valueAt(event: PointerEvent, heater: Heater): number {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return celsiusAt(
      event.clientX - (box.left + box.width / 2),
      event.clientY - (box.top + box.height / 2),
      maxOf(heater),
      event.shiftKey ? 1 : DIAL_STEP,
      draft?.heater === heater ? draft.value : null,
    );
  }

  function ringDown(event: PointerEvent, heater: Heater) {
    if (busy !== null || !enabled || event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    (event.currentTarget as HTMLElement).focus();
    dragging = true;
    draft = { heater, value: valueAt(event, heater) };
  }

  function ringMove(event: PointerEvent, heater: Heater) {
    if (dragging && draft?.heater === heater) draft = { heater, value: valueAt(event, heater) };
  }

  function ringUp(heater: Heater) {
    if (!dragging || draft?.heater !== heater) return;
    dragging = false;
    void send(heater, draft.value);
  }

  function ringKey(event: KeyboardEvent, heater: Heater) {
    if (busy !== null || !enabled) return;
    if (event.key === 'Escape') {
      dragging = false;
      draft = null;
      return;
    }
    if (event.key === 'Enter' && draft?.heater === heater) {
      event.preventDefault();
      void send(heater, draft.value);
      return;
    }
    const base = draft?.heater === heater ? draft.value : Math.round(targetOf(heater) ?? 0);
    const next = keyStep(event.key, base, maxOf(heater), event.shiftKey);
    if (next === null) return;
    event.preventDefault();
    draft = { heater, value: next };
  }

  function fieldKey(event: KeyboardEvent, heater: Heater) {
    if (event.key === 'Escape') {
      inputs[heater] = shown(targetOf(heater));
      errors[heater] = '';
      (event.currentTarget as HTMLInputElement).blur();
      return;
    }
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    const current = Number(inputs[heater] || '0');
    const next = keyStep(event.key, Number.isFinite(current) ? current : 0, maxOf(heater), event.shiftKey);
    if (next !== null) inputs[heater] = next > 0 ? String(next) : '';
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

{#snippet dial(heater: Heater, label: string, actual: number | null, target: number | null, max: number)}
  {@const pending = draft?.heater === heater ? draft.value : null}
  {@const goal = pending ?? (target !== null && target > 0 ? target : null)}
  {@const handle = pointAt(goal ?? 0, max, RADIUS)}
  <div class="dial">
    <span class="pp-label">{label}</span>
    <span
      class="dial__ring"
      class:is-heating={target !== null && target > 0}
      class:is-pending={pending !== null}
      class:is-dragging={dragging && pending !== null}
      class:is-locked={busy !== null || !enabled}
      role="slider"
      tabindex={enabled ? 0 : -1}
      aria-label={t('printers.temperature_target', { heater: label })}
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={Math.round(goal ?? 0)}
      aria-valuetext={goal === null ? t('printers.temperature_off') : `${Math.round(goal)} °C`}
      aria-disabled={busy !== null || !enabled}
      onpointerdown={(event) => ringDown(event, heater)}
      onpointermove={(event) => ringMove(event, heater)}
      onpointerup={() => ringUp(heater)}
      onpointercancel={() => (dragging = false)}
      onkeydown={(event) => ringKey(event, heater)}
      onblur={() => {
        if (!dragging && draft?.heater === heater) draft = null;
      }}
    >
      <svg viewBox="0 0 84 84" aria-hidden="true">
        <g transform="rotate(-90 42 42)">
          <circle class="dial__track" cx="42" cy="42" r={RADIUS} />
          {#if goal !== null}
            <circle
              class="dial__goalarc"
              cx="42"
              cy="42"
              r={RADIUS}
              style="stroke-dasharray: {arcLength(goal, max, circumference).toFixed(1)} {circumference.toFixed(1)}"
            />
          {/if}
          <circle
            class="dial__value"
            cx="42"
            cy="42"
            r={RADIUS}
            style="stroke-dasharray: {arcLength(actual, max, circumference).toFixed(1)} {circumference.toFixed(1)}"
          />
        </g>
        <circle class="dial__handle" cx={handle.x} cy={handle.y} r="4.2" />
      </svg>
      <span class="dial__center">
        {#if pending !== null}
          <span class="dial__actual dial__actual--pending">{pending}<small>°C</small></span>
          <span class="dial__goal">{pending === 0 ? t('printers.temperature_off') : t('printers.temperature_pending')}</span>
        {:else}
          <span class="dial__actual">{actual === null ? '—' : Math.round(actual)}<small>°C</small></span>
          <span class="dial__goal">{goal !== null ? `→ ${Math.round(goal)}°` : t('printers.temperature_off')}</span>
        {/if}
      </span>
    </span>
    <form
      class="dial__set"
      onsubmit={(event) => {
        event.preventDefault();
        apply(heater);
      }}
    >
      <span>{t('printers.temperature_goal')}</span>
      <input
        bind:this={fields[heater]}
        value={inputs[heater]}
        oninput={(event) => {
          const clean = sanitizeTarget(event.currentTarget.value);
          event.currentTarget.value = clean;
          inputs[heater] = clean;
          errors[heater] = '';
        }}
        onfocus={(event) => event.currentTarget.select()}
        onkeydown={(event) => fieldKey(event, heater)}
        type="text"
        inputmode="numeric"
        maxlength="3"
        placeholder={t('printers.temperature_off')}
        disabled={busy !== null || !enabled}
        aria-label={t('printers.temperature_target', { heater: label })}
      />
      <button type="submit" disabled={busy !== null || !enabled} title={t('printers.control_apply')} aria-label={t('printers.control_apply')}>✓</button>
      <button
        type="button"
        class="dial__off"
        disabled={busy !== null || !enabled || !(target !== null && target > 0)}
        title={t('printers.temperature_reset', { heater: label })}
        aria-label={t('printers.temperature_reset', { heater: label })}
        onclick={() => send(heater, 0)}
      >⏻</button>
    </form>
    {#if errors[heater]}<span class="dial__error" role="alert">{errors[heater]}</span>{/if}
  </div>
{/snippet}

<div class="temps">
  <div class="dials">
    {@render dial('nozzle', t('printers.nozzle'), telemetry.nozzle_celsius, telemetry.nozzle_target_celsius, limits.nozzle_max)}
    {@render dial('bed', t('printers.bed'), telemetry.bed_celsius, telemetry.bed_target_celsius, limits.bed_max)}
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

  .dial__ring {
    cursor: grab;
    touch-action: none;
    border-radius: 50%;
    outline: none;
  }

  .dial__ring:focus-visible {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--pp-accent) 55%, transparent);
  }

  .dial__ring.is-dragging {
    cursor: grabbing;
  }

  .dial__ring.is-locked {
    cursor: default;
  }

  .dial__ring svg {
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  .dial__track,
  .dial__value,
  .dial__goalarc {
    fill: none;
    stroke-width: 5;
  }

  .dial__track {
    stroke: var(--pp-line);
  }

  /* Цель — тонкая подложка под фактической температурой. */
  .dial__goalarc {
    stroke: color-mix(in srgb, var(--pp-accent) 28%, transparent);
    stroke-width: 7;
    stroke-linecap: round;
  }

  .is-pending .dial__goalarc {
    stroke: color-mix(in srgb, var(--pp-accent) 45%, transparent);
    stroke-dashoffset: 0;
  }

  .dial__value {
    stroke: var(--pp-ink-muted);
    stroke-linecap: round;
    transition: stroke-dasharray var(--pp-motion-base) var(--pp-ease);
  }

  .is-heating .dial__value {
    stroke: var(--pp-accent);
  }

  .dial__handle {
    fill: var(--pp-ink);
    stroke: var(--pp-surface-1, #1c1a18);
    stroke-width: 2;
    opacity: 0;
    transition:
      opacity var(--pp-motion-fast) var(--pp-ease),
      r var(--pp-motion-fast) var(--pp-ease);
  }

  .dial__ring:not(.is-locked):hover .dial__handle,
  .dial__ring:focus-visible .dial__handle,
  .is-heating .dial__handle,
  .is-pending .dial__handle {
    opacity: 1;
  }

  .is-pending .dial__handle {
    fill: var(--pp-accent);
  }

  .is-dragging .dial__handle {
    r: 5.5;
  }

  .dial__actual--pending {
    color: var(--pp-accent);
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

  .dial__set .dial__off {
    background: transparent;
    color: var(--pp-ink-muted);
    box-shadow: inset 0 0 0 1px var(--pp-line-strong);
  }

  .dial__set .dial__off:hover:not(:disabled) {
    color: var(--pp-danger, #e5484d);
    box-shadow: inset 0 0 0 1px currentColor;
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
