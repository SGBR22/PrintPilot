<script lang="ts">
  /**
   * Сцена палитры «Убежище»: подвал с мастерской в двух вариантах света.
   *
   * Снизу кадр при тусклой лампе, сверху он же в луче фонарика: маска луча
   * идёт за курсором. Слева в меню — точки выхода: принтеры и время до конца
   * печати. Сцена только украшает: она скрыта от чтения с экрана.
   */
  import { onMount } from 'svelte';

  import type { PrinterSnapshot } from '$lib/api/printers';
  import { fleetStatus } from '$lib/dashboard/overview';
  import { t } from '$lib/i18n';
  import { duration } from '$lib/printers/format';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { prefersReducedMotion } from '$lib/ui/motion';

  import lamp from './scenes/hideout-lamp.webp';
  import torch from './scenes/hideout-torch.webp';

  const MAX_EXITS = 3;
  const DUST = Array.from({ length: 16 }, (_, i) => i);

  let { mode, motion, cursor, scene, extras }: {
    mode: 'light' | 'dark';
    motion: boolean;
    cursor: boolean;
    scene: boolean;
    extras: boolean;
  } = $props();

  let beam: HTMLElement | null = $state(null);
  let lit: HTMLElement | null = $state(null);
  let glow: HTMLElement | null = $state(null);

  const ORDER = { printing: 0, error: 1, ready: 2, offline: 3 } as const;
  const exits = $derived(
    printersState.snapshots
      .map((snapshot) => ({ snapshot, status: fleetStatus(snapshot) }))
      .sort((a, b) => ORDER[a.status] - ORDER[b.status])
      .slice(0, MAX_EXITS),
  );

  function timer({ snapshot, status }: { snapshot: PrinterSnapshot; status: keyof typeof ORDER }): string {
    if (status === 'printing') return duration(snapshot.telemetry.remaining_minutes);
    if (status === 'offline') return '??:??';
    return t(status === 'error' ? 'hideout.exit_error' : 'hideout.exit_ready');
  }

  onMount(() => {
    const root = document.documentElement;
    const stopStream = startPrinterStream();
    // Луч стартует на верстаке, а за рукой идёт с лёгким отставанием.
    const at = { x: window.innerWidth * 0.68, y: window.innerHeight * 0.55 };
    const to = { ...at };
    let frame = 0;

    function draw(): void {
      const k = prefersReducedMotion() ? 1 : 0.16;
      at.x += (to.x - at.x) * k;
      at.y += (to.y - at.y) * k;
      // Окно луча едет за рукой, а кадр внутри — навстречу: сдвигает видеокарта.
      if (beam) beam.style.transform = `translate(${at.x}px, ${at.y}px)`;
      if (lit) lit.style.transform = `translate(${-at.x}px, ${-at.y}px)`;
      if (glow) glow.style.transform = `translate(${at.x}px, ${at.y}px)`;
      frame = Math.hypot(to.x - at.x, to.y - at.y) > 0.4 ? requestAnimationFrame(draw) : 0;
    }

    function onMove(event: PointerEvent): void {
      if (!cursor) return;
      to.x = event.clientX;
      to.y = event.clientY;
      frame ||= requestAnimationFrame(draw);
    }

    const sync = () => {
      root.dataset.hideout = document.hasFocus() ? 'playing' : 'paused';
    };
    const options = { passive: true, capture: true };
    window.addEventListener('pointermove', onMove, options);
    window.addEventListener('focus', sync);
    window.addEventListener('blur', sync);
    sync();
    draw();

    return () => {
      cancelAnimationFrame(frame);
      stopStream();
      delete root.dataset.hideout;
      window.removeEventListener('pointermove', onMove, options);
      window.removeEventListener('focus', sync);
      window.removeEventListener('blur', sync);
    };
  });
</script>

{#if scene}
  <div class="stage" class:is-still={!motion} aria-hidden="true">
    {#if mode === 'light'}
      <img class="full" src={torch} alt="" />
    {:else}
      <img class="lamp" src={lamp} alt="" />
      <div class="beam" bind:this={beam}>
        <div class="lit" bind:this={lit}>
          <img src={torch} alt="" />
          {#each DUST as i (i)}<i style:--n={i}></i>{/each}
        </div>
      </div>
    {/if}
  </div>
  {#if cursor && mode === 'dark'}<div class="glow" bind:this={glow} aria-hidden="true"></div>{/if}
{/if}

{#if extras && exits.length > 0 && !settingsState.values.sidebar_collapsed}
  <div class="exits" aria-hidden="true">
    <p>{t('hideout.exits')}</p>
    {#each exits as exit (exit.snapshot.printer.id)}
      <div class="exit" data-status={exit.status}>
        <span>{exit.snapshot.printer.name}</span>
        <b>{timer(exit)}</b>
      </div>
    {/each}
  </div>
{/if}

<style>
  .stage {
    position: fixed;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    background: #060707;
  }

  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 60% 50%;
  }

  /* Лампа питается от генератора: изредка проседает. */
  .lamp {
    animation: brownout calc(11s / var(--pp-speed, 1)) linear infinite;
  }

  .beam {
    --reach: clamp(230px, 25vmax, 460px);
    position: absolute;
    left: calc(-1 * var(--reach));
    top: calc(-1 * var(--reach));
    width: calc(2 * var(--reach));
    height: calc(2 * var(--reach));
    overflow: hidden;
    will-change: transform;
    mask-image: radial-gradient(
      closest-side,
      #000 0 30%,
      rgb(0 0 0 / 0.82) 48%,
      rgb(0 0 0 / 0.3) 72%,
      transparent
    );
  }

  /* Кадр во всё окно; начало координат совпадает с окном. */
  .lit {
    position: absolute;
    left: var(--reach);
    top: var(--reach);
    width: 100vw;
    height: 100vh;
    will-change: transform;
  }

  /* В светлом режиме генератор работает и освещён весь подвал. */
  .full {
    filter: brightness(1.45) contrast(0.92);
  }

  /* Подложка под шапкой: текст без карточки читается и в луче, и при полном свете. */
  .stage::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(rgb(11 13 12 / 0.86) 0, rgb(11 13 12 / 0.7) 150px, transparent 380px);
  }

  :global([data-theme='light']) .stage::after {
    background: linear-gradient(rgb(195 192 176 / 0.95) 210px, rgb(195 192 176 / 0.45) 420px);
  }

  .lit > i {
    position: absolute;
    left: calc(mod(var(--n) * 37, 100) * 1%);
    top: calc(mod(var(--n) * 61, 100) * 1%);
    width: calc(2px + mod(var(--n), 3) * 1px);
    aspect-ratio: 1;
    border-radius: 50%;
    background: rgb(235 240 225 / 0.6);
    animation: dust calc(13s + mod(var(--n), 5) * 3s) ease-in-out calc(var(--n) * -2.3s) infinite alternate;
  }

  /* Отсвет луча на карточках. */
  .glow {
    position: fixed;
    left: -320px;
    top: -320px;
    z-index: 4;
    width: 640px;
    height: 640px;
    background: radial-gradient(closest-side, rgb(226 236 214 / 0.085), rgb(226 236 214 / 0.03) 55%, transparent);
    pointer-events: none;
    will-change: transform;
  }

  :global([data-theme='light']) .glow {
    display: none;
  }

  .exits {
    position: fixed;
    left: 14px;
    bottom: 122px;
    z-index: 5;
    display: grid;
    gap: 3px;
    width: calc(var(--pp-sidebar-width) - 28px);
    font-family: var(--pp-font-display);
    pointer-events: none;
  }

  .exits p {
    margin: 0 0 3px;
    color: var(--pp-ink-muted);
    font-size: 11px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }

  .exit {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 8px;
    background: linear-gradient(90deg, rgb(120 122 112 / 0.32), rgb(120 122 112 / 0.1));
    color: var(--pp-ink-soft);
    font-size: 13px;
  }

  .exit span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .exit b {
    flex: none;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .exit[data-status='printing'] {
    background:
      linear-gradient(100deg, transparent 40%, rgb(214 255 160 / 0.32) 50%, transparent 60%) 130% 0 / 260% 100% no-repeat,
      linear-gradient(90deg, #35631b, #1f3d12);
    color: #f1f7e6;
    animation: exfil 3.4s ease-in-out infinite;
  }

  .exit[data-status='error'] {
    background: linear-gradient(90deg, #6d1d17, #3a1210);
    color: #ffe9e4;
  }

  @media (max-height: 700px) {
    .exits {
      display: none;
    }
  }

  :global([data-hideout='paused']) :is(.lamp, .lit > i, .exit) {
    animation-play-state: paused !important;
  }

  .is-still :is(.lamp, .lit > i) {
    animation: none;
  }

  @keyframes brownout {
    0%,
    61%,
    64.5%,
    88%,
    91%,
    100% {
      opacity: 1;
    }
    62% {
      opacity: 0.55;
    }
    63% {
      opacity: 0.92;
    }
    63.6% {
      opacity: 0.4;
    }
    89.5% {
      opacity: 0.78;
    }
  }

  @keyframes dust {
    from {
      transform: translate(-5vw, 5vh);
      opacity: 0.15;
    }
    50% {
      opacity: 0.9;
    }
    to {
      transform: translate(6vw, -9vh);
      opacity: 0.2;
    }
  }

  @keyframes exfil {
    60%,
    100% {
      background-position:
        -40% 0,
        0 0;
    }
  }
</style>
