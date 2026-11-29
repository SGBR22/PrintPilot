<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import { inkFor, percent } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();
  const ams = $derived(snapshot.telemetry.ams);
</script>

{#if ams && ams.units.length > 0}
  <div class="ams">
    {#each ams.units as unit (unit.index)}
      <section class="ams__unit">
        <header>
          <span class="pp-label">AMS {unit.index + 1}</span>
          <span class="ams__meta">
            {t('printers.ams_humidity')} {unit.humidity === null ? '—' : `${unit.humidity} %`}
            · {t('printers.ams_temp')} {unit.temperature === null ? '—' : `${unit.temperature.toFixed(1)} °C`}
          </span>
        </header>
        <ul class="ams__trays">
          {#each unit.trays as tray (`${unit.index}-${tray.slot}`)}
            <li class="ams__tray" class:is-active={tray.active}>
              <span
                class="ams__swatch"
                style="background: {tray.color ?? 'var(--pp-line)'}; color: {inkFor(tray.color)}"
              >{tray.slot}</span>
              <span class="ams__material">{tray.material ?? '—'}</span>
              <span class="ams__remain">
                {tray.remaining_percent === null ? '—' : percent(tray.remaining_percent)}
              </span>
              {#if tray.active}<span class="ams__active">{t('printers.ams_active')}</span>{/if}
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
{:else}
  <p class="ams__empty">{t('printers.ams_empty')}</p>
{/if}

<style>
  .ams {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    height: 100%;
    overflow: auto;
  }

  .ams__unit header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-2);
    flex-wrap: wrap;
    margin-block-end: 4px;
  }

  .ams__meta {
    font-family: var(--pp-font-mono);
    font-size: 10px;
    color: var(--pp-ink-muted);
    letter-spacing: 0.04em;
  }

  .ams__trays {
    display: grid;
    gap: 2px;
  }

  .ams__tray {
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--pp-space-2);
    padding: 3px 0;
    border-bottom: 1px solid var(--pp-line);
    font-size: var(--pp-text-small);
  }

  .ams__tray.is-active {
    color: var(--pp-ink);
  }

  .ams__swatch {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1px solid var(--pp-line-strong);
    font-family: var(--pp-font-mono);
    font-size: 9px;
  }

  .ams__material {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-family: var(--pp-font-mono);
  }

  .ams__remain {
    font-family: var(--pp-font-mono);
    font-variant-numeric: tabular-nums;
    color: var(--pp-ink-muted);
  }

  .ams__active {
    font-family: var(--pp-font-mono);
    font-size: 9px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--pp-accent-ink);
    background: var(--pp-accent);
    padding: 1px 4px;
  }

  .ams__empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }
</style>
