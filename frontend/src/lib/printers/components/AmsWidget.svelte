<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import { inkFor, percent } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();
  const ams = $derived(snapshot.telemetry.ams);

  const RADIUS = 30;
  const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

  function ringColor(color: string | null): string {
    return color && /^#[0-9a-f]{6}$/i.test(color) ? color : 'var(--pp-line-strong)';
  }

  function dash(value: number | null): string {
    if (value === null) return '0';
    return ((Math.max(0, Math.min(100, value)) / 100) * CIRCUMFERENCE).toFixed(1);
  }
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
              <span class="ams__ring" style="--tray-color: {ringColor(tray.color)}">
                <svg viewBox="0 0 76 76" aria-hidden="true">
                  <circle class="ams__track" cx="38" cy="38" r={RADIUS} />
                  {#if tray.remaining_percent !== null}
                    <circle
                      class="ams__fill"
                      cx="38"
                      cy="38"
                      r={RADIUS}
                      stroke-dasharray="{dash(tray.remaining_percent)} {CIRCUMFERENCE}"
                    />
                  {/if}
                </svg>
                <span
                  class="ams__slot"
                  style="background: {tray.color ?? 'transparent'}; color: {inkFor(tray.color)}"
                >{tray.slot}</span>
              </span>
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
    margin-block-end: 6px;
  }

  .ams__meta {
    font-family: var(--pp-font-mono);
    font-size: 10px;
    color: var(--pp-ink-muted);
    letter-spacing: 0.04em;
  }

  .ams__trays {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(86px, 1fr));
    gap: var(--pp-space-2);
  }

  .ams__tray {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    padding: 6px 4px 5px;
    border: 1px solid var(--pp-line);
    min-width: 0;
  }

  .ams__tray.is-active {
    border-color: var(--pp-accent);
  }

  .ams__ring {
    position: relative;
    width: 76px;
    height: 76px;
    display: grid;
    place-items: center;
  }

  .ams__ring svg {
    position: absolute;
    inset: 0;
    transform: rotate(-90deg);
  }

  .ams__track {
    fill: none;
    stroke: var(--pp-line);
    stroke-width: 5;
  }

  .ams__fill {
    fill: none;
    stroke: var(--tray-color, var(--pp-line-strong));
    stroke-width: 5;
    stroke-linecap: butt;
    transition: stroke-dasharray 400ms ease;
  }

  .ams__tray.is-active .ams__fill {
    stroke: var(--pp-accent);
  }

  .ams__slot {
    position: relative;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: 1px solid var(--pp-line-strong);
    font-family: var(--pp-font-mono);
    font-size: 10px;
    z-index: 1;
  }

  .ams__material {
    max-width: 100%;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-family: var(--pp-font-mono);
    font-size: 10px;
  }

  .ams__remain {
    font-family: var(--pp-font-mono);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--pp-ink-muted);
  }

  .ams__active {
    position: absolute;
    inset-inline-end: 3px;
    inset-block-start: 3px;
    font-family: var(--pp-font-mono);
    font-size: 8px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--pp-accent-ink);
    background: var(--pp-accent);
    padding: 1px 3px;
  }

  .ams__empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  @media (prefers-reduced-motion: reduce) {
    .ams__fill {
      transition: none;
    }
  }
</style>
