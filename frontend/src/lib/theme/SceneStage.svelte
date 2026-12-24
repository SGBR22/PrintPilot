<script lang="ts">
  /**
   * Фон девяти спокойных палитр. Под холстом лежит рендер темы, поверх него
   * шейдер-подпись оживляет материал: у каждой темы своё поведение, список —
   * в `signature.ts`. Без WebGL и до первого кадра видна сама картинка.
   */
  import { onMount } from 'svelte';

  import type { Palette } from '$lib/api/types';
  import { fleetStatus } from '$lib/dashboard/overview';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import type { Effects } from '$lib/theme/effects';

  import { runScene } from './cinema/gl';
  import { SIGNATURES } from './signature';
  import { terminalScreen } from './terminal';

  let { palette, mode, fx, lite }: { palette: Palette; mode: 'light' | 'dark'; fx: Effects; lite: boolean } = $props();

  const FILES = import.meta.glob<string>('./scenes/*-{dark,light}.webp', {
    eager: true,
    query: '?url',
    import: 'default',
  });
  const src = $derived(FILES[`./scenes/${palette}-${mode}.webp`]);
  const printing = $derived(printersState.snapshots.filter((snapshot) => fleetStatus(snapshot) === 'printing'));
  // Несколько печатей сразу — показываем самую близкую к концу.
  const progress = $derived(
    printing.length ? Math.max(...printing.map((snapshot) => snapshot.telemetry.progress_percent ?? 0)) / 100 : -1,
  );

  function gl(canvas: HTMLCanvasElement): { destroy: () => void } | void {
    const sign = SIGNATURES[palette];
    if (!sign || !src) return;
    const plate = sign.plate ? FILES[`./scenes/${palette}-plate-${mode}.webp`] : undefined;
    return {
      destroy: runScene(
        canvas,
        {
          frag: sign.frag,
          scale: sign.scale,
          minScale: 0.6,
          textures: plate ? [src, plate] : [src],
          wipe: sign.wipe,
          paint: sign.screen ? terminalScreen(() => printersState.snapshots) : undefined,
        },
        {
          dark: () => mode === 'dark',
          busy: () => printing.length > 0,
          motion: () => fx.motion && !lite,
          cursor: () => fx.cursor,
          speed: () => fx.speed / 100,
          quality: () => fx.quality,
          progress: () => progress,
          ready: () => canvas.classList.add('is-ready'),
        },
      ),
    };
  }

  onMount(startPrinterStream);
</script>

<div class="stage" data-look={palette} aria-hidden="true">
  {#key src}<img {src} alt="" decoding="async" />{/key}
  {#key `${src}${fx.motion}${lite}${fx.quality}`}<canvas use:gl></canvas>{/key}
</div>

<style>
  .stage {
    position: fixed;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    background: var(--pp-bg);
  }

  /* Подложка под шапкой и меню: текст без карточки остаётся читаемым. */
  .stage::after {
    content: '';
    position: absolute;
    inset: 0;
    background:
      linear-gradient(var(--pp-bg), transparent 46%),
      linear-gradient(90deg, var(--pp-bg), transparent 62%);
    opacity: var(--veil, 0.72);
  }

  [data-look='terminal'] {
    --veil: 0.9;
  }

  img,
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  img {
    object-fit: cover;
    animation: appear 700ms ease-out both;
  }

  canvas {
    visibility: hidden;
  }

  canvas:global(.is-ready) {
    visibility: visible;
  }

  @keyframes appear {
    from {
      opacity: 0;
    }
  }
</style>
