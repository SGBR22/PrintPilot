<script lang="ts">
  /**
   * Виджет «Распределение материалов».
   *
   * Показывает фактические остатки, а не номиналы: сводка отвечает на вопрос
   * «чего хватит на печать», а не «что когда-то купили». Полоса собрана из
   * долей, легенда расшифровывает их граммами.
   */

  import type { LocaleCode } from '$lib/api/types';
  import { materialBreakdown } from '$lib/dashboard/data';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber, formatPercent } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';

  let {
    density,
    onadd,
  }: {
    density: ContentDensity;
    onadd: () => void;
  } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const slices = $derived(materialBreakdown(spoolsState.items));
  const offline = $derived(spoolsState.status === 'error');
  const loading = $derived(spoolsState.status === 'loading' && !spoolsState.loaded);
  const visible = $derived(slices.slice(0, density === 'wide' ? 6 : density === 'compact' ? 3 : 4));
  const totalRemaining = $derived(
    spoolsState.items.reduce((sum, spool) => sum + spool.remaining_weight_g, 0),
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
{:else if slices.length === 0}
  <div class="pp-w-empty">
    <h3>{t('dashboard.widget.breakdown.empty')}</h3>
    <p>{t('dashboard.widget.breakdown.emptyHint')}</p>
    <button type="button" class="pp-w-link" onclick={onadd}>
      + {t('dashboard.widget.quick.add')}
    </button>
  </div>
{:else}
  <div class="split" data-density={density}>
    <div class="split__bar" aria-hidden="true">
      {#each slices as slice, index (slice.material)}
        <span
          class="split__segment pp-mat pp-mat--{index % 6}"
          style="width: {slice.share}%"
        ></span>
      {/each}
    </div>

    <ul class="split__legend">
      {#each visible as slice, index (slice.material)}
        <li>
          <span class="split__swatch pp-mat pp-mat--{index % 6}" aria-hidden="true"></span>
          <span class="split__name">{materialLabel(slice.material)}</span>
          <span class="pp-w-value split__grams">
            {formatNumber(slice.remaining, locale)} {t('unit.grams')}
          </span>
          <span class="pp-w-value split__share">{formatPercent(slice.share, locale)}</span>
        </li>
      {/each}
    </ul>

    {#if density !== 'compact'}
      <div class="split__foot">
        <span class="pp-w-caption">{t('dashboard.widget.breakdown.total')}</span>
        <span class="pp-w-value">
          {formatNumber(totalRemaining, locale)} {t('unit.grams')}
        </span>
      </div>
    {/if}
  </div>
{/if}

<style>
  .split {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    min-height: 0;
    flex: 1 1 auto;
    overflow: hidden;
  }

  .split__bar {
    display: flex;
    width: 100%;
    height: 10px;
    gap: 2px;
    flex: none;
    overflow: hidden;
  }

  .split__segment {
    height: 100%;
    min-width: 2px;
  }

  .split__legend {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-height: 0;
    overflow: hidden;
  }

  .split__legend li {
    display: grid;
    grid-template-columns: 10px minmax(0, 1fr) auto 44px;
    align-items: center;
    gap: var(--pp-space-2);
  }

  .split__swatch {
    width: 10px;
    height: 10px;
  }

  .split__name {
    font-size: 12px;
    color: var(--pp-ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .split__grams {
    color: var(--pp-ink-muted);
    text-align: right;
  }

  .split__share {
    text-align: right;
  }

  .split__foot {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-2);
    margin-top: auto;
    padding-top: var(--pp-space-2);
    border-top: 1px solid var(--pp-line);
    flex: none;
  }
</style>
