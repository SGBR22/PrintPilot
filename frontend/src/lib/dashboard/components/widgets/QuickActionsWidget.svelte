<script lang="ts">
  /**
   * Виджет «Быстрые действия».
   *
   * Два действия, которые нужны перед печатью: добавить катушку и открыть
   * склад. Никаких выдуманных команд — только существующие сценарии.
   */

  import type { ContentDensity } from '$lib/dashboard/grid';
  import { t } from '$lib/i18n';
  import { spoolsState } from '$lib/stores/spools.svelte';

  let {
    density,
    onadd,
    onopenstock,
  }: {
    density: ContentDensity;
    onadd: () => void;
    onopenstock: () => void;
  } = $props();
</script>

<div class="actions" data-density={density}>
  <button type="button" class="action action--primary" onclick={onadd}>
    <span class="action__glyph" aria-hidden="true">+</span>
    <span class="action__text">
      <span class="action__label">{t('dashboard.widget.quick.add')}</span>
      {#if density !== 'compact'}
        <span class="action__hint">{t('dashboard.widget.quick.addHint')}</span>
      {/if}
    </span>
    <span class="action__count pp-w-caption">
      {spoolsState.summary.count}
    </span>
  </button>

  <button type="button" class="action" onclick={onopenstock}>
    <span class="action__glyph" aria-hidden="true">→</span>
    <span class="action__text">
      <span class="action__label">{t('dashboard.widget.quick.stock')}</span>
      {#if density !== 'compact'}
        <span class="action__hint">{t('dashboard.widget.quick.stockHint')}</span>
      {/if}
    </span>
  </button>
</div>

<style>
  .actions {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    flex: 1 1 auto;
    min-height: 0;
  }

  .action {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    flex: 1 1 0;
    min-height: 0;
    padding: 8px 10px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    text-align: left;
    color: var(--pp-ink);
    transition: border-color var(--pp-transition), background var(--pp-transition),
      color var(--pp-transition);
  }

  .action:hover {
    border-color: var(--pp-ink);
  }

  .action--primary {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .action--primary:hover {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .action__glyph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 22px;
    height: 22px;
    border: 1px solid currentColor;
    border-radius: 50%;
    font-family: var(--pp-font-mono);
    font-size: 13px;
    line-height: 1;
    opacity: 0.9;
  }

  .action__text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .action__label {
    font-size: 13px;
    font-weight: 500;
    line-height: 1.2;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .action__hint {
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    opacity: 0.7;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .action__count {
    color: inherit;
    opacity: 0.7;
    flex: none;
  }

  [data-density='compact'] .action {
    padding: 6px 8px;
  }

  [data-density='compact'] .action__label {
    font-size: 12px;
  }

  /* Узкая карточка: счётчик уступает место подписи действия. */
  @container (max-width: 250px) {
    .action__count {
      display: none;
    }

    .action {
      gap: var(--pp-space-2);
      padding: 6px 8px;
    }

    .action__glyph {
      width: 20px;
      height: 20px;
      font-size: 12px;
    }

    .action__label {
      font-size: 12px;
    }
  }
</style>
