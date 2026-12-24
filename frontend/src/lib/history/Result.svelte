<script lang="ts">
  /** Итог печати: значок и подпись, цвет — только в помощь. */
  import type { PrintJob } from '$lib/api/client';
  import { t } from '$lib/i18n';

  let { job }: { job: PrintJob } = $props();

  const MARKS = { running: '▶', finished: '✓', failed: '!', cancelled: '×', unknown: '?' } as const;
</script>

<span class="result" data-result={job.result}>
  <i aria-hidden="true">{MARKS[job.result]}</i>
  {t(`history.result.${job.result}`)}{job.result === 'running' && job.progress > 0 ? ` ${job.progress}%` : ''}
</span>

<style>
  .result {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px 3px 4px;
    border: 1px solid var(--pp-line);
    border-radius: 999px;
    background: var(--pp-surface-opaque, var(--pp-surface));
    color: var(--pp-ink);
    font-size: 12px;
    white-space: nowrap;
  }

  i {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--tone, var(--pp-ink-muted));
    color: var(--pp-surface-opaque, var(--pp-bg));
    font-size: 10px;
    font-style: normal;
    font-weight: 700;
    line-height: 1;
  }

  [data-result='finished'] {
    --tone: var(--pp-success);
  }

  [data-result='failed'] {
    --tone: var(--pp-danger);
  }

  [data-result='running'] {
    --tone: var(--pp-accent);
  }
</style>
