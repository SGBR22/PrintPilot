<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { Axis, PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { canControl, canJog, isPrinting } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  let busy = $state(false);
  let error = $state('');
  let confirming = $state(false);
  let speed = $state(100);
  let nozzle = $state(0);
  let bed = $state(0);
  let fan = $state(100);
  let step = $state(10);

  const connected = $derived(canControl(snapshot));
  const jogAllowed = $derived(canJog(snapshot));
  const printing = $derived(isPrinting(snapshot));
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
    void send({ command: 'jog', axis, distance_mm: step * direction });
  }
</script>

<div class="controls">
  <div class="controls__row">
    {#if printing}
      <button type="button" class="ctl" disabled={busy || !connected} onclick={() => send({ command: 'pause' })}>
        {t('printers.control_pause')}
      </button>
      <button type="button" class="ctl" disabled={busy || !connected} onclick={() => send({ command: 'resume' })}>
        {t('printers.control_resume')}
      </button>
    {:else}
      <button type="button" class="ctl" disabled={busy || !connected} onclick={() => send({ command: 'home' })}>
        {t('printers.control_home')}
      </button>
    {/if}
    {#if confirming}
      <button type="button" class="ctl is-danger" disabled={busy} onclick={() => { confirming = false; void send({ command: 'stop' }); }}>
        {t('printers.control_stop')}
      </button>
      <button type="button" class="ctl" onclick={() => (confirming = false)}>{t('printers.cancel')}</button>
    {:else}
      <button type="button" class="ctl is-danger" disabled={busy || !connected || !printing} onclick={() => (confirming = true)}>
        {t('printers.control_stop')}
      </button>
    {/if}
  </div>

  <div class="controls__group">
    <span class="pp-label">{t('printers.control_speed')}</span>
    <div class="controls__presets">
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

  <div class="controls__group">
    <span class="pp-label">{t('printers.control_temperatures')}</span>
    <div class="controls__temps">
      <label>
        {t('printers.nozzle')}
        <input type="number" min="0" max="300" bind:value={nozzle} disabled={busy || !connected} />
      </label>
      <button
        type="button"
        class="chip"
        disabled={busy || !connected}
        onclick={() => send({ command: 'set_temperature', heater: 'nozzle', celsius: nozzle })}
      >{t('printers.control_apply')}</button>
      <label>
        {t('printers.bed')}
        <input type="number" min="0" max="120" bind:value={bed} disabled={busy || !connected} />
      </label>
      <button
        type="button"
        class="chip"
        disabled={busy || !connected}
        onclick={() => send({ command: 'set_temperature', heater: 'bed', celsius: bed })}
      >{t('printers.control_apply')}</button>
    </div>
  </div>

  <div class="controls__group">
    <span class="pp-label">{t('printers.control_fan')}</span>
    <div class="controls__presets">
      <input type="range" min="0" max="100" step="10" bind:value={fan} disabled={busy || !connected} aria-label={t('printers.control_fan')} />
      <button type="button" class="chip" disabled={busy || !connected} onclick={() => send({ command: 'set_fan', percent: fan })}>
        {fan} %
      </button>
    </div>
  </div>

  <div class="controls__group">
    <span class="pp-label">{t('printers.control_jog')}</span>
    <div class="controls__jog">
      <label class="controls__step">
        {t('printers.control_step')}
        <select bind:value={step} disabled={busy || !jogAllowed}>
          <option value={1}>1</option>
          <option value={10}>10</option>
          <option value={50}>50</option>
        </select>
      </label>
      {#each ['x', 'y', 'z'] as axis (axis)}
        <span class="controls__axis">
          <button type="button" class="chip" disabled={busy || !jogAllowed} onclick={() => jog(axis as Axis, -1)}>{axis.toUpperCase()} −</button>
          <button type="button" class="chip" disabled={busy || !jogAllowed} onclick={() => jog(axis as Axis, 1)}>{axis.toUpperCase()} +</button>
        </span>
      {/each}
    </div>
    {#if !jogAllowed}
      <p class="controls__hint">{t('printers.control_idle_required')}</p>
    {/if}
  </div>

  {#if error}<p role="alert" class="controls__error">{error}</p>{/if}
  {#if !connected}<p class="controls__hint">{t(`printers.${snapshot.connection}`)}</p>{/if}
</div>

<style>
  .controls {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    font-size: var(--pp-text-small);
  }

  .controls__row,
  .controls__group,
  .controls__presets,
  .controls__temps,
  .controls__jog,
  .controls__axis {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    flex-wrap: wrap;
  }

  .controls__group {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
  }

  .ctl,
  .chip,
  select,
  input[type='number'] {
    border: 1px solid var(--pp-line-strong);
    background: transparent;
    color: var(--pp-ink);
    font-family: var(--pp-font-mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    padding: 4px 8px;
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

  .is-danger:hover:not(:disabled) {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  :disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .controls__temps label,
  .controls__step {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--pp-font-mono);
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--pp-ink-muted);
  }

  input[type='number'] {
    width: 64px;
    text-transform: none;
  }

  input[type='range'] {
    flex: 1;
    min-width: 80px;
    accent-color: var(--pp-accent);
  }

  .controls__hint {
    color: var(--pp-ink-muted);
    font-size: 11px;
  }

  .controls__error {
    color: var(--pp-accent);
    font-size: 12px;
  }
</style>
