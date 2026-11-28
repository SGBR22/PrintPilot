<script lang="ts">
  /**
   * Число, которое «доезжает» до нового значения.
   *
   * Счётчик оживляет главные показатели, но не мешает чтению: анимация
   * короткая, шаг табулярный, режим уменьшенной анимации ставит значение
   * сразу. При обновлении склада число едет от текущего значения, а не от нуля.
   */

  import { untrack } from 'svelte';

  import { prefersReducedMotion } from '$lib/ui/motion';

  let {
    value,
    format,
    duration = 420,
  }: {
    value: number;
    /** Форматирование числа: локаль и единицы задаёт вызывающий виджет. */
    format: (value: number) => string;
    duration?: number;
  } = $props();

  let displayed = $state(0);
  let started = $state(false);
  let frame = 0;

  function easeOutCubic(t: number): number {
    return 1 - (1 - t) ** 3;
  }

  function stop(): void {
    if (frame !== 0) {
      cancelAnimationFrame(frame);
      frame = 0;
    }
  }

  $effect(() => {
    const target = Number.isFinite(value) ? value : 0;
    stop();

    if (prefersReducedMotion()) {
      displayed = target;
      started = true;
      return;
    }

    const from = started ? untrack(() => displayed) : 0;
    if (from === target) {
      displayed = target;
      started = true;
      return;
    }

    const startedAt = performance.now();
    const step = (now: number) => {
      const progress = Math.min(1, (now - startedAt) / duration);
      displayed = from + (target - from) * easeOutCubic(progress);
      if (progress < 1) {
        frame = requestAnimationFrame(step);
      } else {
        frame = 0;
      }
    };

    frame = requestAnimationFrame(step);
    started = true;
    return stop;
  });
</script>

<span class="animated-number">{format(displayed)}</span>

<style>
  .animated-number {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
</style>
