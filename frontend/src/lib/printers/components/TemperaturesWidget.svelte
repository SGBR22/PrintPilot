<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { Heater, PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { canControl, sensorLabel, temperature } from '../format';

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

  const extra = $derived(
    (telemetry.sensors ?? []).filter((sensor) => sensor.id !== 'nozzle' && sensor.id !== 'bed'),
  );
</script>

<div class="temps">
  <div class="dials">
    <label class="dial">
      <span class="pp-label">{t('printers.nozzle')}</span>
      <span class="dial__ring">
        <svg viewBox="0 0 84 84" aria-hidden="true">
          <circle class="dial__track" cx="42" cy="42" r="34" />
          <circle
            class="dial__value"
            cx="42"
            cy="42"
            r="34"
            style="stroke-dasharray: {needle(telemetry.nozzle_celsius, limits.nozzle_max)} {circumference}"
          />
        </svg>
        <input
          bind:this={nozzleEl}
          bind:value={nozzleInput}
          type="text"
          inputmode="decimal"
          min="0"
          max={limits.nozzle_max}
          step="1"
          disabled={busy !== null || !enabled}
          aria-label={t('printers.temperature_target', { heater: t('printers.nozzle') })}
          onkeydown={(event) => {
            if (event.key === 'Enter') {
              event.preventDefault();
              void apply('nozzle', nozzleInput);
            }
          }}
        />
      </span>
      <span class="dial__actual">{temperature(telemetry.nozzle_celsius)}</span>
      <span class="dial__hint">{t('printers.temperature_enter')}</span>
      {#if nozzleError}<span class="dial__error" role="alert">{nozzleError}</span>{/if}
    </label>

    <label class="dial">
      <span class="pp-label">{t('printers.bed')}</span>
      <span class="dial__ring">
        <svg viewBox="0 0 84 84" aria-hidden="true">
          <circle class="dial__track" cx="42" cy="42" r="34" />
          <circle
            class="dial__value"
            cx="42"
            cy="42"
            r="34"
            style="stroke-dasharray: {needle(telemetry.bed_celsius, limits.bed_max)} {circumference}"
          />
        </svg>
        <input
          bind:this={bedEl}
          bind:value={bedInput}
          type="text"
          inputmode="decimal"
          min="0"
          max={limits.bed_max}
          step="1"
          disabled={busy !== null || !enabled}
          aria-label={t('printers.temperature_target', { heater: t('printers.bed') })}
          onkeydown={(event) => {
            if (event.key === 'Enter') {
              event.preventDefault();
              void apply('bed', bedInput);
            }
          }}
        />
      </span>
      <span class="dial__actual">{temperature(telemetry.bed_celsius)}</span>
      <span class="dial__hint">{t('printers.temperature_enter')}</span>
      {#if bedError}<span class="dial__error" role="alert">{bedError}</span>{/if}
    </label>
  </div>

  {#if extra.length > 0}
    <ul class="extra">
      {#each extra as sensor (sensor.id)}
        <li>
          <span>{sensorLabel(sensor)}</span>
          <span>{temperature(sensor.actual)}</span>
          <span class="extra__target">{sensor.target === null ? '' : `→ ${temperature(sensor.target)}`}</span>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .temps {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .dials {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
    gap: var(--pp-space-3);
  }

  .dial {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    cursor: default;
  }

  .dial__ring {
    position: relative;
    width: 108px;
    height: 108px;
  }

  .dial__ring svg {
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }

  .dial__track,
  .dial__value {
    fill: none;
    stroke-width: 5;
  }

  .dial__track {
    stroke: var(--pp-line);
  }

  .dial__value {
    stroke: var(--pp-accent);
    stroke-linecap: round;
    transition: stroke-dasharray var(--pp-motion-base) var(--pp-ease);
  }

  .dial input {
    position: absolute;
    inset: 24px;
    width: 60px;
    height: 60px;
    border: 0;
    background: transparent;
    color: var(--pp-ink);
    text-align: center;
    font-family: var(--pp-font-display);
    font-size: 22px;
    font-variant-numeric: tabular-nums;
    appearance: textfield;
    -moz-appearance: textfield;
  }

  .dial input::-webkit-outer-spin-button,
  .dial input::-webkit-inner-spin-button {
    appearance: none;
    margin: 0;
  }

  .dial input:focus-visible {
    outline: 1px solid var(--pp-accent);
    border-radius: 999px;
  }

  .dial__actual {
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .dial__hint {
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.1em;
    color: var(--pp-ink-muted);
  }

  .dial__error {
    color: var(--pp-danger);
    font-size: 11px;
    text-align: center;
  }

  .extra {
    display: grid;
    gap: 2px;
    border-top: 1px solid var(--pp-line);
    padding-block-start: var(--pp-space-2);
  }

  .extra li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    gap: var(--pp-space-2);
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .extra li span:first-child {
    color: var(--pp-ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
