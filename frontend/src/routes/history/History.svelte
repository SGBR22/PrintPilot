<script lang="ts">
  /** «История»: журнал с обложками моделей, активность и итоги за период. */
  import { labHref } from '$app/router';
  import type { JobResult, PrintHistory, PrintInbox, PrintJob } from '$lib/api/client';
  import { getHistory, getPrintInbox } from '$lib/api/client';
  import type { LocaleCode } from '$lib/api/types';
  import { formatDate, formatNumber, formatPercent } from '$lib/format';
  import { failureShare, gramsText, jobGrams, jobTime } from '$lib/history/format';
  import { activity, daysAgo, groupByDay } from '$lib/history/journal';
  import type { Bucket, Day } from '$lib/history/journal';
  import JobCover from '$lib/history/JobCover.svelte';
  import JobDialog from '$lib/history/JobDialog.svelte';
  import Result from '$lib/history/Result.svelte';
  import { t } from '$lib/i18n';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { revision } from '$lib/stores/changes.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import Button from '$lib/ui/Button.svelte';

  const PERIODS = [7, 30, 90, 365, null] as const;
  const RESULTS: JobResult[] = ['finished', 'failed', 'cancelled', 'unknown'];
  const REFRESH_MS = 30_000;

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const printers = $derived(printersState.snapshots.map((snapshot) => snapshot.printer));

  let days = $state<number | null>(30);
  let printerId = $state('');
  let result = $state<JobResult | ''>('');
  let history = $state<PrintHistory | null>(null);
  let failed = $state(false);
  let attempt = $state(0);
  let openId = $state<string | null>(null);
  let projects = $state<PrintInbox['projects']>({});

  const items = $derived(history?.items ?? []);
  const running = $derived(items.filter((job) => job.result === 'running'));
  const groups = $derived(groupByDay(items.filter((job) => job.result !== 'running')));
  const bars = $derived(activity(items, days, new Date()));
  const peak = $derived(Math.max(...bars.map((bar) => bar.seconds), 1));
  const opened = $derived(items.find((job) => job.id === openId));

  $effect(() => startPrinterStream());
  $effect(() => {
    if (!spoolsState.loaded && spoolsState.status === 'idle') void loadSpools();
  });

  $effect(() => {
    void [attempt, revision('history')];
    const filter = {
      ...(days ? { days } : {}),
      ...(printerId ? { printerId } : {}),
      ...(result ? { result } : {}),
    };
    // Ответ на прежний отбор не должен перекрыть новый.
    let current = true;
    const load = async (): Promise<void> => {
      try {
        const next = await getHistory(filter);
        if (!current) return;
        history = next;
        failed = false;
      } catch {
        if (current) failed = true;
      }
    };
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => {
      current = false;
      clearInterval(timer);
    };
  });

  // Проекты — дополнение: без них журнал показывается как обычно.
  $effect(() => {
    void [revision('history'), revision('lab')];
    let current = true;
    getPrintInbox().then((inbox) => current && (projects = inbox.projects), () => {});
    return () => (current = false);
  });

  function dayTitle(day: Day): string {
    const ago = daysAgo(day.date, new Date());
    if (ago === 0) return t('history.today');
    if (ago === 1) return t('history.yesterday');
    return formatDate(day.date.toISOString(), locale);
  }

  function dayTotal(day: Day): string {
    const grams = day.jobs.reduce((sum, job) => sum + (jobGrams(job) ?? 0), 0);
    const count = `${t('history.total.jobs')}: ${day.jobs.length}`;
    return grams > 0 ? `${count} · ${gramsText(grams, locale)}` : count;
  }

  function barTitle(bar: Bucket): string {
    const from = formatDate(bar.from.toISOString(), locale);
    const to = formatDate(new Date(bar.to.getTime() - 1).toISOString(), locale);
    return from === to ? from : `${from} – ${to}`;
  }

  function clock(job: PrintJob): string {
    return new Date(job.started_at).toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
  }

  function grams(job: PrintJob): string {
    const value = jobGrams(job);
    return value === null ? '—' : `${job.estimated ? '≈ ' : ''}${gramsText(value, locale)}`;
  }

  /** Сколько осталось по расчёту слайсера. */
  function left(job: PrintJob): string | null {
    const rest = (job.planned_s ?? 0) - job.duration_s;
    return rest > 0 ? t('history.left', { time: jobTime(rest) }) : null;
  }
</script>

{#snippet projectLink(job: PrintJob)}
  {@const project = projects[job.id]}
  {#if project}<a class="lab-link project" href={labHref(project.id)}>{project.name}</a>{/if}
{/snippet}

{#snippet strip(job: PrintJob)}
  <!-- Лента пластика: длина куска — доля филамента в печати. -->
  <span class="strip" aria-hidden="true">
    {#each job.filaments as filament, index (index)}
      <i style:flex-grow={filament.grams ?? filament.meters ?? 1} style:background={filament.color_hex ?? 'var(--pp-ink-muted)'}></i>
    {/each}
  </span>
{/snippet}

<div class="pp-page history">
  <header class="pp-page__header">
    <span class="pp-label">{t('history.kicker')}</span>
    <h1 class="pp-page__title">{t('history.title')}</h1>
    <p class="pp-page__subtitle">{t('history.subtitle')}</p>
  </header>

  <div class="filters">
    <div class="periods" role="radiogroup" aria-label={t('history.filter.period')}>
      {#each PERIODS as period (period)}
        <button type="button" role="radio" aria-checked={days === period} class:active={days === period} onclick={() => (days = period)}>
          {period === null ? t('history.all.period') : period === 365 ? t('history.year') : t('history.days', { days: period })}
        </button>
      {/each}
    </div>
    <select bind:value={printerId} aria-label={t('history.filter.printer')}>
      <option value="">{t('history.all.printers')}</option>
      {#each printers as printer (printer.id)}<option value={printer.id}>{printer.name}</option>{/each}
    </select>
    <select bind:value={result} aria-label={t('history.filter.result')}>
      <option value="">{t('history.all.results')}</option>
      {#each RESULTS as value (value)}<option {value}>{t(`history.result.${value}`)}</option>{/each}
    </select>
  </div>

  {#if failed}
    <p class="error" role="alert">
      {t('history.failed')}
      <Button onclick={() => (attempt += 1)}>{t('history.retry')}</Button>
    </p>
  {/if}

  {#if history}
    <div class="pp-split">
    <aside class="pp-split__side">
    <section class="summary pp-enter">
      <dl>
        <div class="hero"><dt>{t('history.total.time')}</dt><dd>{jobTime(history.totals.seconds)}</dd></div>
        <div><dt>{t('history.total.jobs')}</dt><dd>{formatNumber(history.totals.jobs, locale)}</dd></div>
        <div><dt>{t('history.total.grams')}</dt><dd>{gramsText(history.totals.grams, locale)}</dd></div>
        <div><dt>{t('history.total.failed')}</dt><dd>{formatPercent(failureShare(history.totals), locale)}</dd></div>
      </dl>
      <figure>
        <figcaption>{t(days === null || days > 90 ? 'history.activity.months' : days > 30 ? 'history.activity.weeks' : 'history.activity')}</figcaption>
        <div class="bars">
          {#each bars as bar (bar.from.getTime())}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (подсказка столбика доступна с клавиатуры) -->
            <span class="column" tabindex="0" role="img" aria-label="{barTitle(bar)}: {jobTime(bar.seconds)}">
              <i style:--share={bar.seconds / peak} class:none={bar.seconds === 0}></i>
              <span class="tip"><b>{jobTime(bar.seconds)}</b>{barTitle(bar)}<br />{t('history.total.jobs')}: {bar.jobs}</span>
            </span>
          {/each}
        </div>
        <div class="axis" aria-hidden="true">
          <span>{formatDate(bars[0]?.from.toISOString(), locale)}</span>
          <span>{t('history.today')}</span>
        </div>
      </figure>
    </section>
    </aside>
    <div class="journal">

    {#each running as job (job.id)}
      <button type="button" class="live pp-enter" onclick={() => (openId = job.id)}>
        <span class="live__cover"><JobCover {job} /></span>
        <span class="live__text">
          <Result {job} />
          <span class="live__name">{job.name ?? t('history.unnamed')}</span>
          <span class="live__meta">
            {[job.printer_name, jobTime(job.duration_s), left(job), grams(job)].filter(Boolean).join(' · ')}
          </span>
          {#if job.progress > 0}
            <span class="live__track"><i style:--share={job.progress / 100}></i></span>
          {/if}
        </span>
      </button>
      {@render projectLink(job)}
    {/each}

    {#if items.length === 0}
      <p class="empty pp-muted">{t('history.empty')}</p>
    {/if}
    {#each groups as day (day.date.getTime())}
      <section class="day">
        <h2>{dayTitle(day)} <small>{dayTotal(day)}</small></h2>
        <ul>
          {#each day.jobs as job (job.id)}
            <li>
              <button type="button" class="job" onclick={() => (openId = job.id)}>
                <span class="job__cover">
                  <JobCover {job} />
                  <span class="job__result"><Result {job} /></span>
                </span>
                {@render strip(job)}
                <span class="job__text">
                  <span class="job__name" title={job.name ?? ''}>{job.name ?? t('history.unnamed')}</span>
                  <span class="job__meta">{job.printer_name} · {clock(job)}</span>
                  <span class="job__numbers"><b>{jobTime(job.duration_s)}</b><b>{grams(job)}</b></span>
                </span>
              </button>
              {@render projectLink(job)}
            </li>
          {/each}
        </ul>
      </section>
    {/each}
    {#if history.truncated}
      <p class="pp-muted">{t('history.truncated', { count: items.length })}</p>
    {/if}
    </div>
    </div>
  {/if}
</div>

{#if opened}
  {#key opened.id}<JobDialog job={opened} onclose={() => (openId = null)} />{/key}
{/if}

<style>
  .history {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-5);
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }

  .periods {
    display: flex;
    overflow: hidden;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    background: var(--pp-card, var(--pp-surface));
  }

  .periods button {
    padding: 8px 14px;
    color: var(--pp-ink-muted);
    font-size: 13px;
    white-space: nowrap;
  }

  .periods button.active {
    background: var(--pp-ink);
    color: var(--pp-surface-opaque, var(--pp-bg));
  }

  select {
    padding: 8px 12px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    background: var(--pp-surface-opaque, var(--pp-surface));
    color: var(--pp-ink);
    font: inherit;
    font-size: 13px;
  }

  .summary,
  .live,
  .job,
  .empty {
    border: var(--pp-card-border);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-card, var(--pp-surface));
    box-shadow: var(--pp-shadow);
  }

  .summary {
    display: grid;
    grid-template-columns: minmax(280px, 1fr) minmax(0, 1.5fr);
    gap: var(--pp-space-6);
    padding: var(--pp-space-5);
  }

  dl {
    display: grid;
    grid-template-columns: repeat(3, auto);
    justify-content: space-between;
    align-content: space-between;
    gap: var(--pp-space-4);
    margin: 0;
  }

  .hero {
    grid-column: 1 / -1;
  }

  dt,
  figcaption,
  .axis {
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  dd {
    margin: 2px 0 0;
    font-family: var(--pp-font-display);
    font-size: 21px;
    line-height: 1.15;
  }

  .hero dd {
    font-size: clamp(34px, 4vw, 52px);
  }

  figure {
    display: grid;
    grid-template-rows: auto minmax(96px, 1fr) auto;
    gap: 8px;
    margin: 0;
    min-width: 0;
  }

  .bars {
    display: flex;
    gap: 2px;
    border-bottom: 1px solid var(--pp-line-strong);
  }

  .column {
    position: relative;
    display: flex;
    flex: 1 1 0;
    justify-content: center;
    min-width: 0;
  }

  .column i {
    width: 100%;
    max-width: 24px;
    border-radius: 4px 4px 0 0;
    background: var(--pp-accent);
    transform: scaleY(var(--share));
    transform-origin: bottom;
    animation: grow 420ms var(--pp-ease) backwards;
    transition: opacity var(--pp-motion-fast) var(--pp-ease);
  }

  .column i.none {
    background: var(--pp-line-strong);
    transform: scaleY(0.02);
  }

  .bars:hover .column:not(:hover) i {
    opacity: 0.45;
  }

  .tip {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 50%;
    z-index: 5;
    padding: 7px 10px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface-opaque, var(--pp-surface));
    color: var(--pp-ink);
    font-size: 12px;
    white-space: nowrap;
    pointer-events: none;
    opacity: 0;
    transform: translateX(-50%);
  }

  .tip b {
    display: block;
    font-size: 14px;
  }

  /* У краёв подсказка растёт внутрь карточки. */
  .column:nth-child(-n + 3) .tip {
    left: 0;
    transform: none;
  }

  .column:nth-last-child(-n + 3) .tip {
    right: 0;
    left: auto;
    transform: none;
  }

  .column:is(:hover, :focus-visible) .tip {
    opacity: 1;
  }

  .axis {
    display: flex;
    justify-content: space-between;
  }

  .live,
  .job {
    padding: 0;
    overflow: hidden;
    color: var(--pp-ink);
    text-align: left;
    cursor: pointer;
    transition:
      transform var(--pp-motion-fast) var(--pp-ease),
      border-color var(--pp-motion-fast) var(--pp-ease);
  }

  .live:hover,
  .job:hover {
    border-color: var(--pp-accent);
    transform: translateY(-2px);
  }

  .live {
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
  }

  .live__cover {
    height: 170px;
  }

  .live__text {
    display: grid;
    justify-items: start;
    align-content: center;
    gap: 8px;
    padding: var(--pp-space-5);
  }

  .live__name {
    max-width: 100%;
    overflow: hidden;
    font-family: var(--pp-font-display);
    font-size: 26px;
    line-height: 1.2;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .live__meta,
  .job__meta {
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  .live__track {
    width: 100%;
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--pp-line);
  }

  .live__track i {
    display: block;
    height: 100%;
    background: var(--pp-accent);
    transform: scaleX(var(--share));
    transform-origin: left;
  }

  .day {
    /* Далёкие дни не рисуются, пока до них не докрутили. */
    content-visibility: auto;
    contain-intrinsic-size: auto 340px;
  }

  h2 {
    display: flex;
    align-items: baseline;
    gap: 12px;
    width: fit-content;
    margin: 0 0 var(--pp-space-3);
    padding: 6px 14px 4px;
    border-radius: var(--pp-radius-control);
    background: var(--pp-surface-opaque, var(--pp-surface));
    font-family: var(--pp-font-display);
    font-size: 19px;
  }

  h2 small {
    color: var(--pp-ink-muted);
    font-family: var(--pp-font-body, inherit);
    font-size: 13px;
    font-weight: 400;
  }

  .day ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(clamp(218px, 14vw, 270px), 1fr));
    gap: var(--pp-space-4);
    margin: 0;
    padding: 0 0 8px;
    list-style: none;
  }

  .job {
    display: grid;
    grid-template-rows: 164px 5px auto;
    width: 100%;
  }

  /* Подложка: ссылка лежит вне карточки, на фоне темы. */
  .project {
    width: fit-content;
    max-width: 100%;
    margin-top: 6px;
    padding: 2px 8px;
    border-radius: var(--pp-radius-control);
    background: var(--pp-surface-opaque, var(--pp-surface));
  }

  .job__cover {
    position: relative;
    min-height: 0;
  }

  .job__result {
    position: absolute;
    top: 10px;
    left: 10px;
  }

  .strip {
    display: flex;
    gap: 2px;
    background: var(--pp-line-strong);
  }

  .strip i {
    min-width: 6px;
    flex-basis: 0;
  }

  .job__text {
    display: grid;
    gap: 3px;
    padding: 12px 14px 14px;
    min-width: 0;
  }

  .job__name {
    overflow: hidden;
    font-size: 15px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job__numbers {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    margin-top: 6px;
    font-family: var(--pp-font-data);
    font-size: 14px;
    font-variant-numeric: tabular-nums;
  }

  .job__numbers b {
    font-weight: 500;
    white-space: nowrap;
  }

  .empty {
    margin: 0;
    padding: var(--pp-space-6);
    text-align: center;
  }

  .error {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin: 0;
    color: var(--pp-danger);
  }

  @keyframes grow {
    from {
      transform: scaleY(0);
    }
  }

  .journal {
    display: grid;
    gap: var(--pp-space-5);
  }

  @media (min-width: 1500px) {
    .summary {
      grid-template-columns: minmax(0, 1fr);
    }

    figure {
      grid-template-rows: auto 220px auto;
    }
  }

  @media (max-width: 1000px) {
    .summary {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
