<script lang="ts">
  /**
   * Живой фон темы. Пока сцена не готова или выключена, виден её кадр.
   */
  import type { PhonePalette } from '$lib/api/types';
  import { fleetStatus } from '$lib/dashboard/overview';
  import { printersState } from '$lib/printers/store.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { runScene } from '$lib/theme/cinema/gl';
  import { resolveEffects } from '$lib/theme/effects';
  import { liteState } from '$lib/theme/lite.svelte';
  import { themeState } from '$lib/theme/theme-state.svelte';

  import { PHONE_SCENES } from './scenes';
  import { THEME_STILLS } from './stills';

  const palette = $derived(settingsState.values.palette as PhonePalette);
  const dark = $derived(themeState.resolved === 'dark');
  const fx = $derived(resolveEffects(palette, settingsState.values.theme_effects));
  const printing = $derived(printersState.snapshots.filter((snapshot) => fleetStatus(snapshot) === 'printing'));
  const progress = $derived(printing.length ? Math.max(...printing.map((item) => item.telemetry.progress_percent ?? 0)) / 100 : -1);
  const still = $derived(THEME_STILLS[palette][themeState.resolved]);

  // Android забирает видеопамять у фонового приложения: сцена строится заново,
  // а до первого кадра виден снимок темы.
  let attempt = $state(0);

  function gl(canvas: HTMLCanvasElement): { destroy: () => void } {
    let timer = 0;
    const revive = () => {
      if (!document.hidden) attempt += 1;
    };
    const lost = () => {
      canvas.classList.remove('is-ready');
      timer = window.setTimeout(revive, 1000);
      document.addEventListener('visibilitychange', revive, { once: true });
    };
    canvas.addEventListener('webglcontextlost', lost);
    const stop = runScene(canvas, { frag: PHONE_SCENES[palette], scale: 0.6, minScale: 0.4 }, {
        dark: () => dark,
        busy: () => printing.length > 0,
        motion: () => fx.motion && !liteState.on,
        cursor: () => false,
        speed: () => fx.speed / 100,
        quality: () => (liteState.on ? 'eco' : fx.quality),
        progress: () => progress,
        // WebView получает фокус только с первым касанием; фон и так стоит, пока экран скрыт.
        awake: () => true,
        ready: () => canvas.classList.add('is-ready'),
      });
    return {
      destroy: () => {
        canvas.removeEventListener('webglcontextlost', lost);
        document.removeEventListener('visibilitychange', revive);
        clearTimeout(timer);
        stop();
      },
    };
  }
</script>

{#if fx.scene}
  <div class="stage" aria-hidden="true" style:background-image="url({still})">
    {#key `${palette}${dark}${fx.motion}${liteState.on}${fx.quality}${attempt}`}<canvas use:gl></canvas>{/key}
  </div>
  <div class="pp-scene-dim" aria-hidden="true"></div>
{/if}

<style>
  .stage {
    position: fixed;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    background: var(--pp-bg) center / cover;
  }

  canvas {
    width: 100%;
    height: 100%;
    opacity: 0;
    transition: opacity 600ms;
  }

  canvas:global(.is-ready) {
    opacity: 1;
  }

  /* Текст без карточки читается на любом кадре. */
  .stage::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(var(--pp-bg), color-mix(in srgb, var(--pp-bg) 45%, transparent) 40%, color-mix(in srgb, var(--pp-bg) 78%, transparent));
  }
</style>
