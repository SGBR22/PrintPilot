<script lang="ts">
  /**
   * Виджет «Состояние склада».
   *
   * Композиция построена вокруг одного числа — заполненности, — а материалы
   * показаны вертикальной «эквалайзерной» шкалой, а не списком строк.
   * Компактный вариант оставляет процент, количество и остаток, широкий
   * добавляет номинал и больше материалов.
   */

  import { onMount } from 'svelte';

  import type { LocaleCode } from '$lib/api/types';
  import { fillPercent, materialBreakdown } from '$lib/dashboard/data';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber, formatPercent, formatPercentValue } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import AnimatedNumber from '$lib/ui/AnimatedNumber.svelte';
  import { prefersReducedMotion } from '$lib/ui/motion';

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
  const visibleSlices = $derived(slices.slice(0, density === 'wide' ? 6 : 4));
  const offline = $derived(spoolsState.status === 'error');
  const loading = $derived(spoolsState.status === 'loading' && !spoolsState.loaded);

  let revealed = $state(false);
  onMount(() => {
    if (prefersReducedMotion()) {
      revealed = true;
      return;
    }
    const frame = requestAnimationFrame(() => (revealed = true));
    return () => cancelAnimationFrame(frame);
  });

  const asPercent = (value: number): string => formatPercentValue(value, locale);
  const asCount = (value: number): string => formatNumber(Math.round(value), locale);
</script>

<div class="stock" data-density={density} style="--reveal: {revealed ? 1 : 0}">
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
      <span class="pp-w-empty__mark">00</span>
      <h3>{t('dashboard.widget.stock.empty')}</h3>
      <p>{t('dashboard.widget.stock.emptyHint')}</p>
      <button type="button" class="pp-w-link" onclick={onadd}>
        + {t('dashboard.widget.quick.add')}
      </button>
    </div>
  {:else}
    <div class="stock__top">
      <div class="stock__hero">
        <span class="pp-w-caption">{t('dashboard.widget.stock.fill')}</span>
        <div class="pp-w-hero">
          <span class="pp-w-hero__num stock__percent">
            <AnimatedNumber value={fill} format={asPercent} />
          </span>
          <span class="pp-w-hero__unit">%</span>
        </div>
      </div>

      <dl class="stock__stats">
        <div>
          <dt class="pp-w-caption">{t('dashboard.widget.stock.spools')}</dt>
          <dd class="pp-w-num pp-w-num--md">
            <AnimatedNumber value={summary.count} format={asCount} />
          </dd>
        </div>
        <div>
          <dt class="pp-w-caption">{t('dashboard.widget.stock.remaining')}</dt>
          <dd class="pp-w-value">
            <AnimatedNumber value={summary.remaining_total_g} format={asCount} />
            {t('unit.grams')}
          </dd>
        </div>
        {#if density === 'wide'}
          <div>
            <dt class="pp-w-caption">{t('dashboard.widget.stock.nominal')}</dt>
            <dd class="pp-w-value pp-muted">
              <AnimatedNumber value={summary.nominal_total_g} format={asCount} />
              {t('unit.grams')}
            </dd>
          </div>
        {/if}
      </dl>
    </div>

    <SegmentedBar
      percent={fill}
      segments={density === 'compact' ? 14 : 28}
      height={4}
      label={formatPercent(fill, locale)}
    />

    {#if density !== 'compact' && visibleSlices.length > 0}
      <div class="stock__chart-block">
        <div class="stock__chart-head">
          <span class="pp-w-caption">{t('dashboard.widget.stock.distribution')}</span>
          <span class="pp-w-caption">%</span>
        </div>
        <ul class="stock__chart" aria-label={t('dashboard.widget.stock.distribution')}>
          {#each visibleSlices as slice, index (slice.material)}
            <li class="stock__col">
              <span class="stock__track" aria-hidden="true">
                <span
                  class="stock__bar"
                  style="--fill: {Math.max(0.06, slice.share / 100)}; --i: {index}"
                ></span>
              </span>
              <span class="stock__col-label">
                <span class="pp-w-caption">{materialLabel(slice.material)}</span>
                <span class="pp-w-value">{formatPercent(slice.share, locale)}</span>
              </span>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  {/if}

  <div class="pp-widget__strip" data-state={offline ? 'alert' : 'ok'}>
    <span class="pp-widget__strip-dot" aria-hidden="true"></span>
    <span>{t('dashboard.widget.stock.spools')}</span>
    <span class="pp-widget__strip-value">
      {#if offline}
        {t('dashboard.widget.offline')}
      {:else}
        {formatNumber(summary.count, locale)} · {formatNumber(summary.remaining_total_g, locale)}
        {t('unit.grams')}
      {/if}
    </span>
  </div>
</div>

<style>
  .stock {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: 1 1 auto;
    min-height: 0;
  }

  .stock__top {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--pp-space-3);
    min-width: 0;
  }

  .stock__hero {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .stock__percent {
    font-size: clamp(34px, 4.6vw, 58px);
  }

  .stock__stats {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin: 0;
    text-align: right;
    flex: none;
  }

  .stock__stats > div {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 0;
  }

  dd {
    margin: 0;
  }

  [data-density='wide'] .stock__top {
    align-items: flex-start;
  }

  [data-density='wide'] .stock__stats {
    flex-direction: row;
    gap: var(--pp-space-5);
    text-align: left;
  }

  [data-density='wide'] .stock__stats > div {
    align-items: flex-start;
  }

  .stock__chart-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex: 1 1 auto;
    min-height: 0;
    padding-top: 2px;
  }

  .stock__chart-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-2);
    padding-bottom: 4px;
    border-bottom: 1px solid var(--pp-line);
    flex: none;
  }

  .stock__chart {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    gap: var(--pp-space-3);
    align-items: end;
    flex: 1 1 auto;
    min-height: 54px;
    /* Горизонтальные штрихи превращают свободное поле в измерительную сетку. */
    background-image: repeating-linear-gradient(
      to top,
      var(--pp-line) 0 1px,
      transparent 1px 25%
    );
  }

  .stock__col {
    display: flex;
    flex-direction: column;
    gap: 4px;
    height: 100%;
    min-width: 0;
    justify-content: flex-end;
  }

  .stock__track {
    display: flex;
    align-items: flex-end;
    flex: 1 1 auto;
    min-height: 30px;
    border-bottom: 1px solid var(--pp-line-strong);
  }

  .stock__bar {
    display: block;
    width: 100%;
    height: 100%;
    background: var(--pp-ink);
    transform: scaleY(calc(var(--fill) * var(--reveal)));
    transform-origin: bottom;
    transition: transform var(--pp-motion-slow) var(--pp-ease-out);
    transition-delay: calc(var(--i) * 26ms);
    opacity: 0.86;
  }

  .stock__col:first-child .stock__bar {
    opacity: 1;
  }

  .stock__col-label {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 4px;
    min-width: 0;
    overflow: hidden;
  }

  .stock__col-label .pp-w-caption {
    font-size: 11px;
    letter-spacing: 0.1em;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .stock__col-label .pp-w-value {
    font-size: 11px;
  }

  @container (max-width: 340px) {
    .stock__col-label .pp-w-value {
      display: none;
    }

    .stock__col-label .pp-w-caption {
      overflow: visible;
    }
  }

  @container (max-width: 240px) {
    .stock__stats .pp-w-caption {
      display: none;
    }

    .stock__percent {
      font-size: 34px;
    }
  }
</style>
