<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import {
    downsample,
    progressPath,
    seriesPath,
    seriesValues,
    temperatureBounds,
    timeLabels,
    type HistorySample,
  } from '../history';
  import { sensorLabel } from '../format';

  let {
    points,
    snapshot,
  }: {
    points: readonly HistorySample[];
    snapshot: PrinterSnapshot;
  } = $props();

  let mode = $state<'temperatures' | 'progress'>('temperatures');
  let hidden = $state<Set<string>>(new Set());

  const thinned = $derived(downsample(points, 240));
  const sensors = $derived(snapshot.telemetry.sensors ?? []);
  const labels = $derived(
    sensors.map((sensor) => ({ id: sensor.id, label: sensorLabel(sensor) })),
  );

  const values = $derived(
    sensors.flatMap((sensor) => [
      ...seriesValues(thinned, sensor.id, 'actual'),
      ...seriesValues(thinned, sensor.id, 'target'),
    ]),
  );
  const bounds = $derived(temperatureBounds(values));
  const yTicks = $derived.by(() => {
    const span = bounds.max - bounds.min;
    const step = span > 120 ? 50 : span > 60 ? 25 : 10;
    const ticks: number[] = [];
    for (let value = bounds.min; value <= bounds.max; value += step) ticks.push(value);
    if (ticks.length < 2) ticks.push(bounds.max);
    return ticks;
  });
  const xTicks = $derived(timeLabels(thinned, 4));

  const plotWidth = 286;
  const plotHeight = 104;

  const paths = $derived(
    sensors.flatMap((sensor) => {
      if (hidden.has(sensor.id)) return [];
      const actual = seriesPath(thinned, sensor.id, 'actual', plotWidth, plotHeight, bounds);
      const target = seriesPath(thinned, sensor.id, 'target', plotWidth, plotHeight, bounds);
      return [{ id: sensor.id, actual, target }];
    }),
  );
  const progress = $derived(progressPath(thinned, plotWidth, plotHeight));

  const hasData = $derived(
    mode === 'temperatures'
      ? paths.some((entry) => entry.actual.length > 0)
      : progress.length > 0,
  );

  const palette = ['var(--pp-accent)', 'var(--pp-ink)', 'var(--pp-ink-soft)', 'var(--pp-ink-muted)'];
  const colorFor = (id: string) => palette[Math.max(0, labels.findIndex((entry) => entry.id === id)) % palette.length];

  function toggle(id: string) {
    const next = new Set(hidden);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    hidden = next;
  }

  const y = (value: number) =>
    plotHeight - ((value - bounds.min) / Math.max(1, bounds.max - bounds.min)) * plotHeight;
</script>

<div class="chart">
  <div class="chart__head">
    <div class="chart__tabs" role="tablist" aria-label={t('printers.widget.chart.title')}>
      <button type="button" role="tab" aria-selected={mode === 'temperatures'} class:is-active={mode === 'temperatures'} onclick={() => (mode = 'temperatures')}>
        {t('printers.chart_temperatures')}
      </button>
      <button type="button" role="tab" aria-selected={mode === 'progress'} class:is-active={mode === 'progress'} onclick={() => (mode = 'progress')}>
        {t('printers.chart_progress')}
      </button>
    </div>
    <span class="chart__window">{t('printers.chart_window')}</span>
  </div>

  {#if hasData}
    <div class="chart__plot">
      <svg viewBox="0 0 320 134" preserveAspectRatio="none" aria-hidden="true">
        {#if mode === 'temperatures'}
          {#each yTicks as tick (tick)}
            <line class="chart__grid" x1="34" y1={8 + y(tick)} x2="320" y2={8 + y(tick)} />
            <text class="chart__tick" x="30" y={12 + y(tick)} text-anchor="end">{tick}</text>
          {/each}
        {:else}
          {#each [0, 25, 50, 75, 100] as tick (tick)}
            <line class="chart__grid" x1="34" y1={8 + plotHeight - (tick / 100) * plotHeight} x2="320" y2={8 + plotHeight - (tick / 100) * plotHeight} />
            <text class="chart__tick" x="30" y={12 + plotHeight - (tick / 100) * plotHeight} text-anchor="end">{tick}</text>
          {/each}
        {/if}
        <line class="chart__axis" x1="34" y1={8 + plotHeight + 0.5} x2="320" y2={8 + plotHeight + 0.5} />
        <g transform="translate(34 8)">
          {#if mode === 'temperatures'}
            {#each paths as entry (entry.id)}
              {#if entry.target}<path class="chart__line is-target" d={entry.target} style="stroke: {colorFor(entry.id)}" />{/if}
              {#if entry.actual}<path class="chart__line" d={entry.actual} style="stroke: {colorFor(entry.id)}" />{/if}
            {/each}
          {:else}
            <path class="chart__line" d={progress} style="stroke: var(--pp-accent)" />
          {/if}
        </g>
        {#each xTicks as tick, index (tick.at)}
          {@const span = Math.max(1, (thinned.at(-1)?.at ?? tick.at) - (thinned[0]?.at ?? tick.at))}
          {@const x = 34 + ((tick.at - (thinned[0]?.at ?? tick.at)) / span) * plotWidth}
          <text class="chart__tick" x={Math.min(318, x)} y="130" text-anchor={index === 0 ? 'start' : index === xTicks.length - 1 ? 'end' : 'middle'}>{tick.label}</text>
        {/each}
      </svg>
    </div>

    {#if mode === 'temperatures'}
      <div class="chart__legend">
        {#each labels as entry (entry.id)}
          <button
            type="button"
            class:is-off={hidden.has(entry.id)}
            onclick={() => toggle(entry.id)}
            title={entry.label}
          >
            <i style="background: {colorFor(entry.id)}"></i>{entry.label}
          </button>
        {/each}
      </div>
    {/if}
  {:else}
    <p class="chart__empty">{t('printers.chart_empty')}</p>
  {/if}
</div>

<style>
  .chart {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
  }

  .chart__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-2);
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

  .chart__window {
    font-family: var(--pp-font-mono);
    font-size: 9px;
    letter-spacing: 0.08em;
    color: var(--pp-ink-muted);
  }

  .chart__plot {
    flex: 1;
    min-height: 90px;
  }

  .chart__plot svg {
    width: 100%;
    height: 100%;
  }

  .chart__grid {
    stroke: var(--pp-line);
    stroke-width: 0.3;
  }

  .chart__axis {
    stroke: var(--pp-line-strong);
    stroke-width: 0.4;
  }

  .chart__tick {
    fill: var(--pp-ink-muted);
    font-family: var(--pp-font-mono);
    font-size: 5.5px;
  }

  .chart__line {
    fill: none;
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
    stroke-linejoin: round;
  }

  .chart__line.is-target {
    stroke-dasharray: 2 2;
    opacity: 0.55;
  }

  .chart__legend {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 10px;
    font-family: var(--pp-font-mono);
    font-size: 9px;
    color: var(--pp-ink-muted);
  }

  .chart__legend button {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: inherit;
    font-size: inherit;
  }

  .chart__legend button.is-off {
    opacity: 0.35;
    text-decoration: line-through;
  }

  .chart__legend i {
    width: 9px;
    height: 2px;
  }

  .chart__empty {
    margin: auto;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }
</style>
