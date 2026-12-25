<script lang="ts">
  import type { PrinterSnapshot, PrinterWidgetSettings } from '$lib/api/printers';
  import { device } from '$lib/device';
  import { t } from '$lib/i18n';

  import {
    axisBounds,
    axisTicks,
    CHART_MAX_POINTS,
    CHART_WINDOWS_MIN,
    downsample,
    realtimeTicks,
    seriesPath,
    seriesValues,
    type HistorySample,
  } from '../history';
  import {
    groupLabel,
    seriesCatalog,
    unitLabel,
    type SeriesDescriptor,
    type SeriesGroup,
    type SeriesUnit,
  } from '../series';

  let {
    points,
    snapshot,
    settings = {},
    onSettings,
  }: {
    points: readonly HistorySample[];
    snapshot: PrinterSnapshot;
    settings?: PrinterWidgetSettings;
    onSettings?: (settings: PrinterWidgetSettings) => void;
  } = $props();

  let pickerOpen = $state(false);
  let hidden = $state<Set<string>>(new Set());
  let windowMin = $state(5);
  // Ось реального времени: «сейчас» справа, график сдвигается каждую секунду.
  let now = $state(Date.now());
  $effect(() => {
    const timer = setInterval(() => (now = Date.now()), device.phone ? 5_000 : 1_000);
    return () => clearInterval(timer);
  });
  const range = $derived({ from: now - windowMin * 60_000, to: now });

  const thinned = $derived(
    downsample(
      points.filter((point) => point.at >= range.from),
      CHART_MAX_POINTS,
    ),
  );
  const catalog = $derived(seriesCatalog(snapshot.telemetry));
  const explicit = $derived(settings.series ?? []);
  const selectedKeys = $derived(
    explicit.length > 0
      ? explicit.filter((key) => catalog.some((series) => series.key === key))
      : defaultKeys(catalog),
  );
  const selected = $derived(catalog.filter((series) => selectedKeys.includes(series.key)));

  const units = $derived.by(() => {
    const order: SeriesUnit[] = ['celsius', 'percent', 'mm_s', 'dbm', 'count'];
    const map = new Map<SeriesUnit, SeriesDescriptor[]>();
    for (const series of selected) {
      const list = map.get(series.unit) ?? [];
      list.push(series);
      map.set(series.unit, list);
    }
    return order
      .filter((unit) => map.has(unit))
      .map((unit) => ({ unit, series: map.get(unit) ?? [] }));
  });

  const groups = $derived.by(() => {
    const order: SeriesGroup[] = ['temperature', 'fan', 'print', 'network', 'ams'];
    return order
      .map((group) => ({ group, series: catalog.filter((series) => series.group === group) }))
      .filter((entry) => entry.series.length > 0);
  });

  const xTicks = $derived(realtimeTicks(range.from, range.to).filter((tick) => tick.x > 0.06 && tick.x < 0.9));
  // Цвета серий берутся из палитры темы (`--pp-data-*`).
  const palette = [
    'var(--pp-data-2)',
    'var(--pp-data-1)',
    'var(--pp-data-3)',
    'var(--pp-data-4)',
    'var(--pp-data-5)',
  ];
  const colorFor = (key: string) => palette[Math.max(0, selectedKeys.indexOf(key)) % palette.length];

  function defaultKeys(list: readonly SeriesDescriptor[]): string[] {
    const fallback = list
      .filter((series) => series.group === 'temperature')
      .map((series) => series.key);
    return fallback.length ? fallback : list.slice(0, 4).map((series) => series.key);
  }

  function persist(keys: string[]): void {
    onSettings?.({ ...settings, series: keys });
  }

  function toggleSeries(key: string): void {
    const next = selectedKeys.includes(key)
      ? selectedKeys.filter((entry) => entry !== key)
      : [...selectedKeys, key];
    persist(next);
  }

  function selectAll(): void {
    persist(catalog.map((series) => series.key));
  }

  function onlyTemperatures(): void {
    persist(catalog.filter((series) => series.group === 'temperature').map((series) => series.key));
  }

  function panelBounds(series: readonly SeriesDescriptor[]): { min: number; max: number; step: number } {
    return axisBounds(
      series.flatMap((entry) => seriesValues(thinned, entry.key)),
      series[0]?.unit ?? 'celsius',
    );
  }

  function panelTicks(series: readonly SeriesDescriptor[]): number[] {
    return axisTicks(panelBounds(series));
  }

  function panelPath(series: SeriesDescriptor, bounds: { min: number; max: number }): string {
    return seriesPath(thinned, series.key, 300, 100, bounds, range);
  }

  function formatTick(value: number, unit: SeriesUnit): string {
    if (unit === 'count') return String(Math.round(value));
    return Number.isInteger(value) ? String(value) : value.toFixed(1);
  }
</script>

<div class="chart">
  <div class="chart__head">
    <button
      type="button"
      class="chart__picker"
      aria-expanded={pickerOpen}
      onclick={() => (pickerOpen = !pickerOpen)}
    >
      {t('printers.chart_series')}
      <span>{selected.length}</span>
    </button>
    <div class="chart__windows" role="radiogroup" aria-label={t('printers.chart_window_label')}>
      <span class="chart__live" aria-hidden="true"></span>
      {#each CHART_WINDOWS_MIN as minutes (minutes)}
        <button
          type="button"
          role="radio"
          aria-checked={windowMin === minutes}
          class:is-active={windowMin === minutes}
          onclick={() => (windowMin = minutes)}
        >{minutes < 60 ? t('printers.chart_minutes', { count: minutes }) : t('printers.chart_hour')}</button>
      {/each}
    </div>
  </div>

  {#if pickerOpen}
    <div class="picker">
      <div class="picker__actions">
        <button type="button" onclick={selectAll}>{t('printers.chart_all')}</button>
        <button type="button" onclick={onlyTemperatures}>{t('printers.chart_only_temps')}</button>
      </div>
      {#each groups as group (group.group)}
        <fieldset class="picker__group">
          <legend>{groupLabel(group.group)}</legend>
          {#each group.series as series (series.key)}
            <label>
              <input
                type="checkbox"
                checked={selectedKeys.includes(series.key)}
                onchange={() => toggleSeries(series.key)}
              />
              <span>{series.label}</span>
            </label>
          {/each}
        </fieldset>
      {/each}
    </div>
  {/if}

  {#if selected.length === 0}
    <p class="chart__empty">{t('printers.chart_empty')}</p>
  {:else}
    <div class="panels">
      {#each units as panel (panel.unit)}
        {@const bounds = panelBounds(panel.series)}
        {@const ticks = panelTicks(panel.series)}
        <section class="panel">
          <header class="panel__head">
            <span class="panel__unit">{unitLabel(panel.unit)}</span>
            <span class="panel__legend">
              {#each panel.series as series (series.key)}
                <button
                  type="button"
                  class:is-off={hidden.has(series.key)}
                  title={series.label}
                  onclick={() => {
                    const next = new Set(hidden);
                    if (next.has(series.key)) next.delete(series.key);
                    else next.add(series.key);
                    hidden = next;
                  }}
                >
                  <i style="background: {colorFor(series.key)}"></i>{series.label}
                </button>
              {/each}
            </span>
          </header>
          <div class="panel__body">
            <div class="panel__y">
              {#each ticks as tick (tick)}
                <span>{formatTick(tick, panel.unit)}</span>
              {/each}
            </div>
            <div class="panel__plot">
              <svg viewBox="0 0 300 100" preserveAspectRatio="none" aria-hidden="true">
                {#each ticks as tick (tick)}
                  {@const y = 100 - ((tick - bounds.min) / Math.max(1, bounds.max - bounds.min)) * 100}
                  <line class="chart__grid" x1="0" y1={y} x2="300" y2={y} />
                {/each}
                {#each xTicks as tick (tick.at)}
                  <line class="chart__grid" x1={tick.x * 300} y1="0" x2={tick.x * 300} y2="100" />
                {/each}
                {#each panel.series as series (series.key)}
                  {#if !hidden.has(series.key)}
                    <path
                      class="chart__line"
                      d={panelPath(series, bounds)}
                      style="stroke: {colorFor(series.key)}"
                    />
                  {/if}
                {/each}
              </svg>
            </div>
          </div>
        </section>
      {/each}
      <div class="chart__times">
        <!-- Подпись у самого края легла бы на «сейчас». -->
        {#each xTicks.filter((tick) => tick.x < 0.76) as tick (tick.at)}
          <span style="left: {tick.x * 100}%">{tick.label}</span>
        {/each}
        <span class="is-now">{t('printers.chart_now')}</span>
      </div>
    </div>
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

  .chart__picker {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px;
    border: 1px solid var(--pp-line);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .chart__picker span {
    display: grid;
    place-items: center;
    min-width: 16px;
    height: 14px;
    background: var(--pp-ink);
    color: var(--pp-bg);
    font-size: 11px;
  }


  .picker {
    border: 1px solid var(--pp-line);
    padding: 6px 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 210px;
    overflow: auto;
  }

  .picker__actions {
    display: flex;
    gap: 4px;
  }

  .picker__actions button {
    border: 1px solid var(--pp-line);
    padding: 2px 6px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    text-transform: var(--pp-label-transform);
    letter-spacing: var(--pp-label-tracking);
  }

  .picker__group {
    border: 0;
    padding: 0;
    margin: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
    gap: 2px 10px;
  }

  .picker__group legend {
    grid-column: 1 / -1;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
  }

  .picker__group label {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    min-width: 0;
  }

  .picker__group input {
    accent-color: var(--pp-accent);
  }

  .panels {
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex: 1 1 auto;
    min-height: 0;
    overflow: hidden;
  }

  /* Панели делят высоту виджета поровну: график заполняет всю область. */
  .panel {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 1 1 0;
    min-height: 56px;
  }

  .panel__head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
    flex-wrap: wrap;
  }

  .panel__unit {
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.1em;
    color: var(--pp-ink-muted);
  }

  .panel__legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
  }

  .panel__legend button {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .panel__legend button.is-off {
    opacity: 0.4;
    text-decoration: line-through;
  }

  .panel__legend i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }

  .panel__body {
    display: grid;
    grid-template-columns: 30px minmax(0, 1fr);
    gap: 4px;
    align-items: stretch;
    flex: 1 1 auto;
    min-height: 0;
  }

  .panel__y {
    display: flex;
    flex-direction: column-reverse;
    justify-content: space-between;
    align-items: flex-end;
    font-family: var(--pp-font-data);
    font-size: 11px;
    line-height: 1;
    color: var(--pp-ink-muted);
    padding-block: 0;
  }

  .panel__plot {
    min-height: 0;
    border-left: 1px solid var(--pp-line);
    border-bottom: 1px solid var(--pp-line);
  }

  .panel__plot svg {
    width: 100%;
    height: 100%;
    display: block;
    overflow: visible;
  }

  .chart__grid {
    stroke: var(--pp-line);
    stroke-width: 0.4;
    vector-effect: non-scaling-stroke;
  }

  .chart__line {
    fill: none;
    stroke-width: 1.4;
    vector-effect: non-scaling-stroke;
    stroke-linejoin: round;
  }

  /* Подписи стоят под своими отметками; «сейчас» прижато к правому краю. */
  .chart__times {
    position: relative;
    flex: none;
    height: 16px;
    line-height: 16px;
    margin-inline-start: 34px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .chart__times span {
    position: absolute;
    top: 0;
    transform: translateX(-50%);
    white-space: nowrap;
  }

  .chart__times span.is-now {
    right: 0;
    transform: none;
    color: var(--pp-ink);
  }

  .chart__windows {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }

  .chart__windows button {
    padding: 2px 8px;
    border-radius: 999px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .chart__windows button.is-active {
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .chart__live {
    width: 6px;
    height: 6px;
    margin-inline-end: 4px;
    border-radius: 50%;
    background: var(--pp-success, #3fb37f);
    animation: live 2s ease-in-out infinite;
  }

  @keyframes live {
    50% { opacity: 0.35; }
  }

  .chart__empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  @media (prefers-reduced-motion: reduce) {
    .chart__line {
      transition: none;
    }

    .chart__live {
      animation: none;
    }
  }
</style>
