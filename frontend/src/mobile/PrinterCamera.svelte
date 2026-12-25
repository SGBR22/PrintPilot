<script lang="ts">
  /**
   * Закреплённая камера: одна на «Печать» и «Управление», поэтому кадр
   * не загружается заново. Свёрнутая камера кадров не запрашивает.
   */
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';
  import CameraWidget from '$lib/printers/components/CameraWidget.svelte';

  import { haptic } from './native';
  import { prefs, setPref } from './prefs.svelte';

  let { snapshot, small }: { snapshot: PrinterSnapshot; small: boolean } = $props();

  let full = $state(false);

  function fold(open: boolean): void {
    full = false;
    setPref('camera', open);
    haptic();
  }
</script>

<svelte:window onkeydown={(event) => event.key === 'Escape' && (full = false)} />

{#if prefs.camera}
  <!-- Нажатие на кадр повторяет кнопку «На весь экран»; «Назад» шлёт событие cancel. -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="camera"
    class:small
    class:full
    role={full ? 'dialog' : undefined}
    aria-label={full ? t('printers.widget.camera.title') : undefined}
    data-back={full ? '' : undefined}
    oncancel={() => (full = false)}
    onclick={(event) => event.target instanceof HTMLImageElement && (full = !full)}
  >
    <CameraWidget {snapshot} showAge />
    <div class="tools">
      {#if !full}
        <button type="button" aria-label={t('m.camera.fold')} onclick={() => fold(false)}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 15l6-6 6 6" /></svg></button>
      {/if}
      <button type="button" aria-label={t(full ? 'm.camera.close' : 'm.camera.full')} onclick={() => ((full = !full), haptic())}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d={full ? 'M6 6l12 12M18 6L6 18' : 'M9 4H4v5M15 4h5v5M9 20H4v-5M15 20h5v-5'} /></svg>
      </button>
    </div>
  </div>
{:else}
  <button type="button" class="strip" aria-expanded="false" onclick={() => fold(true)}>
    {t('m.camera.show')}
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
  </button>
{/if}

<style>
  .camera {
    position: relative;
    overflow: hidden;
    aspect-ratio: 16 / 9;
    max-height: 42vh;
    width: 100%;
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    box-shadow: var(--pp-shadow);
  }

  .camera.small {
    aspect-ratio: auto;
    height: clamp(120px, 21vh, 220px);
  }

  @media (orientation: landscape) and (max-height: 520px) {
    .camera,
    .camera.small {
      aspect-ratio: 16 / 9;
      height: auto;
      max-height: calc(100vh - 40px);
    }
  }

  .camera.full {
    position: fixed;
    inset: 0;
    z-index: 60;
    height: auto;
    max-height: none;
    aspect-ratio: auto;
    padding: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
    border-radius: 0;
    background: #000;
  }

  /* Сообщение о сертификате выше маленькой камеры: его можно прокрутить. */
  .camera :global(.camera__trust) {
    overflow-y: auto;
    max-height: 100%;
  }

  .tools {
    position: absolute;
    top: 6px;
    right: 6px;
    display: flex;
    gap: 6px;
  }

  .full .tools {
    top: calc(var(--safe-top) + 10px);
    right: calc(var(--safe-right) + 10px);
  }

  .tools button {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.55);
    color: #fff;
  }

  .strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    min-height: 44px;
    padding: 0 16px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    font-size: 14px;
  }

  svg {
    width: 22px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
