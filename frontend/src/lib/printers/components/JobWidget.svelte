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
  const circumference = 2 * Math.PI * 34;
  const dash = $derived((circumference * (progress ?? 0)) / 100);
</script>

<div class="job">
  <div class="job__ring">
    <svg viewBox="0 0 84 84" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow={progress ?? 0} aria-label={t('printers.progress')}>
      <circle class="job__track" cx="42" cy="42" r="34" />
      <circle class="job__value" cx="42" cy="42" r="34" style="stroke-dasharray: {dash} {circumference}" />
    </svg>
    <strong class="job__percent">{percent(progress)}</strong>
  </div>
  <div class="job__meta">
    <span class="pp-label">{t('printers.state')}</span>
    <strong class="job__state">{stateLabel(telemetry.state)}</strong>
    {#if preparing && telemetry.prepare_percent !== null}
      <span class="job__stage">{t('printers.prepare_progress')} {percent(telemetry.prepare_percent ?? null)}</span>
    {:else if stage}
      <span class="job__stage">{stage}</span>
    {/if}
    <span class="job__file" title={telemetry.job ?? ''}>{telemetry.job ?? t('printers.job_none')}</span>
    <div class="job__segments" aria-hidden="true">
      {#each segments(progress) as filled, index (index)}
        <span class:filled={filled}></span>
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
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    height: 100%;
    min-width: 0;
  }

  .job__ring {
    position: relative;
    width: 84px;
    height: 84px;
    flex: none;
  }

  .job__ring svg {
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }

  .job__track,
  .job__value {
    fill: none;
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

  .job__percent {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font-family: var(--pp-font-mono);
    font-size: 16px;
    font-variant-numeric: tabular-nums;
  }

  .job__meta {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    flex: 1;
  }

  .job__state {
    font-family: var(--pp-font-mono);
    font-size: 15px;
    letter-spacing: 0.04em;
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
  }

  .job__segments .filled {
    background: var(--pp-accent);
  }

  .job__stats {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--pp-space-2);
    margin: 0;
  }

  .job__stage {
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
  }

  .job__stats div {
    display: flex;
    flex-direction: column;
  }

  .job__stats dt {
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
  }

  .job__stats dd {
    margin: 0;
    font-family: var(--pp-font-mono);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  @container (max-width: 260px) {
    .job {
      flex-direction: column;
      align-items: flex-start;
    }
  }
</style>
