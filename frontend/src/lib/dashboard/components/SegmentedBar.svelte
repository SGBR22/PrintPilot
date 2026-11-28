<script lang="ts">
  /**
   * Сегментированная шкала заполнения.
   *
   * Сегменты, а не плавная заливка: индикатор читается как шкала устройства.
   * При появлении заливка идёт каскадом слева направо, при обновлении данных
   * сегменты плавно переключаются; в reduced-motion каскад отключён.
   */

  import { onMount } from 'svelte';

  import { prefersReducedMotion } from '$lib/ui/motion';

  let {
    percent,
    segments = 24,
    tone = 'ink',
    height = 4,
    label,
    marker,
  }: {
    percent: number;
    segments?: number;
    tone?: 'ink' | 'accent' | 'muted';
    height?: number;
    label?: string;
    /** Позиция вертикального маркера в процентах (например, порог). */
    marker?: number;
  } = $props();

  const safe = $derived(Number.isFinite(percent) ? Math.min(100, Math.max(0, percent)) : 0);
  const filled = $derived(Math.round((safe / 100) * segments));
  let revealed = $state(false);

  onMount(() => {
    if (prefersReducedMotion()) {
      revealed = true;
      return;
    }
    const frame = requestAnimationFrame(() => (revealed = true));
    return () => cancelAnimationFrame(frame);
  });
</script>

<div
  class="bar"
  data-tone={tone}
  style="--segments: {segments}; --bar-height: {height}px"
  role="img"
  aria-label={label}
>
  {#each Array(segments) as _, index (index)}
    <span
      class="bar__segment"
      class:is-filled={revealed && index < filled}
      style="--i: {index}"
    ></span>
  {/each}
  {#if marker !== undefined}
    <span class="bar__marker" style="left: {Math.min(100, Math.max(0, marker))}%"></span>
  {/if}
</div>

<style>
  .bar {
    position: relative;
    display: grid;
    grid-template-columns: repeat(var(--segments), minmax(0, 1fr));
    gap: 2px;
    width: 100%;
    flex: none;
  }

  .bar__segment {
    height: var(--bar-height);
    background: var(--pp-line-strong);
    opacity: 0.3;
    transition: background var(--pp-motion-base) var(--pp-ease),
      opacity var(--pp-motion-base) var(--pp-ease);
    transition-delay: calc(var(--i) * 6ms);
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

  .bar__marker {
    position: absolute;
    top: -3px;
    bottom: -3px;
    width: 1px;
    background: var(--pp-accent);
    opacity: 0.8;
  }
</style>
