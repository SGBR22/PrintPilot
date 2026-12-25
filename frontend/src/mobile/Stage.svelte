<script lang="ts">
  /**
   * Фон темы: готовая картинка и слой хода печати. Сам по себе ничего не
   * рисует — постоянная отрисовка грела телефон.
   */
  import type { PhonePalette } from '$lib/api/types';
  import { fleetStatus } from '$lib/dashboard/overview';
  import { printersState } from '$lib/printers/store.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { resolveEffects } from '$lib/theme/effects';
  import { themeState } from '$lib/theme/theme-state.svelte';

  import { still } from './stills';

  const palette = $derived(settingsState.values.palette as PhonePalette);
  const fx = $derived(resolveEffects(palette, settingsState.values.theme_effects));
  const printing = $derived(printersState.snapshots.filter((snapshot) => fleetStatus(snapshot) === 'printing'));
  // Целые проценты: слой двигается не чаще раза в минуту-другую.
  const percent = $derived(Math.round(Math.max(0, ...printing.map((item) => item.telemetry.progress_percent ?? 0))));
</script>

{#if fx.scene}
  <div class="stage" aria-hidden="true" style:background-image="url({still(palette, themeState.resolved)})">
    {#if printing.length > 0}<i style:transform="translateY({100 - percent}%)"></i>{/if}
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

  /* Ход печати: тёплая кромка поднимается вместе с процентом. */
  i {
    position: absolute;
    inset: 0;
    border-top: 1px solid var(--pp-accent);
    background: linear-gradient(var(--pp-accent-soft), transparent 45%);
    transition: transform 900ms var(--pp-ease-out);
  }

  /* Текст без карточки читается на любом фоне. */
  .stage::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(color-mix(in srgb, var(--pp-bg) calc(70% + var(--m-veil)), transparent), color-mix(in srgb, var(--pp-bg) calc(42% + var(--m-veil)), transparent) 45%, color-mix(in srgb, var(--pp-bg) calc(68% + var(--m-veil)), transparent));
  }
</style>
