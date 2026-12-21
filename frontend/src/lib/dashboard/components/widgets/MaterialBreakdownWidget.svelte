<script lang="ts">
  /**
   * Виджет «Распределение материалов».
   *
   * Показывает фактические остатки, а не номиналы: сводка отвечает на вопрос
   * «чего хватит на печать». Полоса собрана из долей и растёт при появлении,
   * наведение на сегмент подсвечивает строку легенды и наоборот.
   */

  import { onMount } from 'svelte';

  import type { LocaleCode, MaterialType } from '$lib/api/types';
  import { materialBreakdown } from '$lib/dashboard/data';
  import { fitSlice, observeFit } from '$lib/dashboard/fit';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber, formatPercent } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import { prefersReducedMotion } from '$lib/ui/motion';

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
  let list = $state<HTMLElement | null>(null);
  let fit = $state(3);
  $effect(() => (list ? observeFit(list, (count) => (fit = count)) : undefined));
  const legend = $derived(fitSlice(slices, fit));
  const totalRemaining = $derived(
    spoolsState.items.reduce((sum, spool) => sum + spool.remaining_weight_g, 0),
  );

  let hovered = $state<MaterialType | null>(null);
  let revealed = $state(false);
  onMount(() => {
    if (prefersReducedMotion()) {
      revealed = true;
      return;
    }
    const frame = requestAnimationFrame(() => (revealed = true));
    return () => cancelAnimationFrame(frame);
  });
</script>

<div class="split" data-density={density} class:is-revealed={revealed}>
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
      <span class="pp-w-empty__mark">00</span>
      <h3>{t('dashboard.widget.breakdown.empty')}</h3>
      <p>{t('dashboard.widget.breakdown.emptyHint')}</p>
      <button type="button" class="pp-w-link" onclick={onadd}>
        + {t('dashboard.widget.quick.add')}
      </button>
    </div>
  {:else}
    <div class="split__bar" role="group" aria-label={t('dashboard.widget.breakdown.total')}>
      {#each slices as slice, index (slice.material)}
        <button
          type="button"
          class="split__segment pp-mat pp-mat--{index % 6}"
          class:is-dimmed={hovered !== null && hovered !== slice.material}
          style="--share: {slice.share}; --i: {index}"
          title={`${materialLabel(slice.material)} · ${formatPercent(slice.share, locale)}`}
          aria-label={`${materialLabel(slice.material)}: ${formatPercent(slice.share, locale)}`}
          onmouseenter={() => (hovered = slice.material)}
          onmouseleave={() => (hovered = null)}
          onfocus={() => (hovered = slice.material)}
          onblur={() => (hovered = null)}
        ></button>
      {/each}
    </div>

    <ul class="split__legend" bind:this={list}>
      {#each legend.shown as slice, index (slice.material)}
        <li
          class:is-hovered={hovered === slice.material}
          onmouseenter={() => (hovered = slice.material)}
          onmouseleave={() => (hovered = null)}
        >
          <span class="split__rank">{String(index + 1).padStart(2, '0')}</span>
          <span class="split__swatch pp-mat pp-mat--{index % 6}" aria-hidden="true"></span>
          <span class="split__name">{materialLabel(slice.material)}</span>
          <span class="pp-w-value split__grams">
            {formatNumber(slice.remaining, locale)} {t('unit.grams')}
          </span>
          <span class="pp-w-value split__share">{formatPercent(slice.share, locale)}</span>
        </li>
      {/each}
      {#if legend.hidden > 0}
        <li class="split__more">{t('dashboard.widget.lowStock.more', { count: legend.hidden })}</li>
      {/if}
    </ul>

    {#if density !== 'compact'}
      <div class="split__foot">
        <span class="pp-w-caption">{t('dashboard.widget.breakdown.total')}</span>
        <span class="pp-w-value">
          {formatNumber(totalRemaining, locale)} {t('unit.grams')}
        </span>
      </div>
    {/if}
  {/if}
</div>

<style>
  .split {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    flex: 1 1 auto;
    min-height: 0;
  }

  .split__bar {
    --reveal: 0;

    display: flex;
    width: 100%;
    height: 14px;
    gap: 2px;
    flex: none;
    overflow: hidden;
  }

  .split.is-revealed .split__bar {
    --reveal: 1;
  }

  .split__segment {
    height: 100%;
    width: calc(var(--share) * 1% * var(--reveal));
    min-width: 2px;
    flex: none;
    padding: 0;
    transition: width var(--pp-motion-slow) var(--pp-ease-out),
      opacity var(--pp-motion-fast) var(--pp-ease);
    transition-delay: calc(var(--i) * 18ms);
  }

  .split__segment:hover,
  .split__segment:focus-visible {
    outline: 1px solid var(--pp-ink);
    outline-offset: 1px;
  }

  .split__segment.is-dimmed {
    opacity: 0.45;
  }

  .split__legend {
    display: flex;
    flex-direction: column;
    gap: 3px;
    flex: 1 1 auto;
    min-height: 0;
    overflow: hidden;
  }

  .split__legend li {
    display: grid;
    grid-template-columns: 16px 10px minmax(0, 1fr) auto 44px;
    align-items: center;
    gap: var(--pp-space-2);
    padding: 1px 0;
    transition: background var(--pp-motion-fast) var(--pp-ease),
      box-shadow var(--pp-motion-fast) var(--pp-ease);
  }

  .split__legend li.split__more {
    display: block;
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .split__legend li.is-hovered {
    background: var(--pp-surface-2);
    box-shadow: inset 2px 0 0 var(--pp-accent);
  }

  .split__rank {
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
    font-variant-numeric: tabular-nums;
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

  @container (max-width: 260px) {
    .split__grams {
      display: none;
    }

    .split__legend li {
      grid-template-columns: 14px 10px minmax(0, 1fr) 40px;
    }
  }
</style>
