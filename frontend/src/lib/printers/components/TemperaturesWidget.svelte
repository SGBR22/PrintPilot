<script lang="ts">
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import { temperature } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();
  const telemetry = $derived(snapshot.telemetry);

  interface Gauge {
    key: string;
    label: string;
    actual: number | null;
    target: number | null;
  }

  const gauges = $derived.by<Gauge[]>(() => {
    const list: Gauge[] = [
      {
        key: 'nozzle',
        label: t('printers.nozzle'),
        actual: telemetry.nozzle_celsius,
        target: telemetry.nozzle_target_celsius,
      },
      {
        key: 'bed',
        label: t('printers.bed'),
        actual: telemetry.bed_celsius,
        target: telemetry.bed_target_celsius,
      },
    ];
    if (telemetry.chamber_celsius !== null) {
      list.push({
        key: 'chamber',
        label: t('printers.chamber'),
        actual: telemetry.chamber_celsius,
        target: null,
      });
    }
    return list;
  });

  const level = (gain: Gauge) => {
    const scale = Math.max(120, gain.target ?? 0, gain.actual ?? 0);
    return Math.min(100, Math.max(0, ((gain.actual ?? 0) / scale) * 100));
  };
</script>

<div class="temps">
  {#each gauges as gain (gain.key)}
    <article class="temps__item">
      <span class="pp-label">{gain.label}</span>
      <strong>{temperature(gain.actual)}</strong>
      <span class="temps__target">
        {gain.target === null ? '—' : `→ ${temperature(gain.target)}`}
      </span>
      <div class="temps__bar" aria-hidden="true">
        <span style="width: {level(gain)}%"></span>
      </div>
    </article>
  {/each}
</div>

<style>
  .temps {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(0, 1fr));
    gap: var(--pp-space-3);
    height: 100%;
  }

  .temps__item {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .temps__item strong {
    font-family: var(--pp-font-mono);
    font-size: clamp(16px, 3cqw, 24px);
    font-variant-numeric: tabular-nums;
    font-weight: 500;
  }

  .temps__target {
    font-family: var(--pp-font-mono);
    font-size: var(--pp-text-small);
    color: var(--pp-ink-muted);
  }

  .temps__bar {
    margin-block-start: auto;
    height: 3px;
    background: var(--pp-line);
  }

  .temps__bar span {
    display: block;
    height: 100%;
    background: var(--pp-accent);
    transition: width var(--pp-motion-base) var(--pp-ease);
  }
</style>
