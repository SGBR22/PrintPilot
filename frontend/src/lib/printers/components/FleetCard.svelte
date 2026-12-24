<script lang="ts">
  /** Карточка принтера: обложка печати, прогресс, нагрев и катушки в AMS. */
  import type { PrintJob } from '$lib/api/client';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import type { LocaleCode } from '$lib/api/types';
  import { formatDate } from '$lib/format';
  import JobCover from '$lib/history/JobCover.svelte';
  import { t } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';

  import { connectionLabel, duration, etaTime, isPrinting, linkProblem, stateLabel, temperature } from '../format';

  let {
    snapshot,
    job,
    onopen,
    onedit,
    ondelete,
  }: {
    snapshot: PrinterSnapshot;
    /** Последнее задание из истории: обложка и подпись. */
    job?: PrintJob;
    onopen: () => void;
    onedit: () => void;
    ondelete: () => void;
  } = $props();

  const telemetry = $derived(snapshot.telemetry);
  const connected = $derived(snapshot.connection === 'connected');
  const printing = $derived(isPrinting(snapshot));
  const progress = $derived(telemetry.progress_percent ?? 0);
  const locale = $derived(settingsState.values.locale as LocaleCode);
  const trays = $derived((telemetry.ams?.units ?? []).flatMap((unit) => unit.trays.map((tray) => ({ ...tray, unit: unit.index }))));
  const limits = $derived(snapshot.capabilities.limits);
  const heat = $derived([
    { label: t('printers.nozzle'), now: telemetry.nozzle_celsius, target: telemetry.nozzle_target_celsius, max: limits.nozzle_max },
    { label: t('printers.bed'), now: telemetry.bed_celsius, target: telemetry.bed_target_celsius, max: limits.bed_max },
    ...(telemetry.chamber_celsius === null ? [] : [{ label: t('printers.chamber'), now: telemetry.chamber_celsius, target: null, max: 80 }]),
  ]);
  let confirming = $state(false);

  const share = (value: number | null, max: number) => Math.min(1, Math.max(0, (value ?? 0) / (max || 1)));
</script>

<article class="fleet-card" class:is-offline={!connected}>
  <button type="button" class="main" onclick={onopen}>
    <span class="cover" class:is-idle={!printing}>
      {#if job}
        <JobCover {job} />
      {:else}
        <span class="frame" aria-hidden="true" class:is-open={/^(A1|P1P)/i.test(snapshot.printer.model ?? '')}></span>
      {/if}
      {#if printing}<span class="layers" aria-hidden="true" style:--share={progress / 100}></span>{/if}
    </span>

    <span class="body">
      <span class="top">
        <strong>{snapshot.printer.name}</strong>
        <span class="state" data-tone={!connected ? 'off' : telemetry.state === 'FAILED' ? 'bad' : printing ? 'live' : 'ok'}>
          <i></i>{connected ? stateLabel(telemetry.state) : t('overview.status.offline')}
        </span>
      </span>
      <span class="muted">{connectionLabel(snapshot)}{snapshot.printer.model ? ` · ${snapshot.printer.model}` : ''}</span>

      {#if printing}
        <span class="progress"><b>{Math.round(progress)}<small>%</small></b><span class="name">{telemetry.job ?? '—'}</span></span>
        <span class="track" aria-hidden="true"><i style:--share={progress / 100}></i></span>
        <span class="facts">
          <span><small>{t('printers.left')}</small>{duration(telemetry.remaining_minutes)}</span>
          <span><small>{t('printers.eta')}</small>{etaTime(telemetry.remaining_minutes)}</span>
          {#if telemetry.total_layers}
            <span><small>{t('printers.layer')}</small>{telemetry.current_layer ?? 0} / {telemetry.total_layers}</span>
          {/if}
        </span>
      {:else if linkProblem(snapshot)}
        <span class="problem">{linkProblem(snapshot)}</span>
      {/if}
      {#if !printing && job}
        <span class="last">
          <small>{t('printers.last_print')}</small>
          <span class="name">{job.name ?? t('history.unnamed')}</span>
          <span class="muted">{t(`history.result.${job.result}`)} · {formatDate(job.started_at, locale)}</span>
        </span>
      {/if}
    </span>
  </button>

  {#if connected}
    <div class="heat">
      {#each heat as item (item.label)}
        <div>
          <span class="muted">{item.label}</span>
          <b>{temperature(item.now)}</b>
          <span class="track" aria-hidden="true">
            <i style:--share={share(item.now, item.max)}></i>
            {#if item.target}<u style:left="{share(item.target, item.max) * 100}%"></u>{/if}
          </span>
        </div>
      {/each}
    </div>
  {/if}
  {#if trays.length > 0}
    <ul class="trays" aria-label="AMS">
      {#each trays as tray (`${tray.unit}-${tray.slot}`)}
        <li class:is-active={tray.active} style:--tray={tray.color ?? 'transparent'}>
          <i aria-hidden="true"></i>{tray.material ?? '—'}
          {#if tray.remaining_percent !== null}<small>{tray.remaining_percent}%</small>{/if}
        </li>
      {/each}
    </ul>
  {/if}

  <footer class="fleet-card__foot">
    <button type="button" class="ghost" onclick={onopen}>{t('printers.open')}</button>
    <button type="button" class="ghost" onclick={onedit}>{t('printers.edit')}</button>
    {#if confirming}
      <button type="button" class="ghost is-danger" onclick={ondelete}>{t('printers.confirm_delete')}</button>
      <button type="button" class="ghost" onclick={() => (confirming = false)}>{t('printers.cancel')}</button>
    {:else}
      <button type="button" class="ghost is-danger" onclick={() => (confirming = true)}>{t('printers.delete')}</button>
    {/if}
  </footer>
</article>

<style>
  .fleet-card {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-4);
    min-width: 0;
    padding: var(--pp-space-4);
    border: var(--pp-card-border);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-card, var(--pp-surface));
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
    transition: border-color var(--pp-transition), transform var(--pp-transition);
  }

  .fleet-card:hover {
    border-color: var(--pp-line-strong);
    transform: translateY(-2px);
  }

  .main {
    display: grid;
    grid-template-columns: minmax(160px, 38%) minmax(0, 1fr);
    gap: var(--pp-space-5);
    width: 100%;
    text-align: start;
  }

  .cover {
    position: relative;
    display: grid;
    place-items: center;
    min-height: clamp(220px, 30vh, 340px);
    overflow: hidden;
    border-radius: var(--pp-radius);
    background: var(--pp-surface-2);
  }

  .cover > :global(.cover) {
    position: absolute;
    inset: 0;
  }

  .is-offline .cover {
    filter: grayscale(0.8);
    opacity: 0.6;
  }

  /* Деталь растёт снизу вверх вместе с печатью: ненапечатанное притушено. */
  .layers {
    position: absolute;
    inset: 0;
    background: var(--pp-bg);
    opacity: 0.62;
    border-bottom: 2px solid var(--pp-accent);
    transform-origin: top;
    clip-path: inset(0 0 calc(var(--share) * 100%) 0);
    transition: clip-path 800ms var(--pp-ease);
  }

  .frame {
    position: relative;
    width: 96px;
    height: 104px;
    border: 3px solid var(--pp-ink-muted);
    border-radius: var(--pp-radius-sm);
  }

  .frame::before {
    content: '';
    position: absolute;
    inset: 16px 12px 12px;
    border: 1px solid var(--pp-ink-muted);
    border-bottom-width: 10px;
  }

  .frame.is-open {
    border-inline-start-color: transparent;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-3);
  }

  strong {
    overflow: hidden;
    font-family: var(--pp-font-display);
    font-size: 26px;
    font-weight: var(--pp-title-weight);
    line-height: 1.2;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .muted,
  small {
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  .state {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 8px;
    font-size: 14px;
  }

  .state i {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .state[data-tone='live'] i {
    background: var(--pp-accent);
  }

  .state[data-tone='ok'] i {
    background: var(--pp-success);
  }

  .state[data-tone='bad'] i {
    background: var(--pp-danger);
  }

  .progress {
    display: flex;
    align-items: baseline;
    gap: var(--pp-space-3);
    margin-top: auto;
  }

  .progress b {
    font-family: var(--pp-font-display);
    font-size: 52px;
    font-weight: var(--pp-title-weight);
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }

  .progress b small {
    margin-left: 3px;
    font-size: 20px;
  }

  .name {
    min-width: 0;
    overflow: hidden;
    font-size: 15px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track {
    position: relative;
    display: block;
    height: 6px;
    border-radius: 3px;
    background: var(--pp-line);
  }

  .track i {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    background: var(--pp-accent);
    clip-path: inset(0 calc(100% - var(--share) * 100%) 0 0 round 3px);
  }

  .track u {
    position: absolute;
    top: -3px;
    width: 2px;
    height: 12px;
    background: var(--pp-ink);
  }

  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px var(--pp-space-5);
    margin-top: 4px;
    font-size: 15px;
    font-variant-numeric: tabular-nums;
  }

  .facts small,
  .last small {
    display: block;
  }

  .problem {
    color: var(--pp-danger);
    font-size: 14px;
  }

  .last {
    display: grid;
    gap: 2px;
    margin-top: auto;
  }

  .heat {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
    gap: var(--pp-space-4);
  }

  .heat > div {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: baseline;
    gap: 6px;
  }

  .heat b {
    font-size: 15px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .heat .track {
    grid-column: 1 / -1;
    height: 4px;
  }

  .heat .track u {
    top: -3px;
    height: 10px;
  }

  .trays {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .trays li {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 11px 5px 6px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-control);
    font-size: 13px;
  }

  .trays li.is-active {
    border-color: var(--pp-accent);
  }

  .trays i {
    width: 18px;
    height: 18px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    background: radial-gradient(circle, var(--pp-surface) 0 22%, var(--tray) 26%);
  }

  .fleet-card__foot {
    display: flex;
    gap: var(--pp-space-1);
    flex-wrap: wrap;
    margin-top: auto;
    padding-block-start: var(--pp-space-3);
    border-top: 1px solid var(--pp-line);
  }

  .ghost {
    padding: 4px 10px;
    border: 1px solid var(--pp-line);
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    transition: border-color var(--pp-transition), color var(--pp-transition);
  }

  .ghost:hover {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }
</style>
