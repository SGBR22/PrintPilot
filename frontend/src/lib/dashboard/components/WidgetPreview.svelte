<script lang="ts">
  /**
   * Схематичный предпросмотр виджета в библиотеке.
   *
   * Это не настоящий виджет и не фиктивные данные: схема показывает, как
   * располагаются элементы конкретного типа, поэтому пользователь выбирает
   * по композиции, а не по названию.
   */

  import type { WidgetKind } from '$lib/api/types';

  let { kind }: { kind: WidgetKind } = $props();
</script>

<div class="preview" aria-hidden="true">
  {#if kind === 'stock_summary'}
    <div class="col">
      <span class="num"></span>
      <span class="bar"></span>
      <span class="line"></span>
      <span class="line line--short"></span>
    </div>
    <div class="col col--right">
      <span class="dotgrid"></span>
      <span class="line"></span>
    </div>
  {:else if kind === 'spool_detail'}
    <div class="ring"></div>
    <div class="col col--right">
      <span class="line"></span>
      <span class="line line--short"></span>
      <span class="line"></span>
    </div>
  {:else if kind === 'low_stock'}
    <div class="col">
      <span class="line"></span>
      <span class="line line--short"></span>
      <span class="line"></span>
      <span class="line line--short"></span>
    </div>
    <div class="col col--right">
      <span class="num num--small"></span>
      <span class="line"></span>
    </div>
  {:else if kind === 'material_breakdown'}
    <div class="col">
      <span class="stack"></span>
      <span class="line"></span>
      <span class="line line--short"></span>
      <span class="line"></span>
    </div>
  {:else}
    <div class="col">
      <span class="tile tile--solid"></span>
      <span class="tile"></span>
    </div>
  {/if}
</div>

<style>
  .preview {
    display: flex;
    align-items: stretch;
    gap: 6px;
    height: 100%;
    min-height: 72px;
    padding: 8px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-bg);
  }

  .col {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 5px;
    flex: 1 1 auto;
    min-width: 0;
  }

  .col--right {
    flex: 0 0 34%;
    justify-content: space-between;
  }

  .num {
    display: block;
    height: 12px;
    width: 60%;
    background: var(--pp-ink);
  }

  .num--small {
    width: 40%;
    height: 8px;
  }

  .bar {
    display: block;
    height: 3px;
    width: 100%;
    background: repeating-linear-gradient(
      90deg,
      var(--pp-ink) 0 3px,
      transparent 3px 6px
    );
    opacity: 0.7;
  }

  .line {
    display: block;
    height: 1px;
    width: 100%;
    background: var(--pp-line-strong);
    opacity: 0.55;
  }

  .line--short {
    width: 62%;
  }

  .ring {
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: 5px solid var(--pp-ink-soft);
    border-right-color: var(--pp-line);
    border-bottom-color: var(--pp-line);
    margin: auto;
  }

  .dotgrid {
    display: block;
    height: 12px;
    background-image: radial-gradient(var(--pp-ink) 1px, transparent 1px);
    background-size: 5px 5px;
    opacity: 0.4;
  }

  .stack {
    display: block;
    height: 8px;
    width: 100%;
    background: repeating-linear-gradient(
      90deg,
      var(--pp-ink) 0 22%,
      var(--pp-ink-muted) 22% 48%,
      var(--pp-line-strong) 48% 72%,
      var(--pp-line) 72% 100%
    );
  }

  .tile {
    display: block;
    height: 18px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
  }

  .tile--solid {
    background: var(--pp-ink);
  }
</style>
