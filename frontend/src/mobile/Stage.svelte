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

  function gl(canvas: HTMLCanvasElement): { destroy: () => void } {
    return {
      destroy: runScene(canvas, { frag: PHONE_SCENES[palette], scale: 0.6, minScale: 0.4 }, {
        dark: () => dark,
        busy: () => printing.length > 0,
        motion: () => fx.motion && !liteState.on,
        cursor: () => false,
        speed: () => fx.speed / 100,
        quality: () => (liteState.on ? 'eco' : fx.quality),
        progress: () => progress,
      }),
    };
  }
</script>

{#if fx.scene}
  <div class="stage" aria-hidden="true" style:background-image="url({still})">
    {#key `${palette}${dark}${fx.motion}${liteState.on}${fx.quality}`}<canvas use:gl></canvas>{/key}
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
    animation: m-fade 600ms;
  }

  /* Текст без карточки читается на любом кадре. */
  .stage::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(var(--pp-bg), color-mix(in srgb, var(--pp-bg) 45%, transparent) 40%, color-mix(in srgb, var(--pp-bg) 78%, transparent));
  }
</style>
