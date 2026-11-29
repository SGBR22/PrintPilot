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
  let jogOpen = $state(false);
  let step = $state(10);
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
    void send({ command: 'jog', axis, distance_mm: step * direction });
  }
</script>

<div class="safety">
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

  <details class="jog" bind:open={jogOpen}>
    <summary>{t('printers.control_jog')}</summary>
    <div class="jog__body">
      <label class="jog__step">
        {t('printers.control_step')}
        <select bind:value={step} disabled={busy || !jogAllowed}>
          <option value={1}>1</option>
          <option value={10}>10</option>
          <option value={50}>50</option>
        </select>
      </label>
      {#each ['x', 'y', 'z'] as axis (axis)}
        <span class="jog__axis">
          <button type="button" class="chip" disabled={busy || !jogAllowed} onclick={() => jog(axis as Axis, -1)}>{axis.toUpperCase()} −</button>
          <button type="button" class="chip" disabled={busy || !jogAllowed} onclick={() => jog(axis as Axis, 1)}>{axis.toUpperCase()} +</button>
        </span>
      {/each}
      {#if !jogAllowed}<p class="hint">{t('printers.control_idle_required')}</p>{/if}
    </div>
  </details>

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
  .presets,
  .jog__body,
  .jog__axis {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    flex-wrap: wrap;
  }

  .ctl,
  .chip,
  select {
    border: 1px solid var(--pp-line-strong);
    background: transparent;
    color: var(--pp-ink);
    font-family: var(--pp-font-mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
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

  .jog summary {
    cursor: pointer;
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
  }

  .jog__body {
    padding-block-start: var(--pp-space-2);
  }

  .jog__step {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--pp-font-mono);
    font-size: 10px;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
  }

  .safety__warning,
  .hint {
    color: var(--pp-ink-muted);
    font-size: 11px;
  }

  .safety__warning {
    color: var(--pp-accent);
  }

  .error {
    color: var(--pp-accent);
    font-size: 12px;
  }
</style>
