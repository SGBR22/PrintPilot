<script lang="ts">
  /**
   * Виджет «Состояние склада».
   *
   * Композиция строится вокруг одного числа — заполненности склада, — а не
   * вокруг набора одинаковых строк. Компактный вариант оставляет процент и
   * количество катушек, широкий добавляет массы и разбивку по материалам.
   */

  import type { LocaleCode } from '$lib/api/types';
  import { materialBreakdown } from '$lib/dashboard/data';
  import { fillPercent } from '$lib/dashboard/data';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber, formatPercent, formatPercentValue } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import SegmentedBar from '../SegmentedBar.svelte';

  let {
    density,
    onadd,
  }: {
    density: ContentDensity;
    onadd: () => void;
  } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const summary = $derived(spoolsState.summary);
  const fill = $derived(fillPercent(summary));
  const slices = $derived(materialBreakdown(spoolsState.items));
  const offline = $derived(spoolsState.status === 'error');
  const loading = $derived(spoolsState.status === 'loading' && !spoolsState.loaded);
  const visibleSlices = $derived(
    slices.slice(0, density === 'wide' ? 6 : density === 'compact' ? 3 : 4),
  );
</script>

{#if offline}
  <div class="pp-w-offline">
    <h3>{t('dashboard.widget.offline')}</h3>
    <p>{spoolsState.error ?? t('stock.offline.hint')}</p>
    <button type="button" class="pp-w-link" onclick={() => void loadSpools()}>
      {t('dashboard.widget.retry')}
    </button>
  </div>
{:else if loading}
  <span class="pp-w-caption">{t('stock.loading')}</span>
{:else if summary.count === 0}
  <div class="pp-w-empty">
    <span class="pp-w-num pp-w-num--lg">0</span>
    <h3>{t('dashboard.widget.stock.empty')}</h3>
    <p>{t('dashboard.widget.stock.emptyHint')}</p>
    <button type="button" class="pp-w-link" onclick={onadd}>
      + {t('dashboard.widget.quick.add')}
    </button>
  </div>
{:else}
  <div class="summary" data-density={density}>
    <div class="summary__main">
      <span class="pp-w-caption">{t('dashboard.widget.stock.fill')}</span>
      <div class="pp-w-num pp-w-num--xl">
        {formatPercentValue(fill, locale)}<span class="pp-w-unit">%</span>
      </div>
      <SegmentedBar
        percent={fill}
        segments={density === 'compact' ? 14 : 26}
        height={3}
        label={formatPercent(fill, locale)}
      />
    </div>

    <dl class="summary__stats">
      <div>
        <dt class="pp-w-caption">{t('dashboard.widget.stock.spools')}</dt>
        <dd class="pp-w-num pp-w-num--md">{formatNumber(summary.count, locale)}</dd>
      </div>
      <div>
        <dt class="pp-w-caption">{t('dashboard.widget.stock.remaining')}</dt>
        <dd class="pp-w-value">
          {formatNumber(summary.remaining_total_g, locale)} {t('unit.grams')}
        </dd>
      </div>
      {#if density === 'wide'}
        <div>
          <dt class="pp-w-caption">{t('dashboard.widget.stock.nominal')}</dt>
          <dd class="pp-w-value pp-muted">
            {formatNumber(summary.nominal_total_g, locale)} {t('unit.grams')}
          </dd>
        </div>
      {/if}
    </dl>
  </div>

  {#if density !== 'compact' && visibleSlices.length > 0}
    <div class="pp-w-rule"></div>
    <ul class="materials" aria-label={t('dashboard.widget.stock.distribution')}>
      {#each visibleSlices as slice (slice.material)}
        <li>
          <span class="pp-w-caption">{materialLabel(slice.material)}</span>
          <span class="material__bar" aria-hidden="true">
            <span style="width: {Math.max(2, slice.share)}%"></span>
          </span>
          <span class="pp-w-value">{formatPercent(slice.share, locale)}</span>
        </li>
      {/each}
    </ul>
  {/if}
{/if}

<style>
  .summary {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--pp-space-3);
    min-height: 0;
  }

  .summary__main {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .summary__stats {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    text-align: right;
    flex: none;
  }

  .summary__stats > div {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 1px;
  }

  dd {
    margin: 0;
  }

  [data-density='wide'] .summary__stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, auto));
    gap: var(--pp-space-4);
    align-items: end;
  }

  .materials {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-height: 0;
    overflow: hidden;
  }

  .materials li {
    display: grid;
    grid-template-columns: 42px minmax(0, 1fr) 46px;
    align-items: center;
    gap: var(--pp-space-2);
  }

  .material__bar {
    display: block;
    height: 3px;
    background: var(--pp-line);
    overflow: hidden;
  }

  .material__bar span {
    display: block;
    height: 100%;
    background: var(--pp-ink-soft);
  }

  .materials .pp-w-value {
    text-align: right;
  }
</style>
