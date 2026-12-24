<script lang="ts">
  /** «История»: задания всех принтеров, расход по катушкам и итоги за период. */
  import type { JobFilament, JobResult, PrintHistory } from '$lib/api/client';
  import { getHistory } from '$lib/api/client';
  import type { LocaleCode } from '$lib/api/types';
  import { formatDateTime, formatNumber, formatPercent } from '$lib/format';
  import { failureShare, gramsText, jobGrams, jobTime } from '$lib/history/format';
  import { t } from '$lib/i18n';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { spoolSerial } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import Button from '$lib/ui/Button.svelte';

  const PERIODS = [7, 30, 90, 365] as const;
  const RESULTS: JobResult[] = ['running', 'finished', 'failed', 'cancelled', 'unknown'];
  const REFRESH_MS = 30_000;

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const printers = $derived(printersState.snapshots.map((snapshot) => snapshot.printer));

  let days = $state('30');
  let printerId = $state('');
  let result = $state<JobResult | ''>('');
  let history = $state<PrintHistory | null>(null);
  let failed = $state(false);
  let attempt = $state(0);

  $effect(() => startPrinterStream());
  $effect(() => {
    if (!spoolsState.loaded && spoolsState.status === 'idle') void loadSpools();
  });

  $effect(() => {
    void attempt;
    const filter = {
      ...(days ? { days: Number(days) } : {}),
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

  function spoolLabel(filament: JobFilament): string {
    const spool = spoolsState.items.find((item) => item.id === filament.spool_id);
    if (!spool) return t('history.no_spool');
    return `${spool.manufacturer} ${spool.name} · ${spoolSerial(spool.id)}`;
  }

  function amount(filament: JobFilament): string {
    const parts: string[] = [];
    if (filament.grams !== null) parts.push(gramsText(filament.grams, locale));
    if (filament.meters !== null) {
      parts.push(t('history.meters', { value: formatNumber(filament.meters, locale) }));
    }
    return parts.join(' · ');
  }
</script>

<div class="pp-page history">
  <header class="pp-page__header">
    <span class="pp-label">{t('history.kicker')}</span>
    <h1 class="pp-page__title">{t('history.title')}</h1>
    <p class="pp-page__subtitle">{t('history.subtitle')}</p>
  </header>

  <div class="filters">
    <label>
      {t('history.filter.period')}
      <select bind:value={days}>
        {#each PERIODS as period (period)}
          <option value={String(period)}>{t('history.days', { days: period })}</option>
        {/each}
        <option value="">{t('history.all.period')}</option>
      </select>
    </label>
    <label>
      {t('history.filter.printer')}
      <select bind:value={printerId}>
        <option value="">{t('history.all.printers')}</option>
        {#each printers as printer (printer.id)}<option value={printer.id}>{printer.name}</option>{/each}
      </select>
    </label>
    <label>
      {t('history.filter.result')}
      <select bind:value={result}>
        <option value="">{t('history.all.results')}</option>
        {#each RESULTS as value (value)}<option {value}>{t(`history.result.${value}`)}</option>{/each}
      </select>
    </label>
  </div>

  {#if failed}
    <p class="error" role="alert">
      {t('history.failed')}
      <Button onclick={() => (attempt += 1)}>{t('history.retry')}</Button>
    </p>
  {/if}

  {#if history}
    <dl class="totals">
      <div><dt>{t('history.total.jobs')}</dt><dd>{formatNumber(history.totals.jobs, locale)}</dd></div>
      <div><dt>{t('history.total.time')}</dt><dd>{jobTime(history.totals.seconds)}</dd></div>
      <div><dt>{t('history.total.grams')}</dt><dd>{gramsText(history.totals.grams, locale)}</dd></div>
      <div><dt>{t('history.total.failed')}</dt><dd>{formatPercent(failureShare(history.totals), locale)}</dd></div>
    </dl>

    {#if history.items.length === 0}
      <p class="empty pp-muted">{t('history.empty')}</p>
    {:else}
      <ul class="jobs">
        {#each history.items as job (job.id)}
          {@const grams = jobGrams(job)}
          <li>
            <details>
              <summary>
                <span class="job__name" title={job.name ?? ''}>{job.name ?? t('history.unnamed')}</span>
                <span class="pp-chip job__result" data-result={job.result}>
                  {t(`history.result.${job.result}`)}{job.result === 'running' && job.progress > 0 ? ` ${job.progress}%` : ''}
                </span>
                <span class="job__meta">
                  {job.printer_name} · {formatDateTime(job.started_at, locale)} · {jobTime(job.duration_s)}
                </span>
                <span class="job__grams">{grams === null ? '—' : `${job.estimated ? '≈ ' : ''}${gramsText(grams, locale)}`}</span>
              </summary>
              <div class="job__body">
                <p class="pp-muted">
                  {t('history.started')}: {formatDateTime(job.started_at, locale)}
                  {#if job.finished_at}· {t('history.finished')}: {formatDateTime(job.finished_at, locale)}{/if}
                  {#if job.plate}· {t('history.plate', { plate: job.plate })}{/if}
                </p>
                {#if job.filaments.length === 0}
                  <p class="pp-muted">{t('history.no_filament')}</p>
                {:else}
                  <ul class="filaments">
                    {#each job.filaments as filament, index (index)}
                      <li>
                        <span
                          class="swatch"
                          style:background={filament.color_hex ?? 'transparent'}
                          aria-hidden="true"
                        ></span>
                        <span class="filament__name">
                          {filament.material?.toUpperCase() ?? '—'}
                          <span class="pp-muted">{spoolLabel(filament)}</span>
                        </span>
                        <span class="filament__amount">{amount(filament)}</span>
                      </li>
                    {/each}
                  </ul>
                {/if}
                {#if job.filament_source}
                  <p class="pp-muted">
                    {t('history.source')}: {t(`history.source.${job.filament_source}`)}{job.estimated
                      ? `, ${t('history.estimated')}`
                      : ''}
                  </p>
                {/if}
              </div>
            </details>
          </li>
        {/each}
      </ul>
      {#if history.truncated}
        <p class="pp-muted">{t('history.truncated', { count: history.items.length })}</p>
      {/if}
    {/if}
  {/if}
</div>

<style>
  .history {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-4, 16px);
  }

  .error,
  .job__body p {
    margin: 0;
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }

  .filters label {
    display: grid;
    gap: 4px;
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .filters select {
    min-width: 160px;
    padding: 8px 10px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    font: inherit;
  }

  .totals {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 12px;
    margin: 0;
  }

  .totals div,
  .jobs details,
  .empty {
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface);
  }

  .totals div {
    padding: 12px 16px;
  }

  .totals dt {
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .totals dd {
    margin: 4px 0 0;
    font-family: var(--pp-font-data);
    font-size: 24px;
    font-variant-numeric: tabular-nums;
  }

  .empty {
    margin: 0;
    padding: var(--pp-space-6);
    text-align: center;
  }

  .jobs,
  .filaments {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  summary {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px 12px;
    align-items: center;
    padding: 12px 16px;
    cursor: pointer;
    list-style: none;
  }

  summary::-webkit-details-marker {
    display: none;
  }

  .jobs details:hover {
    border-color: var(--pp-accent);
  }

  .job__name {
    font-size: 16px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job__meta {
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .job__grams,
  .filament__amount {
    font-family: var(--pp-font-data);
    font-variant-numeric: tabular-nums;
    text-align: right;
    white-space: nowrap;
  }

  .job__result {
    justify-self: end;
  }

  .job__result[data-result='finished'] {
    color: var(--pp-success);
  }

  .job__result[data-result='failed'] {
    color: var(--pp-danger);
  }

  .job__result[data-result='running'] {
    color: var(--pp-accent);
  }

  .job__body {
    display: grid;
    gap: 12px;
    padding: 12px 16px 16px;
    border-top: 1px solid var(--pp-line);
    font-size: 14px;
  }

  .filaments li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 10px;
    align-items: center;
  }

  .filament__name {
    overflow-wrap: anywhere;
  }

  .swatch {
    width: 14px;
    height: 14px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
  }

  .error {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: center;
    color: var(--pp-danger);
  }
</style>
