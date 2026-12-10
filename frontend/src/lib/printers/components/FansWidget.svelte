<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { canControl, fanLabel, percent } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  const fans = $derived(snapshot.telemetry.fans ?? []);
  const enabled = $derived(canControl(snapshot));
  let pending = $state<Record<string, number>>({});
  let busy = $state<string | null>(null);
  let error = $state('');

  const valueFor = (id: string, current: number | null) => pending[id] ?? current ?? 0;

  async function apply(fan: string, value: number) {
    delete pending[fan];
    if (!enabled) return;
    busy = fan;
    error = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, {
        command: 'set_fan_speed',
        fan,
        percent: Math.round(value),
      });
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = null;
    }
  }
</script>

{#if fans.length === 0}
  <p class="empty">{t('printers.fans_empty')}</p>
{:else}
  <ul class="fans">
    {#each fans as fan (fan.id)}
      <li class="fan" class:is-readonly={!fan.controllable}>
        <span class="fan__name">
          {fanLabel(fan)}
          {#if !fan.controllable}<span class="fan__auto">{t('printers.fans_auto')}</span>{/if}
        </span>
        {#if fan.controllable}
          <input
            type="range"
            min="0"
            max="100"
            step="5"
            value={valueFor(fan.id, fan.percent)}
            disabled={busy !== null || !enabled}
            aria-label={fanLabel(fan)}
            oninput={(event) => {
              pending[fan.id] = Number((event.currentTarget as HTMLInputElement).value);
            }}
            onchange={(event) => {
              if (fan.controllable) {
                void apply(fan.id, Number((event.currentTarget as HTMLInputElement).value));
              }
            }}
          />
          <span class="fan__value">{percent(fan.percent)}</span>
        {:else}
          <span class="fan__bar" aria-hidden="true">
            <span style="width: {fan.percent ?? 0}%"></span>
          </span>
          <span class="fan__value">{percent(fan.percent)}</span>
        {/if}
      </li>
    {/each}
  </ul>
{/if}
{#if error}<p role="alert" class="error">{error}</p>{/if}

<style>
  .fans {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    overflow: hidden;
  }

  .fan {
    display: grid;
    grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--pp-space-2);
    font-size: var(--pp-text-small);
  }

  .fan__name {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fan__auto {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    border: 1px solid var(--pp-line);
    padding: 1px 4px;
  }

  input[type='range'] {
    min-width: 60px;
    accent-color: var(--pp-accent);
  }

  .fan__bar {
    height: 3px;
    background: var(--pp-line);
  }

  .fan__bar span {
    display: block;
    height: 100%;
    background: var(--pp-ink-muted);
  }

  .fan__value {
    font-family: var(--pp-font-data);
    font-variant-numeric: tabular-nums;
    color: var(--pp-ink-muted);
    min-width: 3.2ch;
    text-align: end;
  }

  .empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .error {
    color: var(--pp-danger);
    font-size: 12px;
  }
</style>
