<script lang="ts">
  /** Паспорт печати: картинка, время против расчёта, расход по катушкам, файл. */
  import type { JobFilament, PrintJob } from '$lib/api/client';
  import { exportJobFile } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { LocaleCode } from '$lib/api/types';
  import { device } from '$lib/device';
  import { formatDateTime, formatNumber } from '$lib/format';
  import { t } from '$lib/i18n';
  import { spoolSerial } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { spoolsState } from '$lib/stores/spools.svelte';
  import Button from '$lib/ui/Button.svelte';

  import { gramsText, jobTime } from './format';
  import { planDelta } from './journal';
  import JobCover from './JobCover.svelte';
  import JobProject from './JobProject.svelte';
  import Result from './Result.svelte';

  let { job, onclose }: { job: PrintJob; onclose: () => void } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const delta = $derived(planDelta(job));
  const longest = $derived(Math.max(job.duration_s, job.planned_s ?? 0, 1));

  let dialog: HTMLDialogElement;
  let saving = $state(false);
  let saved = $state<string | null>(null);
  let error = $state<string | null>(null);

  $effect(() => dialog.showModal());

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

  async function saveFile(): Promise<void> {
    saving = true;
    error = null;
    try {
      if (device.saveFile) {
        const name = `${(job.name ?? 'print').replace(/[\\/:*?"<>|]/g, '_').replace(/\.(gcode\.)?3mf$/i, '')}.gcode.3mf`;
        await device.saveFile(`/history/${encodeURIComponent(job.id)}/file`, name);
        saved = name;
      } else saved = (await exportJobFile(job.id)).path;
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      saving = false;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions (Esc закрывает сам dialog) -->
<dialog
  bind:this={dialog}
  aria-labelledby="job-title"
  {onclose}
  onclick={(event) => event.target === dialog && dialog.close()}
>
  <div class="passport">
    <div class="picture"><JobCover {job} /></div>
    <div class="facts">
      <header>
        <Result {job} />
        <h2 id="job-title">{job.name ?? t('history.unnamed')}</h2>
        <p class="pp-muted">
          {job.printer_name}{job.plate ? ` · ${t('history.plate', { plate: job.plate })}` : ''}
        </p>
      </header>

      <dl class="when">
        <div><dt>{t('history.started')}</dt><dd>{formatDateTime(job.started_at, locale)}</dd></div>
        {#if job.finished_at}
          <div><dt>{t('history.finished')}</dt><dd>{formatDateTime(job.finished_at, locale)}</dd></div>
        {/if}
      </dl>

      <div class="race">
        <span>{t('history.fact')}</span>
        <i style:--share={job.duration_s / longest}></i>
        <b>{jobTime(job.duration_s)}</b>
        {#if job.planned_s}
          <span>{t('history.plan')}</span>
          <i class="plan" style:--share={job.planned_s / longest}></i>
          <b>{jobTime(job.planned_s)}</b>
        {/if}
      </div>
      {#if delta !== null && Math.abs(delta) >= 60}
        <p class="pp-muted">
          {t(delta > 0 ? 'history.slower' : 'history.faster', { time: jobTime(Math.abs(delta)) })}
        </p>
      {/if}

      {#if job.filaments.length === 0}
        <p class="pp-muted">{t('history.no_filament')}</p>
      {:else}
        <ul>
          {#each job.filaments as filament, index (index)}
            <li>
              <span class="swatch" style:background={filament.color_hex ?? 'transparent'} aria-hidden="true"></span>
              <span class="filament">
                {filament.material?.toUpperCase() ?? '—'}
                <small class="pp-muted">{spoolLabel(filament)}</small>
              </span>
              <span class="amount">{amount(filament)}</span>
            </li>
          {/each}
        </ul>
        {#if job.filament_source}
          <p class="pp-muted">
            {t('history.source')}: {t(`history.source.${job.filament_source}`)}{job.estimated
              ? `, ${t('history.estimated')}`
              : ''}
          </p>
        {/if}
      {/if}

      <JobProject {job} />

      {#if saved}<p class="saved" role="status">{t('history.saved', { path: saved })}</p>{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <footer>
        {#if job.has_file}
          <Button disabled={saving} onclick={() => void saveFile()}>{t('history.save_file')}</Button>
        {/if}
        <Button variant="solid" onclick={() => dialog.close()}>{t('history.close')}</Button>
      </footer>
    </div>
  </div>
</dialog>

<style>
  dialog {
    width: min(880px, calc(100vw - 48px));
    max-height: calc(100vh - 48px);
    margin: auto;
    padding: 0;
    overflow: auto;
    border: var(--pp-card-border);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface-opaque, var(--pp-surface));
    color: var(--pp-ink);
    box-shadow: var(--pp-shadow-hover);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.55);
  }

  .passport {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr);
  }

  .picture {
    min-height: 320px;
  }

  .facts {
    display: grid;
    align-content: start;
    gap: var(--pp-space-4);
    padding: var(--pp-space-5);
    font-size: 14px;
  }

  header {
    display: grid;
    justify-items: start;
    gap: 8px;
  }

  h2 {
    margin: 0;
    font-family: var(--pp-font-display);
    font-size: 24px;
    line-height: 1.15;
    overflow-wrap: anywhere;
  }

  p,
  dl,
  dd,
  ul {
    margin: 0;
    padding: 0;
  }

  .when {
    display: grid;
    gap: 4px;
  }

  .when div {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }

  dt,
  .race span {
    color: var(--pp-ink-muted);
  }

  .race {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 6px 12px;
  }

  .race i {
    height: 8px;
    border-radius: 0 4px 4px 0;
    background: var(--pp-accent);
    transform: scaleX(var(--share));
    transform-origin: left;
  }

  .race .plan {
    background: var(--pp-ink-muted);
  }

  .race b,
  .amount {
    font-family: var(--pp-font-data);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    text-align: right;
    white-space: nowrap;
  }

  ul {
    display: grid;
    gap: 10px;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
  }

  .swatch {
    width: 22px;
    height: 22px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
  }

  small {
    display: block;
    font-size: 13px;
    overflow-wrap: anywhere;
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 10px;
  }

  .saved {
    overflow-wrap: anywhere;
    user-select: text;
  }

  .error {
    color: var(--pp-danger);
  }

  @media (max-width: 760px) {
    .passport {
      grid-template-columns: minmax(0, 1fr);
    }

    .picture {
      min-height: 0;
      height: 240px;
    }
  }
</style>
