<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import { duration, etaTime, percent, segments, stageLabel, stateLabel } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();
  const telemetry = $derived(snapshot.telemetry);
  const progress = $derived(telemetry.progress_percent);
  const active = $derived(
    ['RUNNING', 'PREPARE', 'PAUSE'].includes((telemetry.state ?? '').toUpperCase()),
  );
  const preparing = $derived((telemetry.state ?? '').toUpperCase() === 'PREPARE');
  const layers = $derived(
    telemetry.total_layers ? `${telemetry.current_layer ?? 0} / ${telemetry.total_layers}` : '—',
  );
  const stage = $derived(stageLabel(telemetry.stage));
  const state = $derived(stateLabel(telemetry.state));
  const live = $derived(active && !preparing);
  const circumference = 2 * Math.PI * 34;
  const dash = $derived((circumference * (progress ?? 0)) / 100);
</script>

<div class="job" class:is-live={live}>
  <div class="job__ring">
    <svg viewBox="0 0 96 96" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow={progress ?? 0} aria-label={t('printers.progress')}>
      <circle class="job__ticks" cx="48" cy="48" r="44" />
      <circle class="job__track" cx="48" cy="48" r="34" />
      <circle class="job__value" cx="48" cy="48" r="34" style="stroke-dasharray: {dash} {circumference}" />
    </svg>
    <strong class="job__percent">{percent(progress)}</strong>
  </div>
  <div class="job__meta">
    <div class="job__topline">
      <span class="pp-label">{t('printers.state')}</span>
      {#if live}<span class="job__live"><i></i>{t('printers.job_live')}</span>{/if}
    </div>
    <strong class="job__state">{state}</strong>
    <div class="job__chips">
      {#if preparing && telemetry.prepare_percent !== null}
        <span class="job__stage is-prepare">{t('printers.prepare_progress')} {percent(telemetry.prepare_percent ?? null)}</span>
      {:else if stage && stage !== state}
        <span class="job__stage">{stage}</span>
      {/if}
    </div>
    <span class="job__file" title={telemetry.job ?? ''}>{telemetry.job ?? t('printers.job_none')}</span>
    <div class="job__segments" aria-hidden="true">
      {#each segments(progress) as filled, index (index)}
        <span class:filled={filled} style="transition-delay: {index * 12}ms"></span>
      {/each}
    </div>
    <dl class="job__stats">
      <div>
        <dt>{t('printers.remaining')}</dt>
        <dd>{active ? duration(telemetry.remaining_minutes) : '—'}</dd>
      </div>
      <div>
        <dt>{t('printers.eta')}</dt>
        <dd>{active ? etaTime(telemetry.remaining_minutes) : '—'}</dd>
      </div>
      <div>
        <dt>{t('printers.layers')}</dt>
        <dd>{layers}</dd>
      </div>
      <div>
        <dt>{t('printers.speed')}</dt>
        <dd>{percent(telemetry.speed_percent)}</dd>
      </div>
    </dl>
  </div>
</div>

<style>
  .job {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    height: 100%;
    min-width: 0;
    padding: 2px 0;
    background-image:
      linear-gradient(var(--pp-line) 1px, transparent 1px),
      linear-gradient(90deg, var(--pp-line) 1px, transparent 1px);
    background-size: 22px 22px;
    background-position: -1px -1px;
  }

  .job::before {
    content: '';
    position: absolute;
    inset: 0;
    background: var(--pp-surface);
    opacity: 0.86;
    pointer-events: none;
  }

  .job > * {
    position: relative;
    z-index: 1;
  }

  .job__ring {
    position: relative;
    width: 92px;
    height: 92px;
    flex: none;
  }

  .job__ring svg {
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }

  .job__ticks,
  .job__track,
  .job__value {
    fill: none;
  }

  .job__ticks {
    stroke: var(--pp-line);
    stroke-width: 1;
    stroke-dasharray: 0.5 3.5;
  }

  .job__track,
  .job__value {
    stroke-width: 5;
  }

  .job__track {
    stroke: var(--pp-line);
  }

  .job__value {
    stroke: var(--pp-accent);
    stroke-linecap: round;
    transition: stroke-dasharray var(--pp-motion-base) var(--pp-ease);
  }

  .job.is-live .job__value {
    animation: breathe 3.6s ease-in-out infinite;
  }

  .job__percent {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font-family: var(--pp-font-display);
    font-size: 17px;
    font-variant-numeric: tabular-nums;
  }

  .job__meta {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    flex: 1;
  }

  .job__topline {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-2);
  }

  .job__live {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-accent);
  }

  .job__live i {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--pp-accent);
    animation: pulse 1.8s ease-in-out infinite;
  }

  .job__state {
    font-family: var(--pp-font-data);
    font-size: 15px;
    letter-spacing: 0.04em;
  }

  .job__chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    min-height: 14px;
  }

  .job__file {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .job__segments {
    display: grid;
    grid-template-columns: repeat(20, 1fr);
    gap: 2px;
    margin-block: 2px;
  }

  .job__segments span {
    height: 6px;
    background: var(--pp-line);
    transition: background-color var(--pp-motion-base) var(--pp-ease);
  }

  .job__segments .filled {
    background: var(--pp-accent);
  }

  .job__stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(100px, 1fr));
    gap: 4px var(--pp-space-2);
    margin: 0;
  }

  .job__stats div {
    display: flex;
    flex-direction: column;
    min-width: 0;
    white-space: nowrap;
  }

  .job__stats dt {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
  }

  .job__stats dd {
    margin: 0;
    font-family: var(--pp-font-data);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .job__stage {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    border: 1px solid var(--pp-line);
    padding: 1px 5px;
  }

  .job__stage.is-prepare {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  @keyframes pulse {
    0%, 100% { opacity: 0.3; }
    50% { opacity: 1; }
  }

  @keyframes breathe {
    0%, 100% { opacity: 0.82; }
    50% { opacity: 1; }
  }

  @container (max-width: 260px) {
    .job {
      flex-direction: column;
      align-items: flex-start;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .job__value,
    .job__segments span {
      transition: none;
      animation: none;
    }
    .job__live i {
      animation: none;
    }
  }
</style>
