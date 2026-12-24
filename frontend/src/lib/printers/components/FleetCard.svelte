<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import { connectionLabel, linkProblem, percent, segments, stateLabel, temperature } from '../format';

  let {
    snapshot,
    onopen,
    onedit,
    ondelete,
  }: {
    snapshot: PrinterSnapshot;
    onopen: () => void;
    onedit: () => void;
    ondelete: () => void;
  } = $props();

  const telemetry = $derived(snapshot.telemetry);
  const connected = $derived(snapshot.connection === 'connected');
  let confirming = $state(false);
</script>

<article class="fleet-card" class:is-offline={!connected}>
  <button type="button" class="fleet-card__main" onclick={onopen}>
    <span class="fleet-card__glyph" aria-hidden="true" class:is-open-frame={/^(A1|P1P)/i.test(snapshot.printer.model ?? '')}></span>
    <span class="fleet-card__titles">
      <strong>{snapshot.printer.name}</strong>
      <span class="pp-label">{connectionLabel(snapshot)} · {snapshot.printer.model ?? '—'}</span>
    </span>
    <span class="fleet-card__state">
      <span class="dot" class:is-online={connected}></span>
      {stateLabel(telemetry.state)}
    </span>
    <span class="fleet-card__progress">
      <span class="fleet-card__percent">{percent(telemetry.progress_percent)}</span>
      <span class="fleet-card__segments" aria-hidden="true">
        {#each segments(telemetry.progress_percent) as filled, index (index)}
          <span class:filled={filled}></span>
        {/each}
      </span>
    </span>
    <span class="fleet-card__temps">
      <span>{t('printers.nozzle')} {temperature(telemetry.nozzle_celsius)}</span>
      <span>{t('printers.bed')} {temperature(telemetry.bed_celsius)}</span>
      {#if telemetry.chamber_celsius !== null}
        <span>{t('printers.chamber')} {temperature(telemetry.chamber_celsius)}</span>
      {/if}
    </span>
    {#if snapshot.telemetry.job}
      <span class="fleet-card__job" title={telemetry.job}>{telemetry.job}</span>
    {/if}
    {#if linkProblem(snapshot)}
      <span class="fleet-card__warn">{linkProblem(snapshot)}</span>
    {/if}
  </button>

  <footer class="fleet-card__foot">
    <button type="button" class="ghost" onclick={onopen}>{t('printers.open')}</button>
    <button type="button" class="ghost" onclick={onedit}>{t('printers.edit')}</button>
    {#if confirming}
      <button type="button" class="ghost is-danger" onclick={ondelete}>{t('printers.confirm_delete')}</button>
      <button type="button" class="ghost" onclick={() => (confirming = false)}>{t('printers.cancel')}</button>
    {:else}
      <button type="button" class="ghost is-danger" onclick={() => (confirming = true)}>{t('printers.delete')}</button>
    {/if}
  </footer>
</article>

<style>
  .fleet-card {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    background: var(--pp-card, var(--pp-surface));
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
    border-radius: var(--pp-radius-lg);
    padding: var(--pp-space-3);
    min-width: 0;
    transition:
      border-color var(--pp-transition),
      transform var(--pp-transition),
      background var(--pp-transition);
  }

  .fleet-card:hover {
    border-color: var(--pp-line-strong);
    transform: translateY(-1px);
    background:
      radial-gradient(var(--pp-bg-grid) 1px, transparent 1px) 0 0 / 14px 14px,
      var(--pp-surface);
  }

  .fleet-card__main {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    grid-template-areas:
      'glyph titles state'
      'progress progress progress'
      'temps temps temps'
      'job job job';
    align-items: center;
    gap: var(--pp-space-2) var(--pp-space-3);
    text-align: start;
    width: 100%;
  }

  .fleet-card__glyph {
    grid-area: glyph;
    position: relative;
    width: 2.4rem;
    height: 2.6rem;
    border: 2px solid var(--pp-ink);
    border-radius: var(--pp-radius-sm);
  }

  .fleet-card__glyph::before {
    content: '';
    position: absolute;
    inset: 0.4rem 0.28rem 0.3rem;
    border: 1px solid var(--pp-ink);
    border-block-end-width: 0.28rem;
  }

  .fleet-card__glyph.is-open-frame {
    border-inline-start-color: transparent;
  }

  .fleet-card__glyph.is-open-frame::before {
    border-inline-start: 0;
  }

  .fleet-card__titles {
    grid-area: titles;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .fleet-card__titles strong {
    font-size: 16px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .fleet-card__state {
    grid-area: state;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    text-transform: var(--pp-label-transform);
    letter-spacing: var(--pp-label-tracking);
    white-space: nowrap;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .dot.is-online {
    background: var(--pp-accent);
    box-shadow: 0 0 0 3px var(--pp-accent-soft);
  }

  .fleet-card__progress {
    grid-area: progress;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: var(--pp-space-2);
  }

  .fleet-card__percent {
    font-family: var(--pp-font-display);
    font-size: 20px;
    font-variant-numeric: tabular-nums;
  }

  .fleet-card__segments {
    display: grid;
    grid-template-columns: repeat(20, 1fr);
    gap: 2px;
  }

  .fleet-card__segments span {
    height: 8px;
    background: var(--pp-line);
  }

  .fleet-card__segments .filled {
    background: var(--pp-accent);
  }

  .fleet-card__temps {
    grid-area: temps;
    display: flex;
    gap: var(--pp-space-3);
    flex-wrap: wrap;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .fleet-card__job {
    grid-area: job;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .fleet-card__warn {
    grid-column: 1 / -1;
    color: var(--pp-danger);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .fleet-card__foot {
    display: flex;
    gap: var(--pp-space-1);
    flex-wrap: wrap;
    padding-block-start: var(--pp-space-2);
    border-top: 1px solid var(--pp-line);
  }

  .ghost {
    padding: 4px 10px;
    border: 1px solid var(--pp-line);
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    transition: border-color var(--pp-transition), color var(--pp-transition);
  }

  .ghost:hover {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }
</style>
