<script lang="ts">
  /**
   * Сегментированная шкала заполнения.
   *
   * Сегменты, а не плавная заливка: так индикатор читается как шкала
   * устройства, и разница между 71 % и 74 % видна без подписи.
   */

  let {
    percent,
    segments = 24,
    tone = 'ink',
    height = 4,
    label,
  }: {
    percent: number;
    segments?: number;
    tone?: 'ink' | 'accent' | 'muted';
    height?: number;
    label?: string;
  } = $props();

  const safe = $derived(Number.isFinite(percent) ? Math.min(100, Math.max(0, percent)) : 0);
  const filled = $derived(Math.round((safe / 100) * segments));
</script>

<div
  class="bar"
  data-tone={tone}
  style="--segments: {segments}; --bar-height: {height}px"
  role="img"
  aria-label={label}
>
  {#each Array(segments) as _, index (index)}
    <span class="bar__segment" class:is-filled={index < filled}></span>
  {/each}
</div>

<style>
  .bar {
    display: grid;
    grid-template-columns: repeat(var(--segments), minmax(0, 1fr));
    gap: 2px;
    width: 100%;
    flex: none;
  }

  .bar__segment {
    height: var(--bar-height);
    background: var(--pp-line-strong);
    opacity: 0.35;
    transition: background var(--pp-transition), opacity var(--pp-transition);
  }

  .bar__segment.is-filled {
    background: var(--pp-ink);
    opacity: 1;
  }

  .bar[data-tone='accent'] .bar__segment.is-filled {
    background: var(--pp-accent);
  }

  .bar[data-tone='muted'] .bar__segment.is-filled {
    background: var(--pp-ink-soft);
  }
</style>
