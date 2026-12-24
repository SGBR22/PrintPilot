<script lang="ts">
  /** «История печати»: последние задания и расход за неделю. */
  import { routeHref } from '$app/router';
  import type { PrintHistory } from '$lib/api/client';
  import { getHistory } from '$lib/api/client';
  import type { LocaleCode } from '$lib/api/types';
  import { fitSlice, observeFit } from '$lib/dashboard/fit';
  import { formatNumber } from '$lib/format';
  import { gramsText, jobGrams, jobTime } from '$lib/history/format';
  import { t } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';

  const REFRESH_MS = 60_000;
  const locale = $derived(settingsState.values.locale as LocaleCode);
  let history = $state<PrintHistory | null>(null);
  let failed = $state(false);

  $effect(() => {
    const load = (): void => {
      getHistory({ days: 7 })
        .then((next) => {
          history = next;
          failed = false;
        })
        .catch(() => (failed = true));
    };
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => clearInterval(timer);
  });

  let list = $state<HTMLElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  $effect(() => (list ? observeFit(list, (count) => (fit = count)) : undefined));
  // Больше двух десятков строк в самый высокий виджет не помещается.
  const view = $derived(fitSlice(history?.items.slice(0, 20) ?? [], fit));
</script>

<div class="recent">
  {#if history}
    <p class="recent__top">
      <span class="recent__grams">{gramsText(history.totals.grams, locale)}</span>
      <span class="note">
        {t('history.total.jobs')}: {formatNumber(history.totals.jobs, locale)} · {t('history.week')}
      </span>
    </p>
    {#if history.items.length === 0}
      <p class="note">{t('history.empty')}</p>
    {:else}
      <ul bind:this={list}>
        {#each view.shown as job (job.id)}
          {@const grams = jobGrams(job)}
          <li>
            <a href={routeHref('history')} title={job.name ?? ''}>
              <span class="dot" data-result={job.result} aria-hidden="true"></span>
              <span class="name">{job.name ?? t('history.unnamed')}</span>
              <span class="note">
                {t(`history.result.${job.result}`)} · {jobTime(job.duration_s)}{grams === null
                  ? ''
                  : ` · ${job.estimated ? '≈ ' : ''}${gramsText(grams, locale)}`}
              </span>
            </a>
          </li>
        {/each}
        {#if view.hidden > 0}<li class="note">{t('overview.more', { count: view.hidden })}</li>{/if}
      </ul>
    {/if}
  {:else if failed}
    <p class="note">{t('history.failed')}</p>
  {/if}
</div>

<style>
  .recent {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .recent__top {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 8px;
    margin: 0;
  }

  .recent__grams {
    font-family: var(--pp-font-data);
    font-size: 26px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }

  ul {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: hidden;
  }

  a {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 1px 8px;
    color: var(--pp-ink);
    text-decoration: none;
  }

  a:hover .name {
    color: var(--pp-accent);
  }

  a .note {
    grid-column: 2;
  }

  .name,
  .note {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    font-size: 14px;
  }

  .note {
    margin: 0;
    font-size: 12px;
    color: var(--pp-ink-muted);
    font-variant-numeric: tabular-nums;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .dot[data-result='finished'] {
    background: var(--pp-success);
  }

  .dot[data-result='failed'] {
    background: var(--pp-danger);
  }

  .dot[data-result='running'] {
    background: var(--pp-accent);
  }
</style>
