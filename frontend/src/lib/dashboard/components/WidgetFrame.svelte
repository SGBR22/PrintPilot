<script lang="ts">
  /**
   * Рамка виджета: «приборная» шапка с индексом типа, инструменты режима
   * редактирования и область содержимого. Композицию содержимого задаёт
   * конкретный виджет, поэтому рамка остаётся нейтральной.
   */

  import type { Snippet } from 'svelte';

  import type { ContentDensity } from '$lib/dashboard/grid';
  import { t } from '$lib/i18n';

  let {
    index,
    code,
    title,
    editing,
    density,
    onsettings,
    onhide,
    onremove,
    ondragstart,
    onresizestart,
    children,
  }: {
    /** Порядковый номер типа: 01…05. */
    index: string;
    code: string;
    title: string;
    editing: boolean;
    density: ContentDensity;
    onsettings: () => void;
    onhide: () => void;
    onremove: () => void;
    ondragstart: (event: PointerEvent) => void;
    /** Не передаётся для виджетов фиксированного размера. */
    onresizestart?: (event: PointerEvent) => void;
    children?: Snippet;
  } = $props();
</script>

<article class="pp-widget" class:is-editing={editing}>
  <header class="pp-widget__head">
    <button
      type="button"
      class="pp-widget__drag"
      disabled={!editing}
      aria-label={editing ? t('dashboard.widget.drag') : undefined}
      title={editing ? t('dashboard.widget.drag') : undefined}
      onpointerdown={ondragstart}
    >
      {#if editing}
        <span class="drag" aria-hidden="true">
          <span></span><span></span><span></span><span></span><span></span><span></span>
        </span>
      {/if}
      <span class="pp-widget__index">{index}</span>
      <span class="pp-widget__label">{code}</span>
      <span class="pp-widget__title">{title}</span>
    </button>

    {#if editing}
      <div class="pp-widget__tools">
        <button
          type="button"
          class="pp-widget__tool"
          title={t('dashboard.widget.settings')}
          aria-label={t('dashboard.widget.settings')}
          onclick={onsettings}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M4 7h10 M18 7h2 M4 17h4 M12 17h8 M16 4v6 M10 14v6" />
          </svg>
        </button>
        <button
          type="button"
          class="pp-widget__tool"
          title={t('dashboard.widget.hide')}
          aria-label={t('dashboard.widget.hide')}
          onclick={onhide}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6z M9 12a3 3 0 1 0 6 0 3 3 0 0 0-6 0z" />
            <path d="M4 4l16 16" />
          </svg>
        </button>
        <button
          type="button"
          class="pp-widget__tool pp-widget__tool--danger"
          title={t('dashboard.widget.remove')}
          aria-label={t('dashboard.widget.remove')}
          onclick={onremove}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v6 M14 11v6" />
          </svg>
        </button>
      </div>
    {/if}
  </header>

  <div class="pp-widget__body" data-density={density}>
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
      class="pp-widget__resize"
      role="separator"
      aria-label={t('dashboard.widget.resize')}
      onpointerdown={onresizestart}
    ></span>
  {/if}
</article>

<style>
  .pp-widget__drag {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    flex: 1 1 auto;
    min-width: 0;
    text-align: left;
    color: inherit;
  }

  .pp-widget__drag:disabled {
    cursor: default;
  }

  .pp-widget.is-editing .pp-widget__drag {
    cursor: grab;
    touch-action: none;
  }

  .pp-widget.is-editing .pp-widget__drag:active {
    cursor: grabbing;
  }

  .drag {
    display: grid;
    grid-template-columns: repeat(2, 3px);
    gap: 2px;
    flex: none;
    opacity: 0.55;
    padding-left: 4px;
  }

  .drag span {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }
</style>
