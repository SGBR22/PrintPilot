<script lang="ts">
  /**
   * Рабочая сетка главной страницы.
   *
   * Виджеты позиционируются CSS Grid по двенадцати колонкам: ширина колонки
   * зависит от окна, а координаты остаются в единицах сетки. Перетаскивание
   * и изменение размера работают на pointer-событиях: во время движения
   * меняется только transform и подсказка-призрак, поэтому страница не
   * перерисовывается на каждый пиксель.
   */

  import { onMount, type Snippet } from 'svelte';

  import type { WidgetInstance } from '$lib/api/types';
  import {
    clampRect,
    contentDensity,
    type ContentDensity,
    type GridRect,
  } from '$lib/dashboard/grid';
  import type { KindLimitsMap } from '$lib/dashboard/layout';
  import { definitionFor } from '$lib/dashboard/registry';
  import { t } from '$lib/i18n';

  import WidgetFrame from './WidgetFrame.svelte';

  let {
    widgets,
    limits,
    editing,
    rows,
    onrect,
    onsettings,
    onhide,
    onremove,
    content,
  }: {
    widgets: WidgetInstance[];
    limits: KindLimitsMap;
    editing: boolean;
    rows: number;
    onrect: (id: string, rect: GridRect) => void;
    onsettings: (id: string) => void;
    onhide: (id: string) => void;
    onremove: (id: string) => void;
    content: Snippet<[WidgetInstance, ContentDensity]>;
  } = $props();

  interface DragState {
    id: string;
    mode: 'move' | 'resize';
    startX: number;
    startY: number;
    origin: WidgetInstance;
    ghost: GridRect;
  }

  let board = $state<HTMLElement | null>(null);
  let metrics = $state({ cell: 72, row: 72, gap: 12 });
  let drag = $state<DragState | null>(null);
  let ghost = $state<GridRect | null>(null);

  const elements = new Map<string, HTMLElement>();
  const visible = $derived(widgets.filter((widget) => !widget.hidden));

  function measure(): void {
    if (!board) return;
    const style = getComputedStyle(board);
    const gap = Number.parseFloat(style.rowGap);
    const row = Number.parseFloat(style.gridAutoRows);
    const firstColumn = Number.parseFloat(style.gridTemplateColumns.split(' ')[0] ?? '');
    const cell = Number.isFinite(firstColumn) ? firstColumn : 72;
    metrics = {
      cell,
      row: Number.isFinite(row) ? row : 72,
      gap: Number.isFinite(gap) ? gap : 12,
    };
    board.style.setProperty('--cell-width', `${metrics.cell}px`);
    board.style.setProperty('--row-height', `${metrics.row}px`);
    board.style.setProperty('--gap', `${metrics.gap}px`);
  }

  onMount(() => {
    measure();
    if (!board) return;
    const observer = new ResizeObserver(measure);
    observer.observe(board);
    return () => {
      observer.disconnect();
      stopListening();
    };
  });

  function stopListening(): void {
    window.removeEventListener('pointermove', handleMove);
    window.removeEventListener('pointerup', handleEnd);
    window.removeEventListener('pointercancel', handleEnd);
  }

  function begin(event: PointerEvent, widget: WidgetInstance, mode: 'move' | 'resize'): void {
    if (!editing || event.button !== 0) return;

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
      limits[origin.kind],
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
      const dx = (next.column - origin.column) * stepX;
      const dy = (next.row - origin.row) * stepY;
      node.style.transform = `translate(${dx}px, ${dy}px)`;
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
    if (changed) onrect(current.id, target);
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

  const boardStyle = $derived(
    `min-height: ${rows * (metrics.row + metrics.gap) - metrics.gap}px`,
  );
</script>

<div class="pp-board" class:is-editing={editing} bind:this={board} style={boardStyle}>
  {#if editing}
    <div class="pp-board__guide" aria-hidden="true"></div>
  {/if}

  {#each visible as widget (widget.id)}
    {@const definition = definitionFor(widget.kind)}
    {@const density = contentDensity(widget.width, widget.height)}
    <div
      class="pp-board__cell"
      class:is-dragging={drag?.id === widget.id}
      use:register={widget.id}
      style="grid-column: {widget.column + 1} / span {widget.width}; grid-row: {widget.row + 1} / span {widget.height}"
    >
      <WidgetFrame
        code={definition.code}
        title={t(definition.titleKey)}
        {editing}
        {density}
        onsettings={() => onsettings(widget.id)}
        onhide={() => onhide(widget.id)}
        onremove={() => onremove(widget.id)}
        ondragstart={(event) => begin(event, widget, 'move')}
        onresizestart={(event) => begin(event, widget, 'resize')}
      >
        {@render content(widget, density)}
      </WidgetFrame>
    </div>
  {/each}

  {#if ghost}
    <div class="pp-board__ghost" style={ghostStyle} aria-hidden="true"></div>
  {/if}
</div>
