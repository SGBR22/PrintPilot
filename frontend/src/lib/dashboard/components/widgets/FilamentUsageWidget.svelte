<script lang="ts">
  /** «Расход филамента»: списано по AMS за 7 или 30 дней, по материалам, со стоимостью. */
  import { getAmsUsage } from '$lib/api/client';
  import type { LocaleCode, SpoolUsage } from '$lib/api/types';
  import { usageByMaterial } from '$lib/dashboard/overview';
  import { fitSlice, observeFit } from '$lib/dashboard/fit';
  import { formatMoney, formatNumber } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';

  const PERIODS = [7, 30] as const;
  let days = $state<(typeof PERIODS)[number]>(30);
  let usage = $state<SpoolUsage[] | null>(null);
  let failed = $state(false);
  const locale = $derived(settingsState.values.locale as LocaleCode);

  $effect(() => {
    if (!spoolsState.loaded && spoolsState.status === 'idle') void loadSpools();
  });

  $effect(() => {
    const period = days;
    failed = false;
    getAmsUsage(period)
      .then((response) => (usage = response.items))
      .catch(() => (failed = true));
  });

  const rows = $derived(usage ? usageByMaterial(usage, spoolsState.items) : []);
  const total = $derived(rows.reduce((sum, row) => sum + row.grams, 0));
  const max = $derived(Math.max(1, ...rows.map((row) => row.grams)));
  // Итог по деньгам — только если у всех строк с ценой одна валюта.
  const cost = $derived.by(() => {
    const priced = rows.filter((row) => row.costMinor !== null);
    const currency = priced[0]?.currency ?? null;
    if (!currency || priced.some((row) => row.currency !== currency)) return null;
    return formatMoney(
      priced.reduce((sum, row) => sum + (row.costMinor ?? 0), 0),
      currency,
      locale,
    );
  });

  let list = $state<HTMLElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  $effect(() => (list ? observeFit(list, (count) => (fit = count)) : undefined));
  const view = $derived(fitSlice(rows, fit));
</script>

<div class="usage">
  <div class="usage__top">
    <p class="usage__total">
      <span class="usage__grams">{formatNumber(total, locale)}</span>
      <span class="usage__unit">{t('unit.grams')}</span>
      {#if cost}<span class="usage__cost">≈ {cost}</span>{/if}
    </p>
    <div class="seg" role="group" aria-label={t('overview.usage.period')}>
      {#each PERIODS as period (period)}
        <button type="button" class:is-on={period === days} aria-pressed={period === days} onclick={() => (days = period)}>
          {t('overview.usage.days', { days: period })}
        </button>
      {/each}
    </div>
  </div>

  {#if failed}
    <p class="note">{t('overview.usage.failed')}</p>
  {:else if usage && rows.length === 0}
    <p class="note">{t('overview.usage.empty')}</p>
  {:else}
    <ul class="rows" bind:this={list}>
      {#each view.shown as row (row.material)}
        <li>
          <span class="row__name">{materialLabel(row.material)}</span>
          <span class="row__bar" aria-hidden="true"><i style="width: {(row.grams / max) * 100}%"></i></span>
          <span class="row__value">{formatNumber(row.grams, locale)} {t('unit.grams')}</span>
        </li>
      {/each}
      {#if view.hidden > 0}<li class="more">{t('overview.more', { count: view.hidden })}</li>{/if}
    </ul>
  {/if}
</div>

<style>
  .usage {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .usage__top {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 8px;
  }

  .usage__total {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 4px;
    margin: 0;
  }

  .usage__grams {
    font-family: var(--pp-font-data);
    font-size: 26px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }

  .usage__unit,
  .usage__cost {
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .seg {
    display: inline-flex;
    flex: none;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    overflow: hidden;
  }

  .seg button {
    padding: 2px 8px;
    font-size: 11px;
    color: var(--pp-ink-muted);
    background: transparent;
  }

  .seg button.is-on {
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .rows {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: hidden;
  }

  .rows li:not(.more) {
    display: grid;
    grid-template-columns: minmax(0, 4.5em) 1fr auto;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }

  .row__name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row__bar {
    height: 6px;
    border-radius: var(--pp-radius-sm);
    background: var(--pp-line);
    overflow: hidden;
  }

  .row__bar i {
    display: block;
    height: 100%;
    background: var(--pp-data-1);
  }

  .row__value {
    font-family: var(--pp-font-data);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--pp-ink-muted);
  }

  .note {
    margin: auto 0;
    text-wrap: balance;
  }

  .more {
    margin: 0;
  }

  .note,
  .more {
    font-size: 13px;
    color: var(--pp-ink-muted);
  }
</style>
