<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import { downsample, seriesPath, seriesValues, type HistoryPoint } from '../history';

  let { points }: { points: readonly HistoryPoint[] } = $props();

  let mode = $state<'temperatures' | 'progress'>('temperatures');
  const thinned = $derived(downsample(points, 120));

  const bounds = (values: number[]) =>
    values.length === 0 ? { min: 0, max: 1 } : { min: Math.min(...values), max: Math.max(...values) };

  const nozzle = $derived(seriesValues(thinned, 'nozzle'));
  const bed = $derived(seriesValues(thinned, 'bed'));
  const temperatureBounds = $derived(bounds([...nozzle, ...bed, ...seriesValues(thinned, 'nozzleTarget')]));

  const paths = $derived({
    nozzle: seriesPath(thinned, 'nozzle', 100, 40, temperatureBounds),
    nozzleTarget: seriesPath(thinned, 'nozzleTarget', 100, 40, temperatureBounds),
    bed: seriesPath(thinned, 'bed', 100, 40, temperatureBounds),
    progress: seriesPath(thinned, 'progress', 100, 40, { min: 0, max: 100 }),
  });

  const hasData = $derived(
    mode === 'temperatures' ? paths.nozzle.length > 0 || paths.bed.length > 0 : paths.progress.length > 0,
  );

  const rangeLabel = $derived(
    mode === 'temperatures'
      ? `${Math.round(temperatureBounds.min)}…${Math.round(temperatureBounds.max)} °C`
      : '0…100 %',
  );
</script>

<div class="chart">
  <div class="chart__tabs" role="tablist" aria-label={t('printers.widget.chart.title')}>
    <button
      type="button"
      role="tab"
      aria-selected={mode === 'temperatures'}
      class:is-active={mode === 'temperatures'}
      onclick={() => (mode = 'temperatures')}>{t('printers.chart_temperatures')}</button
    >
    <button
      type="button"
      role="tab"
      aria-selected={mode === 'progress'}
      class:is-active={mode === 'progress'}
      onclick={() => (mode = 'progress')}>{t('printers.chart_progress')}</button
    >
  </div>

  {#if hasData}
    <svg viewBox="0 0 100 40" preserveAspectRatio="none" class="chart__plot" aria-hidden="true">
      {#each [10, 20, 30] as height (height)}
        <line class="chart__grid" x1="0" y1={height} x2="100" y2={height} />
      {/each}
      <line class="chart__axis" x1="0" y1="39.5" x2="100" y2="39.5" />
      {#if mode === 'temperatures'}
        <path class="chart__line chart__line--target" d={paths.nozzleTarget} />
        <path class="chart__line chart__line--bed" d={paths.bed} />
        <path class="chart__line chart__line--nozzle" d={paths.nozzle} />
      {:else}
        <path class="chart__line chart__line--nozzle" d={paths.progress} />
      {/if}
    </svg>
    <p class="chart__range">{rangeLabel}</p>
    {#if mode === 'temperatures'}
      <p class="chart__legend">
        <span><i class="is-nozzle"></i>{t('printers.nozzle')}</span>
        <span><i class="is-bed"></i>{t('printers.bed')}</span>
        <span><i class="is-target"></i>{t('printers.chart_temperatures')}</span>
      </p>
    {/if}
  {:else}
    <p class="chart__empty">{t('printers.chart_empty')}</p>
  {/if}
</div>

<style>
  .chart {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
  }

  .chart__tabs {
    display: flex;
    gap: var(--pp-space-1);
  }

  .chart__tabs button {
    padding: 2px 8px;
    border: 1px solid var(--pp-line);
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
  }

  .chart__tabs button.is-active {
    border-color: var(--pp-ink);
    color: var(--pp-ink);
  }

  .chart__plot {
    flex: 1;
    min-height: 40px;
    width: 100%;
  }

  .chart__axis {
    stroke: var(--pp-line);
    stroke-width: 0.4;
  }

  .chart__grid {
    stroke: var(--pp-line);
    stroke-width: 0.25;
    opacity: 0.6;
  }

  .chart__range {
    position: absolute;
    inset-block-start: 0;
    inset-inline-end: 0;
    font-family: var(--pp-font-mono);
    font-size: 9px;
    color: var(--pp-ink-muted);
    letter-spacing: 0.06em;
  }

  .chart__line {
    fill: none;
    stroke-width: 0.9;
    vector-effect: non-scaling-stroke;
    stroke-linejoin: round;
  }

  .chart__line--nozzle {
    stroke: var(--pp-accent);
  }

  .chart__line--bed {
    stroke: var(--pp-ink-soft);
  }

  .chart__line--target {
    stroke: var(--pp-ink-muted);
    stroke-dasharray: 1.5 1.5;
  }

  .chart__legend {
    display: flex;
    gap: var(--pp-space-3);
    font-family: var(--pp-font-mono);
    font-size: 10px;
    color: var(--pp-ink-muted);
  }

  .chart__legend span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .chart__legend i {
    width: 10px;
    height: 2px;
    background: var(--pp-ink-soft);
  }

  .chart__legend i.is-nozzle {
    background: var(--pp-accent);
  }

  .chart__legend i.is-target {
    background: repeating-linear-gradient(90deg, var(--pp-ink-muted) 0 2px, transparent 2px 4px);
  }

  .chart__empty {
    margin: auto;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }
</style>
