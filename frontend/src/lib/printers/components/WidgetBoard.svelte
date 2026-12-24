<script lang="ts">
  import { onMount, type Snippet } from 'svelte';

  import type { PrinterWidget, PrinterWorkspace } from '$lib/api/printers';
  import { contentWidth } from '$lib/dashboard/fit';
  import {
    CELL_WIDTH,
    fillGaps,
    gridMetrics,
    reflowForColumns,
    ROW_HEIGHT,
  } from '$lib/dashboard/grid';
  import { t } from '$lib/i18n';

  import {
    clampRect,
    definitionFor,
    isFixedSize,
    visibleWidgets,
    type WidgetRect,
  } from '../layout';
  import WidgetShell from './WidgetShell.svelte';

  let {
    workspace,
    editing,
    onmove,
    onremove,
    render,
  }: {
    workspace: PrinterWorkspace;
    editing: boolean;
    onmove: (id: string, rect: WidgetRect) => void;
    onremove: (id: string) => void;
    render: Snippet<[PrinterWidget]>;
  } = $props();

  interface DragState {
    id: string;
    mode: 'move' | 'resize';
    startX: number;
    startY: number;
    origin: PrinterWidget;
    ghost: WidgetRect;
  }

  let board = $state<HTMLElement | null>(null);
  let metrics = $state({ cell: CELL_WIDTH, row: ROW_HEIGHT, gap: 12 });
  let columns = $state(12);
  let drag = $state<DragState | null>(null);
  let ghost = $state<WidgetRect | null>(null);

  const elements = new Map<string, HTMLElement>();
  // В узком окне — временная перекладка, сохранённые координаты не трогаем.
  const visible = $derived.by(() => {
    const placed = reflowForColumns(
      visibleWidgets(workspace).map((widget) => ({ ...widget, hidden: false })),
      columns,
    );
    if (editing) return placed;
    return fillGaps(placed, columns, ({ kind }) => definitionFor(kind).limits);
  });
  const narrow = $derived(columns < 12);
  const rows = $derived(
    Math.max(8, ...visible.map((widget) => widget.row + widget.height)) + (editing ? 2 : 0),
  );

  function measure(): void {
    if (!board) return;
    const gap = Number.parseFloat(getComputedStyle(board).columnGap);
    const safeGap = Number.isFinite(gap) ? gap : 12;
    const fit = gridMetrics(contentWidth(board.parentElement), safeGap);
    columns = fit.columns;
    metrics = { cell: fit.cell, row: fit.row, gap: safeGap };
  }

  onMount(() => {
    measure();
    if (!board) return undefined;
    const observer = new ResizeObserver(measure);
    if (board.parentElement) observer.observe(board.parentElement);
    return () => {
      observer.disconnect();
      stopListening();
    };
  });

  $effect(() => {
    void editing;
    void visible.length;
    queueMicrotask(measure);
  });

  function stopListening(): void {
    window.removeEventListener('pointermove', handleMove);
    window.removeEventListener('pointerup', handleEnd);
    window.removeEventListener('pointercancel', handleEnd);
    window.removeEventListener('keydown', handleKey);
  }

  function handleKey(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return;
    ghost = null;
    handleEnd();
  }

  function begin(event: PointerEvent, widget: PrinterWidget, mode: 'move' | 'resize'): void {
    if (!editing || narrow || event.button !== 0) return;
    event.preventDefault();
    measure();
    drag = {
      id: widget.id,
      mode,
      startX: event.clientX,
      startY: event.clientY,
      origin: widget,
      ghost: {
        column: widget.column,
        row: widget.row,
        width: widget.width,
        height: widget.height,
      },
    };
    ghost = { ...drag.ghost };
    window.addEventListener('pointermove', handleMove);
    window.addEventListener('pointerup', handleEnd);
    window.addEventListener('pointercancel', handleEnd);
    window.addEventListener('keydown', handleKey);
  }

  function handleMove(event: PointerEvent): void {
    const current = drag;
    if (!current) return;
    const stepX = metrics.cell + metrics.gap;
    const stepY = metrics.row + metrics.gap;
    const deltaColumn = Math.round((event.clientX - current.startX) / stepX);
    const deltaRow = Math.round((event.clientY - current.startY) / stepY);
    const origin = current.origin;
    const next = clampRect(
      current.mode === 'move'
        ? {
            column: origin.column + deltaColumn,
            row: origin.row + deltaRow,
            width: origin.width,
            height: origin.height,
          }
        : {
            column: origin.column,
            row: origin.row,
            width: origin.width + deltaColumn,
            height: origin.height + deltaRow,
          },
      definitionFor(origin.kind).limits,
    );
    if (
      ghost &&
      ghost.column === next.column &&
      ghost.row === next.row &&
      ghost.width === next.width &&
      ghost.height === next.height
    ) {
      return;
    }
    ghost = next;
    const node = elements.get(current.id);
    if (node && current.mode === 'move') {
      node.style.transform = `translate(${(next.column - origin.column) * stepX}px, ${
        (next.row - origin.row) * stepY
      }px)`;
    }
  }

  function handleEnd(): void {
    const current = drag;
    const target = ghost;
    stopListening();
    const node = current ? elements.get(current.id) : undefined;
    if (node) node.style.transform = '';
    drag = null;
    ghost = null;
    if (!current || !target) return;
    const changed =
      target.column !== current.origin.column ||
      target.row !== current.origin.row ||
      target.width !== current.origin.width ||
      target.height !== current.origin.height;
    // Соседи под новым местом сдвигаются вниз в moveWidget; раскладка вне сетки не сохраняется.
    if (changed) onmove(current.id, target);
  }

  function register(node: HTMLElement, id: string) {
    elements.set(id, node);
    return {
      destroy() {
        elements.delete(id);
      },
    };
  }

  const ghostStyle = $derived(
    ghost
      ? [
          `left: ${ghost.column * (metrics.cell + metrics.gap)}px`,
          `top: ${ghost.row * (metrics.row + metrics.gap)}px`,
          `width: ${ghost.width * (metrics.cell + metrics.gap) - metrics.gap}px`,
          `height: ${ghost.height * (metrics.row + metrics.gap) - metrics.gap}px`,
        ].join('; ')
      : '',
  );
</script>

{#if editing && narrow}
  <p class="printer-board__hint" role="status">{t('dashboard.editNarrow')}</p>
{/if}

<div
  class="printer-board"
  class:is-editing={editing && !narrow}
  bind:this={board}
  style="grid-template-columns: repeat({columns}, {metrics.cell}px); grid-auto-rows: {metrics.row}px; --enter-rows: {rows}"
>
  {#each visible as widget, position (widget.id)}
    {@const definition = definitionFor(widget.kind)}
    <div
      class="printer-board__cell"
      class:is-dragging={drag?.id === widget.id}
      use:register={widget.id}
      style="grid-column: {widget.column + 1} / span {widget.width}; grid-row: {widget.row +
        1} / span {widget.height}; --enter: {position}"
    >
      <WidgetShell
        index={definition.index}
        code={definition.code}
        title={t(definition.titleKey)}
        editing={editing && !narrow}
        onremove={() => onremove(widget.id)}
        ondragstart={(event) => begin(event, widget, 'move')}
        onresizestart={isFixedSize(definition.limits)
          ? undefined
          : (event) => begin(event, widget, 'resize')}
      >
        {@render render(widget)}
      </WidgetShell>
    </div>
  {/each}

  {#if ghost}
    <div class="printer-board__ghost" style={ghostStyle} aria-hidden="true"></div>
  {/if}
</div>

<style>
  .printer-board {
    position: relative;
    display: grid;
    gap: 12px;
    /* Фиксированные ячейки: борд по ширине колонок, по центру. */
    width: max-content;
    margin-inline: auto;
    align-items: stretch;
  }

  .printer-board.is-editing {
    background-image:
      linear-gradient(var(--pp-bg-grid) 1px, transparent 1px),
      linear-gradient(90deg, var(--pp-bg-grid) 1px, transparent 1px);
    background-size: 24px 24px;
    border-radius: var(--pp-radius);
  }

  .printer-board__hint {
    margin: 0 0 var(--pp-space-2);
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .printer-board__cell {
    min-width: 0;
    min-height: 0;
    animation: pp-enter var(--pp-motion-enter) var(--pp-ease-enter) both;
    animation-delay: calc(var(--enter, 0) * var(--pp-stagger));
  }

  .printer-board__cell.is-dragging {
    opacity: 0.65;
    z-index: 2;
  }

  .printer-board__ghost {
    position: absolute;
    border: 1px dashed var(--pp-accent);
    background: var(--pp-accent-soft);
    border-radius: var(--pp-radius);
    pointer-events: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .printer-board__cell {
      animation: none;
    }
  }
</style>
