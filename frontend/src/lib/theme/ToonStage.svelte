<script lang="ts">
  /**
   * Сцена палитры «Мультик»: вращающиеся лучи, плёнка и герой-катушка в меню.
   *
   * Герой следит за курсором и показывает состояние мастерской: пляшет, пока
   * идёт печать, волнуется без связи с ядром, засыпает через минуту покоя.
   * Сцена только украшает: она скрыта от чтения с экрана.
   */
  import { onMount } from 'svelte';

  import { fleetStatus } from '$lib/dashboard/overview';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { systemState } from '$lib/stores/system.svelte';
  import { prefersReducedMotion } from '$lib/ui/motion';

  const IDLE_MS = 60_000;
  const EYES = [
    { x: 82, y: 92 },
    { x: 118, y: 92 },
  ] as const;

  let { motion, cursor, scene, extras }: { motion: boolean; cursor: boolean; scene: boolean; extras: boolean } = $props();

  let hero: HTMLElement | null = $state(null);
  let asleep = $state(false);
  let jumping = $state(false);
  let look = $state({ x: 0, y: 0 });
  let bursts = $state<{ id: number; x: number; y: number }[]>([]);
  let nextBurst = 0;

  const printing = $derived(printersState.snapshots.some((snapshot) => fleetStatus(snapshot) === 'printing'));
  const mood = $derived(
    systemState.status === 'offline' ? 'worry' : printing ? 'dance' : asleep ? 'sleep' : 'idle',
  );

  onMount(() => {
    const root = document.documentElement;
    const stopStream = startPrinterStream();
    let idle: ReturnType<typeof setTimeout>;

    function active(): void {
      asleep = false;
      clearTimeout(idle);
      idle = setTimeout(() => (asleep = true), IDLE_MS);
    }

    function onMove(event: PointerEvent): void {
      active();
      if (!cursor) return;
      const box = hero?.getBoundingClientRect();
      if (!box?.width) return;
      const dx = event.clientX - (box.left + box.width / 2);
      const dy = event.clientY - (box.top + box.height * 0.38);
      const reach = Math.min(1, Math.hypot(dx, dy) / 140);
      const angle = Math.atan2(dy, dx);
      look = { x: Math.cos(angle) * 6 * reach, y: Math.sin(angle) * 8 * reach };
    }

    function onDown(event: PointerEvent): void {
      active();
      root.style.setProperty('--ix', `${event.clientX}px`);
      root.style.setProperty('--iy', `${event.clientY}px`);
      if (!cursor || prefersReducedMotion()) return;
      nextBurst += 1;
      bursts = [...bursts.slice(-3), { id: nextBurst, x: event.clientX, y: event.clientY }];
      const box = hero?.getBoundingClientRect();
      if (
        box &&
        event.clientX > box.left &&
        event.clientX < box.right &&
        event.clientY > box.top &&
        event.clientY < box.bottom
      ) {
        jumping = true;
      }
    }

    // Без фокуса окна мультфильм стоит на паузе и не тратит видеокарту.
    const sync = () => {
      root.dataset.toon = document.hasFocus() ? 'playing' : 'paused';
    };

    const options = { passive: true, capture: true };
    window.addEventListener('pointermove', onMove, options);
    window.addEventListener('pointerdown', onDown, options);
    window.addEventListener('keydown', active, options);
    window.addEventListener('focus', sync);
    window.addEventListener('blur', sync);
    sync();
    active();

    return () => {
      clearTimeout(idle);
      stopStream();
      delete root.dataset.toon;
      root.style.removeProperty('--ix');
      root.style.removeProperty('--iy');
      window.removeEventListener('pointermove', onMove, options);
      window.removeEventListener('pointerdown', onDown, options);
      window.removeEventListener('keydown', active, options);
      window.removeEventListener('focus', sync);
      window.removeEventListener('blur', sync);
    };
  });
</script>

{#snippet glove()}
  <path d="M-11 6C-17-4-13-14-5-13C-6-22 3-24 4-14C9-21 16-16 11-8C19-9 19 1 11 3C12 10 6 14-1 13C-7 13-10 10-11 6Z" />
  <path class="thin" d="M-4-2L-3 5M2-3L2 5M7-1L6 5" />
{/snippet}

{#if scene}
  <div class="stage" class:is-still={!motion} aria-hidden="true">
    <div class="rays"></div>
  </div>
{/if}

{#if extras}
<div
  class="hero"
  class:is-collapsed={settingsState.values.sidebar_collapsed}
  class:is-jumping={jumping}
  data-mood={mood}
  bind:this={hero}
  onanimationend={(event) => {
    if (event.target === hero) jumping = false;
  }}
  aria-hidden="true"
>
  <svg viewBox="0 0 200 236">
    <ellipse class="shadow" cx="100" cy="226" rx="58" ry="7" />
    <g class="body">
      <g class="leg leg--left">
        <path class="hose" d="M82 154C80 176 76 192 80 210" />
        <path class="shoe" d="M90 208C92 222 86 224 64 224C44 224 44 210 60 206C70 203 78 202 90 208Z" />
      </g>
      <g class="leg leg--right">
        <path class="hose" d="M118 154C120 176 124 192 120 210" />
        <path class="shoe" d="M110 208C108 222 114 224 136 224C156 224 156 210 140 206C130 203 122 202 110 208Z" />
      </g>
      <g class="arm arm--left">
        <path class="hose" d="M52 104C26 106 16 128 34 142" />
        <g class="glove" transform="translate(38 146) rotate(120)">{@render glove()}</g>
      </g>
      <g class="arm arm--right">
        <path class="hose" d="M148 104C176 100 184 76 174 58" />
        <g class="glove" transform="translate(172 46)">{@render glove()}</g>
      </g>

      <path class="strand" d="M106 40C104 22 134 24 128 10C122-2 106 6 114 15" />
      <path class="paper" d="M46 38C70 33 132 34 156 39C164 42 164 58 155 61C130 65 70 65 45 61C36 57 37 41 46 38Z" />
      <path class="coil" d="M52 62C76 66 126 66 148 62C153 86 153 112 148 137C124 141 76 141 52 137C47 112 47 86 52 62Z" />
      <path class="turns" d="M51 72C78 77 124 77 149 72M50 126C78 131 124 131 150 126M50 116Q56 118 62 119M138 119Q146 118 150 116M50 82Q56 84 60 84M140 84Q146 84 150 82" />
      <path class="paper" d="M46 137C70 133 132 133 156 138C164 141 164 156 155 159C130 164 70 164 45 159C36 155 37 141 46 137Z" />

      <g class="face">
        {#if mood === 'sleep'}
          <path class="line" d="M68 94Q82 104 96 94M104 94Q118 104 132 94" />
          <ellipse class="mouth" cx="100" cy="118" rx="6" ry="7" />
        {:else}
          {#each EYES as eye (eye.x)}
            <g class="eye" style:transform-origin="{eye.x}px {eye.y}px">
              <ellipse class="white" cx={eye.x} cy={eye.y} rx="16" ry="21" />
              <!-- Зрачок с вырезом «долькой», как в мультфильмах тридцатых. -->
              <path
                class="pupil"
                style:transform="translate({eye.x + look.x}px, {eye.y + look.y}px)"
                d="M0 0L7-8A8 11 0 1 1 3-10.5Z"
              />
            </g>
          {/each}
          {#if mood === 'worry'}
            <path class="line" d="M66 66L90 72M134 66L110 72M86 126Q93 116 100 122T115 122" />
            <path class="drop" d="M160 74C152 86 154 94 160 94S168 86 160 74Z" />
          {:else}
            <path class="mouth" d="M78 116Q100 122 122 116C120 134 80 134 78 116Z" />
            <path class="tongue" d="M90 127Q100 119 111 127Q100 131 90 127Z" />
          {/if}
        {/if}
      </g>
    </g>

    {#if mood === 'dance'}
      <text class="note" x="8" y="60">♪</text>
      <text class="note note--late" x="180" y="100">♫</text>
    {:else if mood === 'sleep'}
      <text class="note" x="150" y="52">z</text>
      <text class="note note--late" x="168" y="34">Z</text>
    {/if}
  </svg>
</div>

{/if}

{#each bursts as burst (burst.id)}
  <svg
    class="burst"
    style:left="{burst.x}px"
    style:top="{burst.y}px"
    viewBox="-50 -50 100 100"
    aria-hidden="true"
    onanimationend={() => (bursts = bursts.filter((item) => item.id !== burst.id))}
  >
    <path d="M0-22L0-42M17-15L31-28M23 2L44 4M15 17L28 33M-2 23L-4 43M-17 15L-31 27M-23-1L-43-4M-15-17L-27-33" />
  </svg>
{/each}

{#if scene && motion}<div class="film" aria-hidden="true"><i class="scratch"></i><i class="dust"></i></div>{/if}

<style>
  .stage {
    position: fixed;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    background: var(--pp-bg);
  }

  /* Поворот на один луч зациклен незаметно; шесть кадров в секунду, как рисованный фон. */
  .rays {
    position: absolute;
    right: -150vmax;
    bottom: -150vmax;
    width: 300vmax;
    height: 300vmax;
    background: repeating-conic-gradient(
      var(--pp-toon-ray) 0deg 7.5deg,
      transparent 7.5deg 15deg
    );
    animation: turn calc(8s / var(--pp-speed, 1)) steps(48) infinite;
  }

  .is-still .rays {
    animation: none;
  }

  .hero {
    position: fixed;
    left: 42px;
    bottom: 124px;
    z-index: 5;
    width: 172px;
    view-transition-name: toon-hero;
    pointer-events: none;
  }

  .hero.is-collapsed {
    left: 16px;
    width: 64px;
  }

  /* В низком окне герою не хватает места между меню и статусом. */
  @media (max-height: 700px) {
    .hero:not(.is-collapsed) {
      left: 86px;
      width: 80px;
    }
  }

  @media (max-height: 580px) {
    .hero.hero {
      display: none;
    }
  }

  svg {
    display: block;
    width: 100%;
    overflow: visible;
    fill: none;
    stroke: #17130f;
    stroke-width: 5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .shadow {
    fill: rgba(23, 19, 15, 0.28);
    stroke: none;
  }

  .hose {
    stroke-width: 9;
  }

  :global([data-theme='dark']) .hero .hose {
    stroke: #f4efe4;
  }

  .shoe {
    fill: var(--pp-toon-pop);
  }

  .glove,
  .paper,
  .white {
    fill: #fff6e0;
  }

  .thin {
    stroke-width: 3;
  }

  .coil {
    fill: var(--hero-color);
  }

  .hero {
    --hero-color: #e2452f;
  }

  :global([data-theme='dark']) .hero {
    --hero-color: #8f8a80;
  }

  .turns {
    stroke-width: 2.5;
    opacity: 0.55;
  }

  .strand {
    stroke: var(--hero-color);
    stroke-width: 8;
  }

  .pupil,
  .mouth {
    fill: #17130f;
    stroke: none;
  }

  .mouth {
    stroke: #17130f;
    stroke-width: 4;
  }

  .tongue {
    fill: #ff9a86;
    stroke: none;
  }

  :global([data-theme='dark']) .hero .tongue {
    fill: #cfc8b9;
  }

  .drop {
    fill: #bfe6ff;
    stroke-width: 3.5;
  }

  .note {
    fill: var(--pp-ink);
    stroke: none;
    font: 800 30px var(--pp-font-display);
    animation: note 1500ms steps(9) infinite;
  }

  .note--late {
    animation-delay: 750ms;
    animation-fill-mode: backwards;
  }

  /* Покадровая игра: каждая поза держится, как рисунок на целлулоиде. */
  .body {
    transform-origin: 100px 222px;
    animation: breathe 1000ms step-end infinite;
  }

  .leg--right {
    transform-origin: 122px 222px;
    animation: tap 500ms step-end infinite;
  }

  .arm--right {
    transform-origin: 148px 104px;
    animation: wave 1000ms step-end infinite;
  }

  .eye {
    animation: blink 4200ms step-end infinite;
  }

  .hero[data-mood='dance'] .body {
    animation: dance 1000ms step-end infinite;
  }

  .hero[data-mood='dance'] .arm--left {
    transform-origin: 52px 104px;
    animation: wave 500ms step-end infinite reverse;
  }

  .hero[data-mood='dance'] .leg--left {
    transform-origin: 80px 160px;
    animation: kick 1000ms step-end infinite;
  }

  .hero[data-mood='dance'] .leg--right {
    transform-origin: 120px 160px;
    animation: kick 1000ms step-end -500ms infinite reverse;
  }

  .hero[data-mood='sleep'] .body {
    animation: snore 3000ms step-end infinite;
  }

  .hero[data-mood='sleep'] :is(.arm--right, .leg--right) {
    animation: none;
  }

  .hero[data-mood='sleep'] .arm--right {
    transform: rotate(118deg);
  }

  .hero[data-mood='worry'] .body {
    animation: shiver 250ms step-end infinite;
  }

  .hero.is-jumping {
    animation: jump 830ms step-end;
  }

  .burst {
    position: fixed;
    z-index: 70;
    width: 84px;
    height: 84px;
    margin: -42px 0 0 -42px;
    stroke: var(--pp-ink);
    pointer-events: none;
    animation: burst 330ms step-end both;
  }

  .film {
    position: fixed;
    inset: 0;
    z-index: 65;
    overflow: hidden;
    pointer-events: none;
    display: none;
  }

  /* Немое кино: царапины, пыль и лёгкое мерцание лампы. */
  :global([data-theme='dark']) .film {
    display: block;
    box-shadow: inset 0 0 180px rgba(0, 0, 0, 0.55);
  }

  .film i {
    position: absolute;
    background: #f4efe4;
  }

  .scratch {
    inset-block: 0;
    left: 0;
    width: 1px;
    opacity: 0.16;
    animation: scratch 3100ms step-end infinite;
  }

  .dust {
    width: 5px;
    height: 3px;
    border-radius: 60% 40% 50% 50%;
    opacity: 0.5;
    animation: dust 2300ms step-end infinite;
  }

  @keyframes turn {
    to {
      transform: rotate(15deg);
    }
  }

  @keyframes breathe {
    0% {
      transform: none;
    }
    25% {
      transform: scale(1.03, 0.96);
    }
    50% {
      transform: scale(1.05, 0.93);
    }
    75% {
      transform: scale(0.98, 1.03);
    }
  }

  @keyframes tap {
    0% {
      transform: rotate(0deg);
    }
    50% {
      transform: rotate(-9deg);
    }
  }

  @keyframes wave {
    0% {
      transform: rotate(-8deg);
    }
    25% {
      transform: rotate(6deg);
    }
    50% {
      transform: rotate(16deg);
    }
    75% {
      transform: rotate(4deg);
    }
  }

  @keyframes blink {
    0% {
      transform: none;
    }
    94% {
      transform: scaleY(0.5);
    }
    96% {
      transform: scaleY(0.08);
    }
    98% {
      transform: scaleY(0.6);
    }
  }

  @keyframes dance {
    0% {
      transform: rotate(-9deg) scale(1.04, 0.95);
    }
    12% {
      transform: translateY(-9px) rotate(-6deg) scale(0.96, 1.07);
    }
    25% {
      transform: translateY(-15px) scale(0.95, 1.08);
    }
    37% {
      transform: translateY(-6px) rotate(6deg);
    }
    50% {
      transform: rotate(9deg) scale(1.04, 0.95);
    }
    62% {
      transform: translateY(-9px) rotate(6deg) scale(0.96, 1.07);
    }
    75% {
      transform: translateY(-15px) scale(0.95, 1.08);
    }
    87% {
      transform: translateY(-6px) rotate(-6deg);
    }
  }

  @keyframes kick {
    0% {
      transform: rotate(0deg);
    }
    25% {
      transform: rotate(20deg);
    }
    37% {
      transform: rotate(32deg);
    }
    50% {
      transform: rotate(8deg);
    }
  }

  @keyframes snore {
    0% {
      transform: rotate(4deg);
    }
    17% {
      transform: rotate(4deg) scale(1.01, 1.02);
    }
    34% {
      transform: rotate(5deg) scale(1.03, 1.04);
    }
    60% {
      transform: rotate(4deg) scale(1.02, 0.98);
    }
    80% {
      transform: rotate(3deg) scale(1.03, 0.95);
    }
  }

  @keyframes shiver {
    0% {
      transform: translateX(-2px);
    }
    50% {
      transform: translateX(2px) rotate(0.6deg);
    }
  }

  @keyframes jump {
    0% {
      transform: scale(1.18, 0.74) translateY(16px);
    }
    12% {
      transform: translateY(-50px) scale(0.84, 1.24);
    }
    25% {
      transform: translateY(-96px) rotate(90deg);
    }
    37% {
      transform: translateY(-112px) rotate(180deg);
    }
    50% {
      transform: translateY(-92px) rotate(270deg);
    }
    62% {
      transform: translateY(-40px) rotate(360deg) scale(0.88, 1.18);
    }
    75% {
      transform: scale(1.22, 0.7) translateY(18px);
    }
    88% {
      transform: scale(0.95, 1.07);
    }
  }

  @keyframes note {
    from {
      opacity: 1;
      transform: none;
    }
    to {
      opacity: 0;
      transform: translate(8px, -46px);
    }
  }

  @keyframes burst {
    0% {
      transform: scale(0.45);
    }
    25% {
      transform: scale(0.85) rotate(9deg);
    }
    50% {
      transform: scale(1.1) rotate(-5deg);
      stroke-dasharray: 9 30;
      stroke-dashoffset: -12;
    }
    75% {
      transform: scale(1.25) rotate(4deg);
      stroke-dasharray: 3 30;
      stroke-dashoffset: -17;
    }
    100% {
      opacity: 0;
    }
  }

  @keyframes scratch {
    0% {
      transform: translateX(22vw);
    }
    7% {
      transform: translateX(22.4vw);
    }
    14% {
      transform: translateX(-10px);
    }
    52% {
      transform: translateX(71vw);
    }
    58% {
      transform: translateX(70.6vw);
    }
    66% {
      transform: translateX(-10px);
    }
  }

  @keyframes dust {
    0% {
      transform: translate(64vw, 18vh);
    }
    5% {
      transform: translate(31vw, 72vh) rotate(50deg) scale(2, 1);
    }
    10% {
      transform: translate(-20px, 0);
    }
    46% {
      transform: translate(86vw, 55vh) rotate(110deg) scale(1.6);
    }
    51% {
      transform: translate(-20px, 0);
    }
    73% {
      transform: translate(47vw, 8vh) scale(3, 0.6);
    }
    77% {
      transform: translate(-20px, 0);
    }
  }
</style>
