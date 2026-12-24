<script lang="ts">
  /** «Текущие печати»: задания всех принтеров, раньше заканчивающиеся — сверху. */
  import { printerHref } from '$app/router';
  import { activeJobs } from '$lib/dashboard/overview';
  import { fitSlice, observeFit } from '$lib/dashboard/fit';
  import { t } from '$lib/i18n';
  import { duration, etaTime, percent } from '$lib/printers/format';
  import { printersState } from '$lib/printers/store.svelte';

  const jobs = $derived(activeJobs(printersState.snapshots));
  let list = $state<HTMLElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  $effect(() => (list ? observeFit(list, (count) => (fit = count)) : undefined));
  const view = $derived(fitSlice(jobs, fit));
</script>

{#if jobs.length === 0}
  <p class="empty">{t('overview.no_jobs')}</p>
{:else}
  <ul class="jobs" class:is-roomy={jobs.length === 1} bind:this={list}>
    {#each view.shown as snapshot (snapshot.printer.id)}
      {@const tm = snapshot.telemetry}
      <li>
        <a class="job" href={printerHref(snapshot.printer.id)}>
          <span class="job__top">
            <span class="job__name">{snapshot.printer.name}</span>
            <span class="job__pct">{percent(tm.progress_percent)}</span>
          </span>
          <span class="job__file" title={tm.job ?? ''}>{tm.job ?? '—'}</span>
          <span class="bar" aria-hidden="true"><i style="width: {tm.progress_percent ?? 0}%"></i></span>
          <span class="job__meta">
            {t('overview.left', { time: duration(tm.remaining_minutes) })}
            · {etaTime(tm.remaining_minutes)}
            {#if tm.total_layers}· {tm.current_layer ?? 0}/{tm.total_layers}{/if}
          </span>
        </a>
      </li>
    {/each}
    {#if view.hidden > 0}
      <li class="more">{t('overview.more', { count: view.hidden })}</li>
    {/if}
  </ul>
{/if}

<style>
  .jobs {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: hidden;
  }

  .job {
    display: grid;
    gap: 3px;
    padding: 6px 8px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    color: var(--pp-ink);
    text-decoration: none;
  }

  .job:hover {
    border-color: var(--pp-accent);
  }

  /* Одна печать занимает всю карточку крупно. */
  .is-roomy > li {
    flex: 1;
    min-height: 0;
  }

  .is-roomy .job {
    align-content: center;
    gap: 8px;
    height: 100%;
    padding: var(--pp-space-3) var(--pp-space-4);
  }

  .is-roomy .job__name {
    font-size: 20px;
  }

  .is-roomy .job__pct {
    font-size: 30px;
    line-height: 1;
  }

  .is-roomy :is(.job__file, .job__meta) {
    font-size: 13px;
  }

  .job__top {
    display: flex;
    justify-content: space-between;
    gap: 8px;
  }

  .job__name {
    font-family: var(--pp-font-display);
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job__pct {
    font-family: var(--pp-font-data);
    font-size: 15px;
    font-variant-numeric: tabular-nums;
    color: var(--pp-accent);
  }

  .job__file,
  .job__meta {
    font-size: 11px;
    color: var(--pp-ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .bar {
    height: 4px;
    border-radius: var(--pp-radius-sm);
    background: var(--pp-line);
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
    background: var(--pp-accent);
  }

  .more,
  .empty {
    margin: 0;
    font-size: 13px;
    color: var(--pp-ink-muted);
  }
</style>
