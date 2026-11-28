<script lang="ts">
  /**
   * Виджет «Заканчивающиеся материалы».
   *
   * Показывает не «все катушки», а только те, что ниже порога пользователя,
   * и сортирует их по проценту остатка: первым виден тот, который кончится
   * раньше всех.
   */

  import type { LocaleCode, WidgetInstance } from '$lib/api/types';
  import { DEFAULT_LOW_STOCK_THRESHOLD } from '$lib/api/types';
  import { lowStockSpools } from '$lib/dashboard/data';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber, formatPercent, formatPercentValue } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';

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
  const visibleCount = $derived(density === 'compact' ? 3 : density === 'wide' ? 5 : 4);
  const shown = $derived(items.slice(0, visibleCount));
  const hidden = $derived(items.length - shown.length);

  const thresholdLabel = $derived(
    threshold.unit === 'percent'
      ? `${formatPercentValue(threshold.value, locale)} ${t('unit.percent')}`
      : `${formatNumber(threshold.value, locale)} ${t('unit.grams')}`,
  );
</script>

<div class="low" data-density={density}>
  <div class="low__head">
    <span class="pp-w-caption">
      {t('dashboard.widget.lowStock.threshold', { value: thresholdLabel })}
    </span>
    {#if !offline && spoolsState.loaded}
      <span class="pp-w-value">
        {t('dashboard.widget.lowStock.count', {
          count: items.length,
          total: spoolsState.items.length,
        })}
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
      <h3>{t('dashboard.widget.lowStock.none')}</h3>
      <p>{t('dashboard.widget.stock.emptyHint')}</p>
      <button type="button" class="pp-w-link" onclick={onopenstock}>
        {t('dashboard.widget.quick.stock')} →
      </button>
    </div>
  {:else}
    <ul class="low__list">
      {#each shown as spool (spool.id)}
        <li>
          <span class="pp-swatch" style="--swatch: {spool.color_hex}" aria-hidden="true"></span>
          <span class="low__name" title={`${spool.manufacturer} ${spool.name}`}>
            {spool.name}
            {#if density === 'wide'}
              <span class="pp-w-caption low__material">{materialLabel(spool.material)}</span>
            {/if}
          </span>
          <span class="low__bar" aria-hidden="true">
            <span
              class="low__fill"
              style="width: {Math.max(2, spool.remaining_percent)}%"
            ></span>
          </span>
          <span class="low__value pp-w-value">
            {formatPercent(spool.remaining_percent, locale)}
          </span>
          {#if density !== 'compact'}
            <span class="pp-w-value low__grams">
              {formatNumber(spool.remaining_weight_g, locale)} {t('unit.grams')}
            </span>
          {/if}
        </li>
      {/each}
    </ul>

    {#if hidden > 0}
      <span class="pp-w-caption low__more">
        {t('dashboard.widget.lowStock.more', { count: hidden })}
      </span>
    {/if}
  {/if}
</div>

<style>
  .low {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    min-height: 0;
    flex: 1 1 auto;
    overflow: hidden;
  }

  .low__head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-2);
    flex: none;
  }

  .low__list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 0;
    overflow: hidden;
  }

  .low__list li {
    display: grid;
    grid-template-columns: 10px minmax(0, 1fr) 48px auto 64px;
    align-items: center;
    gap: var(--pp-space-2);
  }

  [data-density='compact'] .low__list li {
    grid-template-columns: 10px minmax(0, 1fr) 48px auto;
  }

  .low__name {
    font-size: 12px;
    color: var(--pp-ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
  }

  .low__material {
    font-size: 9px;
    opacity: 0.8;
  }

  .low__bar {
    display: block;
    height: 3px;
    background: var(--pp-line);
    overflow: hidden;
  }

  .low__fill {
    display: block;
    height: 100%;
    background: var(--pp-accent);
  }

  .low__value {
    text-align: right;
    color: var(--pp-accent);
  }

  .low__grams {
    text-align: right;
    color: var(--pp-ink-muted);
  }

  .low__more {
    flex: none;
  }

  /* Узкая карточка: масса уходит, главное — название и процент. */
  @container (max-width: 280px) {
    .low__grams {
      display: none;
    }

    .low__list li {
      grid-template-columns: 10px minmax(0, 1fr) 42px auto;
    }

    .low__head .pp-w-value {
      display: none;
    }
  }
</style>
