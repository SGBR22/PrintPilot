<script lang="ts">
  /**
   * Полноэкранный фон девяти палитр: рендер материалов темы, медленное
   * движение камеры и света. Движутся только `transform` и `opacity`, поэтому
   * кадр собирает видеокарта, а страница не перерисовывается.
   */
  import { onMount } from 'svelte';

  import type { Palette } from '$lib/api/types';
  import { prefersReducedMotion } from '$lib/ui/motion';

  let {
    palette,
    mode,
    motion,
    cursor,
  }: { palette: Palette; mode: 'light' | 'dark'; motion: boolean; cursor: boolean } = $props();

  const FILES = import.meta.glob<string>('./scenes/*-{dark,light}.webp', {
    eager: true,
    query: '?url',
    import: 'default',
  });
  const src = $derived(FILES[`./scenes/${palette}-${mode}.webp`]);

  let view: HTMLElement | null = $state(null);
  let lamp: HTMLElement | null = $state(null);
  let focused = $state(true);

  onMount(() => {
    const at = { x: 0.6, y: 0.4 };
    const to = { ...at };
    let frame = 0;

    function draw(): void {
      at.x += (to.x - at.x) * 0.08;
      at.y += (to.y - at.y) * 0.08;
      if (view) view.style.transform = `translate(${(0.5 - at.x) * 22}px, ${(0.5 - at.y) * 14}px)`;
      if (lamp) lamp.style.transform = `translate(${at.x * window.innerWidth}px, ${at.y * window.innerHeight}px)`;
      frame = Math.hypot(to.x - at.x, to.y - at.y) > 0.0008 ? requestAnimationFrame(draw) : 0;
    }

    function onMove(event: PointerEvent): void {
      if (!cursor || prefersReducedMotion()) return;
      to.x = event.clientX / window.innerWidth;
      to.y = event.clientY / window.innerHeight;
      frame ||= requestAnimationFrame(draw);
    }

    const sync = () => (focused = document.hasFocus());
    const options = { passive: true, capture: true };
    window.addEventListener('pointermove', onMove, options);
    window.addEventListener('focus', sync);
    window.addEventListener('blur', sync);
    sync();
    draw();
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener('pointermove', onMove, options);
      window.removeEventListener('focus', sync);
      window.removeEventListener('blur', sync);
    };
  });
</script>

<div class="stage" class:is-still={!motion} class:is-paused={!focused} data-look={palette} aria-hidden="true">
  <div class="view" bind:this={view}>
    {#key src}<img {src} alt="" decoding="async" />{/key}
  </div>
  <i class="air"></i>
  <i class="air air--two"></i>
  {#if cursor}<i class="lamp" bind:this={lamp}></i>{/if}
</div>

<style>
  .stage {
    --light: rgb(255 255 255 / 0.1);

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

  .view {
    position: absolute;
    inset: -28px;
    will-change: transform;
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    animation:
      appear 700ms ease-out both,
      drift calc(38s / var(--pp-speed, 1)) ease-in-out infinite alternate;
  }

  .air {
    position: absolute;
    inset: -20% -60%;
    background: linear-gradient(105deg, transparent 40%, var(--light) 50%, transparent 60%);
    animation: sweep calc(17s / var(--pp-speed, 1)) ease-in-out infinite alternate;
  }

  .air--two {
    display: none;
  }

  .lamp {
    position: absolute;
    left: -420px;
    top: -420px;
    width: 840px;
    height: 840px;
    background: radial-gradient(closest-side, var(--light), transparent);
    will-change: transform;
  }

  [data-look='atlas'] {
    --light: rgb(255 214 176 / 0.13);
  }

  [data-look='blueprint'] {
    --light: rgb(255 232 196 / 0.12);
  }

  [data-look='concrete'],
  [data-look='clay'] {
    --light: rgb(255 226 186 / 0.12);
  }

  [data-look='nothing'],
  [data-look='sumi'] {
    --light: rgb(255 255 255 / 0.07);
  }

  /* Развёртка кинескопа и едва заметное мерцание. */
  [data-look='terminal'] {
    --light: rgb(255 180 80 / 0.07);
    --veil: 0.9;
  }

  [data-look='terminal'] .air {
    inset: 0 0 auto;
    height: 34%;
    background: linear-gradient(transparent, var(--light) 80%, transparent);
    animation: scan calc(7s / var(--pp-speed, 1)) linear infinite;
  }

  /* Туман между хребтами. */
  [data-look='sumi'] .air {
    inset: 34% -50% 18%;
    background:
      radial-gradient(closest-side, var(--pp-bg), transparent) 12% 40% / 46% 70% no-repeat,
      radial-gradient(closest-side, var(--pp-bg), transparent) 78% 70% / 52% 60% no-repeat;
    opacity: 0.6;
    animation: fog calc(46s / var(--pp-speed, 1)) ease-in-out infinite alternate;
  }

  [data-look='sumi'] .air--two {
    display: block;
    inset: 58% -50% -6%;
    animation-direction: alternate-reverse;
  }

  .is-still :is(img, .air) {
    animation: none;
  }

  .is-still .air:not([data-look='sumi'] .air) {
    display: none;
  }

  .is-paused :is(img, .air) {
    animation-play-state: paused;
  }

  @keyframes appear {
    from {
      opacity: 0;
    }
  }

  @keyframes drift {
    to {
      transform: scale(1.07) translate(-1%, -0.8%);
    }
  }

  @keyframes sweep {
    from {
      transform: translateX(-34%);
    }
    to {
      transform: translateX(34%);
    }
  }

  @keyframes scan {
    from {
      transform: translateY(-100%);
    }
    to {
      transform: translateY(400%);
    }
  }

  @keyframes fog {
    from {
      transform: translateX(-12%);
    }
    to {
      transform: translateX(14%);
    }
  }
</style>
