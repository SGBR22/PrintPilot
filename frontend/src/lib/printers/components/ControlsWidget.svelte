<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { Axis, PrinterSnapshot, PrinterWidgetSettings } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { JOG_STEPS_MM } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import { untrack } from 'svelte';

  import { canControl, canJog, isPrinting } from '../format';
  import BedSlider from './BedSlider.svelte';
  import JogJoystick from './JogJoystick.svelte';

  let {
    snapshot,
    settings = {},
    onSettings,
  }: {
    snapshot: PrinterSnapshot;
    settings?: PrinterWidgetSettings;
    onSettings?: (settings: PrinterWidgetSettings) => void;
  } = $props();

  let busy = $state(false);
  let error = $state('');
  let confirming = $state(false);
  let step = $state(untrack(() => settings.jog_step ?? 10));
  let speed = $state(100);

  const connected = $derived(canControl(snapshot));
  const jogAllowed = $derived(canJog(snapshot));
  const printing = $derived(isPrinting(snapshot));
  const paused = $derived((snapshot.telemetry.state ?? '').toUpperCase() === 'PAUSE');
  const speedPresets = [50, 100, 150, 200];

  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      await action();
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }

  const send = (command: Parameters<typeof sendPrinterCommand>[1]) =>
    run(() => sendPrinterCommand(snapshot.printer.id, command));

  function jog(axis: Axis, direction: -1 | 1) {
    if (!jogAllowed) return;
    void send({ command: 'jog', axis, distance_mm: step * direction });
  }

  function changeStep(event: Event): void {
    const value = Number((event.currentTarget as HTMLSelectElement).value);
    if (!JOG_STEPS_MM.includes(value)) return;
    step = value;
    onSettings?.({ ...settings, jog_step: value });
  }
</script>

<div class="safety">
  <div class="safety__top">
    <span class="pp-label">{t('printers.control_step')}</span>
    <select value={step} disabled={busy || !jogAllowed} aria-label={t('printers.control_step')} onchange={changeStep}>
      {#each JOG_STEPS_MM as value (value)}
        <option value={value}>{value} {t('printers.jog.mm')}</option>
      {/each}
    </select>
  </div>

  <div class="safety__row">
    {#if printing}
      {#if paused}
        <button type="button" class="ctl" disabled={busy || !connected} onclick={() => send({ command: 'resume' })}>
          {t('printers.control_resume')}
        </button>
      {:else}
        <button type="button" class="ctl" disabled={busy || !connected} onclick={() => send({ command: 'pause' })}>
          {t('printers.control_pause')}
        </button>
      {/if}
    {:else}
      <button type="button" class="ctl" disabled={busy || !connected} onclick={() => send({ command: 'home' })}>
        {t('printers.control_home')}
      </button>
    {/if}
    {#if confirming}
      <button
        type="button"
        class="ctl is-emergency"
        disabled={busy}
        onclick={() => { confirming = false; void send({ command: 'emergency_stop' }); }}
      >
        {t('printers.control_emergency_confirm')}
      </button>
      <button type="button" class="ctl" onclick={() => (confirming = false)}>{t('printers.cancel')}</button>
    {:else}
      <button
        type="button"
        class="ctl is-emergency"
        disabled={busy || !connected}
        onclick={() => (confirming = true)}
      >
        {t('printers.control_emergency')}
      </button>
    {/if}
  </div>
  {#if confirming}
    <p class="safety__warning">{t('printers.control_emergency_hint')}</p>
  {/if}

  <JogJoystick
    {step}
    disabled={busy || !jogAllowed}
    onjog={(axis, delta) => jog(axis as Axis, delta)}
    onhome={() => void send({ command: 'home' })}
  />

  <BedSlider {step} disabled={busy || !jogAllowed} onjog={(delta) => jog('z', delta)} />

  {#if !jogAllowed}<p class="hint">{t('printers.control_idle_required')}</p>{/if}

  <div class="safety__speed">
    <span class="pp-label">{t('printers.control_speed')}</span>
    <div class="presets">
      {#each speedPresets as preset (preset)}
        <button
          type="button"
          class="chip"
          class:is-active={speed === preset}
          disabled={busy || !connected}
          onclick={() => { speed = preset; void send({ command: 'set_speed', percent: preset }); }}
        >{preset} %</button>
      {/each}
    </div>
  </div>

  {#if error}<p role="alert" class="error">{error}</p>{/if}
  {#if !connected}<p class="hint">{t(`printers.${snapshot.connection}`)}</p>{/if}
</div>

<style>
  .safety {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    font-size: var(--pp-text-small);
    height: 100%;
  }

  .safety__row,
  .presets {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    flex-wrap: wrap;
  }

  .safety__top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-2);
  }

  .safety__top > span {
    white-space: nowrap;
  }

  .safety__top select {
    padding: 3px 6px;
    font-size: 11px;
  }

  .ctl,
  .chip,
  select {
    border: 1px solid var(--pp-line-strong);
    background: transparent;
    color: var(--pp-ink);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    padding: 5px 10px;
    border-radius: var(--pp-radius-sm);
    transition: border-color var(--pp-transition), color var(--pp-transition), background var(--pp-transition);
  }

  .chip {
    min-width: 52px;
  }

  .ctl:hover:not(:disabled),
  .chip:hover:not(:disabled) {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .chip.is-active {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .is-emergency {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .is-emergency:hover:not(:disabled) {
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  :disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .safety__speed {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .safety__warning,
  .hint {
    color: var(--pp-ink-muted);
    font-size: 11px;
  }

  .safety__warning {
    color: var(--pp-danger);
  }

  .error {
    color: var(--pp-danger);
    font-size: 12px;
  }
</style>
