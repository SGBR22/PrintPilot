<script lang="ts">
  import type { Snippet } from 'svelte';

  import { t } from '$lib/i18n';

  let {
    index,
    code,
    title,
    editing = false,
    onremove,
    ondragstart,
    onresizestart,
    children,
  }: {
    index: string;
    code: string;
    title: string;
    editing?: boolean;
    onremove?: () => void;
    ondragstart?: (event: PointerEvent) => void;
    onresizestart?: (event: PointerEvent) => void;
    children?: Snippet;
  } = $props();

  let header = $state<HTMLElement | null>(null);

  // Перетаскивание включается только в режиме настройки. Слушатель снимается
  // вместе с режимом, чтобы обычный клик по шапке не начинал drag.
  $effect(() => {
    const node = header;
    if (!node || !editing || !ondragstart) return undefined;
    const handler = (event: PointerEvent) => ondragstart?.(event);
    node.addEventListener('pointerdown', handler);
    return () => node.removeEventListener('pointerdown', handler);
  });
</script>

<section class="widget" class:is-editing={editing}>
  <header class="widget__head" bind:this={header}>
    <span class="widget__index">{index}</span>
    <h3 class="widget__title">{title}</h3>
    <span class="widget__code">{code}</span>
    {#if editing && onremove}
      <button
        type="button"
        class="widget__remove"
        title={t('printers.remove')}
        aria-label={t('printers.remove')}
        onpointerdown={(event) => event.stopPropagation()}
        onclick={onremove}>×</button
      >
    {/if}
  </header>
  <div class="widget__body">
    <!-- Ошибка одного виджета не должна ронять всю страницу. -->
    <svelte:boundary onerror={(error) => console.error('[widget]', error)}>
      {@render children?.()}
      {#snippet failed(_error, reset)}
        <div class="pp-widget-crash" role="alert">
          <span>{t('widget.crashed')}</span>
          <button type="button" onclick={reset}>{t('widget.retry')}</button>
        </div>
      {/snippet}
    </svelte:boundary>
  </div>
  {#if editing && onresizestart}
    <span
      class="widget__resize"
      aria-hidden="true"
      onpointerdown={onresizestart}
    ></span>
  {/if}
</section>

<style>
  .widget {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    background: var(--pp-card, var(--pp-surface));
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
    border-radius: var(--pp-radius);
    overflow: hidden;
    transition:
      border-color var(--pp-transition),
      background var(--pp-transition),
      box-shadow var(--pp-motion-base) var(--pp-ease),
      transform var(--pp-motion-base) var(--pp-ease);
  }

  .widget::after {
    content: '';
    position: absolute;
    inset: 0;
    border-top: 1px solid var(--pp-accent);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--pp-transition);
  }

  .widget:hover {
    border-color: var(--pp-card-hover-line);
    box-shadow: var(--pp-shadow-hover);
    transform: translateY(var(--pp-hover-lift));
  }

  .widget:hover::after {
    opacity: calc(0.55 * var(--pp-ticks));
  }

  .widget::before {
    content: '';
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 0;
    width: 10px;
    height: 10px;
    border-block-start: 1px solid var(--pp-ink-muted);
    border-inline-start: 1px solid var(--pp-ink-muted);
    pointer-events: none;
    opacity: 0.6;
  }

  .widget.is-editing {
    border-style: dashed;
    border-color: var(--pp-line-strong);
  }

  .widget__head {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    padding: var(--pp-space-2) var(--pp-space-3);
    border-bottom: 1px solid var(--pp-line);
    background: var(--pp-surface-2);
    cursor: default;
  }

  .is-editing .widget__head {
    cursor: grab;
    touch-action: none;
  }

  .widget__index {
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.1em;
    color: var(--pp-ink-muted);
    display: var(--pp-index-display, revert);
  }

  .widget__title {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    font-family: var(--pp-label-font);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .widget__code {
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.14em;
    color: var(--pp-ink-muted);
    display: var(--pp-index-display, revert);
  }

  .widget__remove {
    width: 20px;
    height: 20px;
    display: grid;
    place-items: center;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    font-family: var(--pp-font-data);
    font-size: 13px;
    line-height: 1;
  }

  .widget__remove:hover {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .widget__body {
    flex: 1;
    min-height: 0;
    padding: var(--pp-space-3);
    overflow: hidden;
  }

  .widget__resize {
    position: absolute;
    right: 0;
    bottom: 0;
    width: 16px;
    height: 16px;
    cursor: nwse-resize;
    touch-action: none;
    background:
      linear-gradient(135deg, transparent 48%, var(--pp-line-strong) 50%, transparent 56%),
      linear-gradient(135deg, transparent 68%, var(--pp-line-strong) 70%, transparent 76%);
  }

  @media (prefers-reduced-motion: reduce) {
    .widget {
      animation: none;
      transition: none;
    }
    .widget::after {
      transition: none;
    }
  }
</style>
