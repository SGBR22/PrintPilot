<script lang="ts">
  /**
   * Виджет «Быстрые действия».
   *
   * Две «аппаратные» клавиши: добавить катушку и открыть склад. Действия
   * настоящие — существующие сценарии склада, без выдуманных команд.
   */

  import type { ContentDensity } from '$lib/dashboard/grid';
  import { t } from '$lib/i18n';
  import { spoolsState } from '$lib/stores/spools.svelte';
  import AnimatedNumber from '$lib/ui/AnimatedNumber.svelte';

  let {
    density,
    onadd,
    onopenstock,
  }: {
    density: ContentDensity;
    onadd: () => void;
    onopenstock: () => void;
  } = $props();

  const asCount = (value: number): string => String(Math.round(value));
</script>

<div class="qa" data-density={density}>
  <button type="button" class="qa__tile qa__tile--primary" onclick={onadd}>
    <span class="qa__glyph" aria-hidden="true">+</span>
    <span class="qa__text">
      <span class="qa__label">{t('dashboard.widget.quick.add')}</span>
      {#if density !== 'compact'}
        <span class="qa__hint">{t('dashboard.widget.quick.addHint')}</span>
      {/if}
    </span>
    <span class="qa__count">
      <AnimatedNumber value={spoolsState.summary.count} format={asCount} />
    </span>
  </button>

  <button type="button" class="qa__tile" onclick={onopenstock}>
    <span class="qa__glyph" aria-hidden="true">→</span>
    <span class="qa__text">
      <span class="qa__label">{t('dashboard.widget.quick.stock')}</span>
      {#if density !== 'compact'}
        <span class="qa__hint">{t('dashboard.widget.quick.stockHint')}</span>
      {/if}
    </span>
  </button>

  <div class="pp-widget__strip">
    <span class="pp-widget__strip-dot" aria-hidden="true"></span>
    <span>{t('dashboard.widget.stock.spools')}</span>
    <span class="pp-widget__strip-value">
      <AnimatedNumber value={spoolsState.summary.count} format={asCount} />
    </span>
  </div>
</div>

<style>
  .qa {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    flex: 1 1 auto;
    min-height: 0;
  }

  .qa__tile {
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
    transition: border-color var(--pp-motion-fast) var(--pp-ease),
      background var(--pp-motion-fast) var(--pp-ease),
      color var(--pp-motion-fast) var(--pp-ease),
      transform 90ms var(--pp-ease);
  }

  .qa__tile:hover {
    border-color: var(--pp-ink);
  }

  .qa__tile:active {
    transform: translateY(1px) scale(0.996);
  }

  .qa__tile--primary {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .qa__tile--primary:hover {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .qa__glyph {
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
    transition: transform var(--pp-motion-base) var(--pp-ease-out);
  }

  .qa__tile:hover .qa__glyph {
    transform: rotate(90deg);
  }

  .qa__tile:not(.qa__tile--primary):hover .qa__glyph {
    transform: translateX(2px);
  }

  .qa__text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .qa__label {
    font-size: 13px;
    font-weight: 500;
    line-height: 1.2;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .qa__hint {
    font-family: var(--pp-font-mono);
    font-size: 11px;
    letter-spacing: 0.06em;
    opacity: 0.7;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .qa__count {
    flex: none;
    font-family: var(--pp-font-mono);
    font-variant-numeric: tabular-nums;
    font-size: 13px;
    opacity: 0.75;
  }

  @container (max-width: 250px) {
    .qa__count {
      display: none;
    }

    .qa__tile {
      gap: var(--pp-space-2);
      padding: 6px 8px;
    }

    .qa__glyph {
      width: 20px;
      height: 20px;
      font-size: 12px;
    }

    .qa__label {
      font-size: 12px;
    }
  }
</style>
