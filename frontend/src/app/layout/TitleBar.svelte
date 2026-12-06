<script lang="ts">
  /**
   * Заголовок окна палитры «Стекло»: светофор слева, название по центру.
   * Вся полоса перетаскивает окно, двойной клик разворачивает (`data-tauri-drag-region`).
   */
  import { getCurrentWindow } from '@tauri-apps/api/window';

  import { t } from '$lib/i18n';

  const win = getCurrentWindow();
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="lights">
    <button type="button" class="light light--close" aria-label={t('window.close')} onclick={() => void win.close()}>
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M3 3l4 4M7 3l-4 4" /></svg>
    </button>
    <button type="button" class="light light--min" aria-label={t('window.minimize')} onclick={() => void win.minimize()}>
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M2.5 5h5" /></svg>
    </button>
    <button
      type="button"
      class="light light--max"
      aria-label={t('window.maximize')}
      onclick={() => void win.toggleMaximize()}
    >
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M3 7V3.6L6.4 7zM7 3v3.4L3.6 3z" /></svg>
    </button>
  </div>
  <span class="title" data-tauri-drag-region>{t('app.title')}</span>
</header>

<style>
  .titlebar {
    position: relative;
    display: flex;
    align-items: center;
    flex: none;
    height: 38px;
    padding-inline: 14px;
    background: var(--pp-sidebar-bg);
    backdrop-filter: var(--pp-glass-blur);
    border-bottom: 1px solid var(--pp-sidebar-line);
    user-select: none;
  }

  .lights {
    display: flex;
    gap: 8px;
    z-index: 1;
  }

  .light {
    display: grid;
    place-items: center;
    width: 12px;
    height: 12px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    box-shadow: inset 0 0 0 0.5px var(--pp-line-strong);
    cursor: default;
  }

  .light--close {
    background: var(--pp-traffic-close);
  }

  .light--min {
    background: var(--pp-traffic-min);
  }

  .light--max {
    background: var(--pp-traffic-max);
  }

  .light svg {
    width: 8px;
    height: 8px;
    fill: none;
    stroke: var(--pp-traffic-glyph);
    stroke-width: 1.3;
    stroke-linecap: round;
    opacity: 0;
    transition: opacity var(--pp-motion-fast) var(--pp-ease);
  }

  .light--max svg {
    fill: var(--pp-traffic-glyph);
    stroke: none;
  }

  /* Как в macOS: значки видны при наведении на группу и при фокусе с клавиатуры. */
  .lights:hover svg,
  .lights:focus-within svg {
    opacity: 1;
  }

  .light:focus-visible {
    outline: 2px solid var(--pp-accent);
    outline-offset: 2px;
  }

  .light:active {
    filter: brightness(0.85);
  }

  .title {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font-size: 13px;
    font-weight: 600;
    color: var(--pp-ink-soft);
  }
</style>
