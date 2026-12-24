/**
 * Облегчённый вид: на экономном качестве включён всегда, на автоматическом —
 * когда окно теряет плавность. Интерфейс важнее украшений.
 */
import type { EffectQuality } from '$lib/api/types';

export const liteState = $state({ on: false });

const SAMPLE = 40;
const EVERY_MS = 4000;

/** Кадр заметно длиннее обычного для этого экрана (мс). */
export function isSlow(frame: number, best: number): boolean {
  return frame > 24 || frame > Math.max(13, best * 1.6);
}

function set(on: boolean): void {
  liteState.on = on;
  document.documentElement.toggleAttribute('data-lite', on);
}

/** Следит за плавностью окна; возвращает остановку. */
export function watchSmoothness(quality: EffectQuality): () => void {
  set(quality === 'eco');
  if (quality !== 'auto') return () => {};

  let best = Infinity;
  let strikes = 0;
  let raf = 0;
  const timer = setInterval(() => {
    if (!document.hasFocus() || document.hidden) return;
    const frames: number[] = [];
    let previous = 0;
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(function tick(now) {
      if (previous) frames.push(now - previous);
      previous = now;
      if (frames.length < SAMPLE) {
        raf = requestAnimationFrame(tick);
        return;
      }
      // Медиана: одиночная заминка (загрузка экрана) — не повод упрощать вид.
      const median = frames.sort((a, b) => a - b)[SAMPLE / 2]!;
      best = Math.min(best, median);
      strikes = isSlow(median, best) ? strikes + 1 : 0;
      if (strikes >= 2) {
        set(true);
        clearInterval(timer);
      }
    });
  }, EVERY_MS);
  return () => {
    clearInterval(timer);
    cancelAnimationFrame(raf);
  };
}
