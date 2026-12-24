<script lang="ts">
  /** Цель нагрева: уходит на принтер только по кнопке, а не от касания. */
  import { untrack } from 'svelte';

  import { sendPrinterCommand } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { Heater, PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';
  import { parseTarget, sanitizeTarget } from '$lib/printers/dial';
  import { temperature } from '$lib/printers/format';

  import { haptic } from './native';
  import Sheet from './Sheet.svelte';

  let { snapshot, heater, onclose }: { snapshot: PrinterSnapshot; heater: Heater; onclose: () => void } = $props();

  const nozzle = $derived(heater === 'nozzle');
  const max = $derived(nozzle ? snapshot.capabilities.limits.nozzle_max : snapshot.capabilities.limits.bed_max);
  const now = $derived(nozzle ? snapshot.telemetry.nozzle_celsius : snapshot.telemetry.bed_celsius);
  const target = $derived(nozzle ? snapshot.telemetry.nozzle_target_celsius : snapshot.telemetry.bed_target_celsius);

  let value = $state(untrack(() => String(Math.round(target ?? 0))));
  let busy = $state(false);
  let error = $state('');

  const step = (by: number) => {
    value = String(Math.min(max, Math.max(0, (Number(value) || 0) + by)));
    haptic();
  };

  async function apply(raw: string): Promise<void> {
    const parsed = parseTarget(raw, max);
    if (!parsed.ok) {
      error = parsed.reason === 'range' ? t('printers.temperature_range', { max }) : t('printers.temperature_invalid');
      return;
    }
    busy = true;
    try {
      await sendPrinterCommand(snapshot.printer.id, { command: 'set_temperature', heater, celsius: parsed.value });
      haptic('confirm');
      onclose();
    } catch (cause) {
      haptic('reject');
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }
</script>

<Sheet title={t(nozzle ? 'printers.nozzle' : 'printers.bed')} {onclose}>
  <p class="now">{t('m.heat.now', { value: temperature(now) })}</p>
  <div class="row">
    <button type="button" class="m-round" aria-label="−5" onclick={() => step(-5)}>−</button>
    <label><input class="big-number" inputmode="numeric" aria-label={t('m.heat.target')} {value} oninput={(event) => (value = event.currentTarget.value = sanitizeTarget(event.currentTarget.value))} />°C</label>
    <button type="button" class="m-round" aria-label="+5" onclick={() => step(5)}>+</button>
  </div>
  <input type="range" min="0" {max} step="5" value={Number(value) || 0} style:--fill="{((Number(value) || 0) / max) * 100}%" aria-label={t('m.heat.target')} oninput={(event) => (value = event.currentTarget.value)} />
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <button type="button" class="m-button is-main" disabled={busy} onclick={() => void apply(value)}>{t('m.heat.apply')}</button>
  <button type="button" class="m-button" disabled={busy} onclick={() => void apply('0')}>{t('m.heat.turn_off')}</button>
</Sheet>

<style>
  .now {
    color: var(--pp-ink-muted);
  }

  .row {
    display: grid;
    grid-template-columns: 56px 1fr 56px;
    align-items: center;
  }

  .row button {
    width: 56px;
    height: 56px;
    border: 1px solid var(--pp-line-strong);
    font-size: 26px;
  }

  label {
    display: flex;
    align-items: baseline;
    justify-content: center;
    color: var(--pp-ink-muted);
    font-size: 20px;
  }

  label input {
    width: 3.2ch;
    border: 0;
    background: none;
    color: var(--pp-ink);
    font: 500 56px var(--pp-font-data);
    text-align: right;
  }

  input[type='range'] {
    width: 100%;
    height: 48px;
  }

  .error {
    color: var(--pp-danger);
  }
</style>
