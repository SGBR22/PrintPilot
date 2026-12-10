<script lang="ts">
  /**
   * Виджет «Заканчивающиеся материалы».
   *
   * Строки-«алярмы»: цвет материала, имя, процент и шкала остатка. Порог
   * задаёт пользователь; при нуле виджет остаётся спокойным, без красного.
   * Строки появляются каскадом, счётчик анимируется.
   */

  import type { LocaleCode, Spool, WidgetInstance } from '$lib/api/types';
  import { DEFAULT_LOW_STOCK_THRESHOLD } from '$lib/api/types';
  import { lowStockSpools } from '$lib/dashboard/data';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber, formatPercent, formatPercentValue } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import AnimatedNumber from '$lib/ui/AnimatedNumber.svelte';

  let {
    widget,
    density,
    onopenstock,
  }: {
    widget: WidgetInstance;
    density: ContentDensity;
    onopenstock: () => void;
  } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const threshold = $derived(widget.settings.threshold ?? DEFAULT_LOW_STOCK_THRESHOLD);
  const offline = $derived(spoolsState.status === 'error');
  const items = $derived(lowStockSpools(spoolsState.items, threshold));
  // Сколько строк реально влезает в высоту списка: скролла нет, остальное — «ещё K».
  let list = $state<HTMLElement | null>(null);
  // До первого замера показываем одну строку: потом ResizeObserver уточнит.
  let fit = $state(1);
  const visibleCount = $derived(fit);

  $effect(() => {
    const node = list;
    if (!node) return undefined;
    const measure = () => {
      const row = node.querySelector('li');
      if (!row) return;
      const gap = Number.parseFloat(getComputedStyle(node).rowGap) || 0;
      const step = row.getBoundingClientRect().height + gap;
      if (step > 0) fit = Math.max(1, Math.floor((node.clientHeight + gap) / step));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  });
  const shown = $derived(items.slice(0, visibleCount));
  const hidden = $derived(items.length - shown.length);

  const thresholdLabel = $derived(
    threshold.unit === 'percent'
      ? `${formatPercentValue(threshold.value, locale)} ${t('unit.percent')}`
      : `${formatNumber(threshold.value, locale)} ${t('unit.grams')}`,
  );
  const asCount = (value: number): string => formatNumber(Math.round(value), locale);

  /** Где на шкале 0…100 % стоит порог для этой катушки. */
  function markerPercent(spool: Spool): number {
    const raw =
      threshold.unit === 'percent'
        ? threshold.value
        : (threshold.value / Math.max(1, spool.nominal_weight_g)) * 100;
    return Math.min(100, Math.max(0, raw));
  }
</script>

<div class="low" data-density={density}>
  <div class="low__head">
    <span class="pp-w-caption">
      {t('dashboard.widget.lowStock.threshold', { value: thresholdLabel })}
    </span>
    {#if !offline && spoolsState.loaded}
      <span class="low__count" data-state={items.length > 0 ? 'alert' : 'ok'}>
        {#if items.length > 0}
          <span class="low__pulse" aria-hidden="true"></span>
        {/if}
        <AnimatedNumber value={items.length} format={asCount} />
        <span class="low__total">/ {formatNumber(spoolsState.items.length, locale)}</span>
      </span>
    {/if}
  </div>

  {#if offline}
    <div class="pp-w-offline">
      <h3>{t('dashboard.widget.offline')}</h3>
      <button type="button" class="pp-w-link" onclick={() => void loadSpools()}>
        {t('dashboard.widget.retry')}
      </button>
    </div>
  {:else if !spoolsState.loaded}
    <span class="pp-w-caption">{t('stock.loading')}</span>
  {:else if items.length === 0}
    <div class="pp-w-empty">
      <span class="pp-w-empty__mark">00</span>
      <h3>{t('dashboard.widget.lowStock.none')}</h3>
      <p>{t('dashboard.widget.stock.emptyHint')}</p>
      <button type="button" class="pp-w-link" onclick={onopenstock}>
        {t('dashboard.widget.quick.stock')} →
      </button>
    </div>
  {:else}
    <ul class="low__list" bind:this={list}>
      {#each shown as spool, index (spool.id)}
        <li style="--i: {index}">
          <span class="pp-swatch" style="--swatch: {spool.color_hex}" aria-hidden="true"></span>
          <span class="low__name" title={`${spool.manufacturer} ${spool.name}`}>
            {spool.name}
            {#if density === 'wide'}
              <span class="pp-w-caption low__material">{materialLabel(spool.material)}</span>
            {/if}
          </span>
          <span class="low__percent">{formatPercent(spool.remaining_percent, locale)}</span>
          {#if density !== 'compact'}
            <span class="low__grams">
              {formatNumber(spool.remaining_weight_g, locale)} {t('unit.grams')}
            </span>
          {/if}
          <span class="low__track" aria-hidden="true">
            <span class="low__marker" style="left: {markerPercent(spool)}%"></span>
            <span class="low__fill" style="width: {Math.max(2, spool.remaining_percent)}%"></span>
          </span>
        </li>
      {/each}
    </ul>

    {#if hidden > 0}
      <span class="pp-w-caption low__more">
        {t('dashboard.widget.lowStock.more', { count: hidden })}
      </span>
    {/if}
  {/if}

  <div class="pp-widget__strip" data-state={items.length > 0 ? 'alert' : 'ok'}>
    <span class="pp-widget__strip-dot" aria-hidden="true"></span>
    <span>{t('dashboard.widget.lowStock.threshold', { value: thresholdLabel })}</span>
    <span class="pp-widget__strip-value">
      {formatNumber(items.length, locale)} / {formatNumber(spoolsState.items.length, locale)}
    </span>
  </div>
</div>

<style>
  .low {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    flex: 1 1 auto;
    min-height: 0;
  }

  .low__head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-2);
    flex: none;
  }

  .low__count {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    font-family: var(--pp-font-data);
    font-variant-numeric: tabular-nums;
    font-size: 13px;
    color: var(--pp-ink);
  }

  .low__count[data-state='alert'] {
    color: var(--pp-danger);
  }

  .low__total {
    color: var(--pp-ink-muted);
    font-size: 11px;
  }

  .low__pulse {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--pp-danger);
    animation: dot-pulse 1.8s var(--pp-ease) infinite;
  }

  .low__list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex: 1 1 0;
    min-height: 0;
    overflow: hidden;
  }

  .low__list li {
    display: grid;
    grid-template-columns: 10px minmax(0, 1fr) auto auto;
    grid-template-rows: auto 3px;
    column-gap: var(--pp-space-2);
    row-gap: 4px;
    align-items: center;
    animation: row-in var(--pp-motion-base) var(--pp-ease-out) both;
    animation-delay: calc(var(--i) * var(--pp-stagger));
  }

  @keyframes row-in {
    from {
      opacity: 0;
      transform: translateX(-4px);
    }
  }

  .low__list li:hover .low__name {
    color: var(--pp-danger);
  }

  .low__name {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
    font-size: 12px;
    color: var(--pp-ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    transition: color var(--pp-motion-fast) var(--pp-ease);
  }

  .low__material {
    font-size: 8px;
    opacity: 0.8;
  }

  .low__percent {
    font-family: var(--pp-font-data);
    font-variant-numeric: tabular-nums;
    font-size: 12px;
    color: var(--pp-danger);
    text-align: right;
  }

  .low__grams {
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
    text-align: right;
  }

  /* Шкала занимает вторую строку под именем: строка читается как тревожная линия. */
  .low__track {
    position: relative;
    grid-column: 2 / -1;
    display: block;
    height: 3px;
    background: var(--pp-line);
    overflow: visible;
  }

  .low__fill {
    display: block;
    height: 100%;
    background: var(--pp-ink-soft);
    opacity: 0.9;
  }

  .low__marker {
    position: absolute;
    top: -2px;
    bottom: -2px;
    width: 1px;
    background: var(--pp-danger);
    opacity: 0.85;
  }

  .low__more {
    flex: none;
  }

  @container (max-width: 290px) {
    .low__grams {
      display: none;
    }

    .low__list li {
      grid-template-columns: 10px minmax(0, 1fr) auto;
    }

    .low__head .pp-w-caption {
      display: none;
    }
  }
</style>
