<script lang="ts">
  /**
   * Сцены кинематографичных палитр: чёрная дыра, глубина, окно под дождём,
   * полярная ночь и часовой механизм. Живут за интерфейсом, скрыты от чтения
   * с экрана; идущая печать оживляет сцену сильнее.
   */
  import { onMount } from 'svelte';

  import type { Palette } from '$lib/api/types';
  import { fleetStatus } from '$lib/dashboard/overview';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { prefersReducedMotion } from '$lib/ui/motion';

  import { runScene, type Scene } from './gl';
  import { ABYSS, HORIZON, POLAR, RAIN } from './shaders';
  import cityDay from './city-day.webp';
  import cityNight from './city-night.webp';
  import jelly from './jelly.webm';
  import pinesDay from './pines-day.webp';
  import pinesNight from './pines-night.webp';
  import ridgeDay from './ridge-day.webp';
  import ridgeNight from './ridge-night.webp';
  import watch from './watch.webm';
  import watchPoster from './watch.webp';

  let { palette, dark }: { palette: Palette; dark: boolean } = $props();

  const JELLIES = [0, 1, 2, 3];
  const TICKS = Array.from({ length: 60 }, (_, i) => i);

    let stage: HTMLElement | null = $state(null);
  let now = $state(new Date());

  const printing = $derived(printersState.snapshots.some((snapshot) => fleetStatus(snapshot) === 'printing'));

  function sceneFor(name: Palette, night: boolean): Scene | null {
    if (name === 'horizon') return { frag: HORIZON, scale: 0.75 };
    if (name === 'abyss') return { frag: ABYSS, scale: 0.75 };
    if (name === 'rain') return { frag: RAIN, scale: 1, textures: [night ? cityNight : cityDay], wipe: true };
    if (name === 'polar')
      return { frag: POLAR, scale: 0.8, textures: night ? [ridgeNight, pinesNight] : [ridgeDay, pinesDay] };
    return null;
  }

  /** Живёт ровно столько, сколько холст: другая сцена получает новый. */
  function gl(canvas: HTMLCanvasElement): { destroy: () => void } | void {
    const scene = sceneFor(palette, dark);
    if (scene) return { destroy: runScene(canvas, scene, { dark: () => dark, busy: () => printing }) };
  }

  // Ролики играют только в активном окне; механизм во время печати идёт быстрее.
  function playback(): void {
    const run = document.hasFocus() && !prefersReducedMotion();
    document.documentElement.dataset.cinema = run ? 'on' : 'paused';
    for (const video of stage?.querySelectorAll('video') ?? []) {
      video.playbackRate = Number(video.dataset.rate ?? (printing ? 1 : 0.5));
      if (run) void video.play().catch(() => {});
      else video.pause();
    }
  }

  $effect(() => {
    void [palette, printing];
    playback();
  });

  onMount(() => {
    const root = document.documentElement;
    const stopStream = startPrinterStream();
    const clock = setInterval(() => {
      if (document.hasFocus()) now = new Date();
    }, 1000);
    const watcher = new MutationObserver(playback);
    watcher.observe(root, { attributeFilter: ['data-motion'] });
    window.addEventListener('focus', playback);
    window.addEventListener('blur', playback);
    return () => {
      delete root.dataset.cinema;
      clearInterval(clock);
      stopStream();
      watcher.disconnect();
      window.removeEventListener('focus', playback);
      window.removeEventListener('blur', playback);
    };
  });
</script>

<div class="stage" bind:this={stage} aria-hidden="true">
  {#if palette === 'caliber'}
    <video class="watch" src={watch} poster={watchPoster} muted loop playsinline preload="auto"></video>
  {:else}
    {#key `${palette}${dark}`}<canvas use:gl></canvas>{/key}
  {/if}
  {#if palette === 'abyss'}
    {#each JELLIES as i (i)}
      <div class="jelly" data-n={i}>
        <video src={jelly} data-rate={[0.8, 0.95, 0.7, 1.05][i]} muted loop playsinline preload="auto"></video>
      </div>
    {/each}
  {/if}
</div>

{#if palette === 'caliber' && !settingsState.values.sidebar_collapsed}
  <svg class="dial" viewBox="-100 -100 200 200" aria-hidden="true">
    <circle class="case" r="97" />
    <circle class="face" r="89" />
    {#each TICKS as i (i)}
      <path class:major={i % 5 === 0} d={i % 5 === 0 ? 'M0-84V-70' : 'M0-84V-79'} transform="rotate({i * 6})" />
    {/each}
    <text y="-38">PrintPilot</text>
    <path class="hand hour" d="M-4 14L-2.6-46L0-52L2.6-46L4 14Z" transform="rotate({(now.getHours() % 12) * 30 + now.getMinutes() / 2})" />
    <path class="hand minute" d="M-3 18L-2-70L0-77L2-70L3 18Z" transform="rotate({now.getMinutes() * 6 + now.getSeconds() / 10})" />
    <path class="hand second" d="M-.8 24L-.5-80H.5L.8 24Z" transform="rotate({now.getSeconds() * 6})" />
    <circle class="pin" r="5" />
  </svg>
{/if}

<style>
  .stage {
    position: fixed;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    background: var(--pp-bg);
  }

  /* Подложка под шапкой страницы: текст без карточки остаётся читаемым. */
  .stage::after {
    content: '';
    position: absolute;
    inset: 0;
    background: var(--pp-cinema-veil);
  }

  canvas,
  .watch {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .jelly {
    position: absolute;
    left: var(--x);
    top: var(--y);
    width: var(--w);
    mix-blend-mode: screen;
    opacity: var(--o);
    filter: blur(var(--b, 0));
    animation: drift var(--d) ease-in-out infinite alternate;
  }

  :global([data-cinema='paused']) .jelly {
    animation-play-state: paused;
  }

  .jelly video {
    display: block;
    width: 100%;
    transform: rotate(var(--r));
  }

  .jelly[data-n='0'] {
    --x: 58%;
    --y: 4%;
    --w: min(44vw, 74vh);
    --o: 1;
    --r: 9deg;
    --d: 23s;
  }

  .jelly[data-n='1'] {
    --x: 20%;
    --y: 40%;
    --w: min(23vw, 40vh);
    --o: 0.75;
    --r: -14deg;
    --d: 29s;
  }

  .jelly[data-n='2'] {
    --x: 45%;
    --y: 2%;
    --w: min(12vw, 21vh);
    --o: 0.42;
    --b: 1.5px;
    --r: 18deg;
    --d: 37s;
  }

  .jelly[data-n='3'] {
    --x: 86%;
    --y: 56%;
    --w: min(15vw, 26vh);
    --o: 0.5;
    --b: 1px;
    --r: -20deg;
    --d: 31s;
  }

  @keyframes drift {
    from {
      transform: translate(-2vw, 5vh);
    }
    50% {
      transform: translate(1.5vw, -1vh) rotate(3deg);
    }
    to {
      transform: translate(-1vw, -7vh) rotate(-2deg);
    }
  }

  /* Светлый режим: тот же механизм, но под студийным светом. */
  :global([data-theme='light']) .watch {
    filter: contrast(0.45) brightness(1.8) saturate(0.85);
  }

  .dial {
    position: fixed;
    left: calc((var(--pp-sidebar-width) - 158px) / 2);
    bottom: 124px;
    z-index: 5;
    width: 158px;
    pointer-events: none;
    filter: drop-shadow(0 6px 10px rgb(0 0 0 / 0.45));
  }

  .case {
    fill: none;
    stroke: var(--pp-accent);
    stroke-width: 4;
  }

  .face {
    fill: var(--pp-cinema-dial);
  }

  .dial path {
    fill: none;
    stroke: var(--pp-ink-muted);
    stroke-width: 1;
  }

  .dial path.major {
    stroke: var(--pp-accent);
    stroke-width: 3;
  }

  .dial text {
    fill: var(--pp-ink);
    font: italic 500 13px var(--pp-font-display);
    text-anchor: middle;
  }

  .dial .hand {
    fill: var(--pp-ink);
    stroke: none;
  }

  .dial .second {
    fill: #d0463a;
  }

  .pin {
    fill: var(--pp-accent);
  }

  @media (max-height: 760px) {
    .dial {
      display: none;
    }
  }
</style>
