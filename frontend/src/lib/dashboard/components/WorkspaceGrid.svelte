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
  import { contentWidth } from '$lib/dashboard/fit';
  import {
    CELL_WIDTH,
    clampRect,
    fillGaps,
    gridMetrics,
    contentDensity,
    reflowForColumns,
    ROW_HEIGHT,
    type ContentDensity,
    type GridRect,
  } from '$lib/dashboard/grid';
  import type { KindLimitsMap } from '$lib/dashboard/layout';
  import { definitionFor } from '$lib/dashboard/registry';
  import { isSearched, markSearched } from '$lib/dashboard/search';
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

  const searched = isSearched();
  let board = $state<HTMLElement | null>(null);
  let metrics = $state({ cell: CELL_WIDTH, row: ROW_HEIGHT, gap: 12 });
  let columns = $state(12);
  let drag = $state<DragState | null>(null);
  let ghost = $state<GridRect | null>(null);

  const elements = new Map<string, HTMLElement>();
  // В узком окне показываем перекладку, сохранённая раскладка не меняется.
  const visible = $derived.by(() => {
    const placed = reflowForColumns(widgets, columns).filter((widget) => !widget.hidden);
    if (editing) return placed;
    return fillGaps(placed, columns, ({ kind, width, height }) => ({
      minWidth: limits[kind]?.min_width ?? width,
      minHeight: limits[kind]?.min_height ?? height,
      maxWidth: limits[kind]?.max_width ?? width,
      maxHeight: limits[kind]?.max_height ?? height,
    }));
  });
  const narrow = $derived(columns < 12);
  const displayRows = $derived(
    Math.max(rows, ...visible.map((widget) => widget.row + widget.height)),
  );

  function measure(): void {
    if (!board || typeof window === 'undefined') return;
    const gap = Number.parseFloat(getComputedStyle(board).columnGap);
    const safeGap = Number.isFinite(gap) ? gap : 12;
    const fit = gridMetrics(contentWidth(board.parentElement), safeGap);
    columns = fit.columns;
    metrics = { cell: fit.cell, row: fit.row, gap: safeGap };
  }

  onMount(() => {
    measure();
    if (!board) return;
    const observer = new ResizeObserver(measure);
    if (board.parentElement) observer.observe(board.parentElement);
    return () => {
      observer.disconnect();
      stopListening();
      if (document.documentElement.dataset.palette === 'hideout') markSearched();
    };
  });

  // Число строк и полоса редактирования меняют доступную высоту: пересчитываем,
  // когда они появляются или исчезают.
  $effect(() => {
    void editing;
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
    // Отмена: возвращаем виджет на место и ничего не сохраняем.
    ghost = null;
    handleEnd();
  }

  function begin(event: PointerEvent, widget: WidgetInstance, mode: 'move' | 'resize'): void {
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
    [
      `min-height: ${displayRows * (metrics.row + metrics.gap) - metrics.gap}px`,
      `grid-template-columns: repeat(${columns}, ${metrics.cell}px)`,
      `grid-auto-rows: ${metrics.row}px`,
      `--cell-width: ${metrics.cell}px`,
      `--row-height: ${metrics.row}px`,
      `--gap: ${metrics.gap}px`,
    ].join('; '),
  );
</script>

{#if editing && narrow}
  <p class="pp-board__hint" role="status">{t('dashboard.editNarrow')}</p>
{/if}

<div class="pp-board" class:is-editing={editing && !narrow} class:is-searched={searched} bind:this={board} style={boardStyle}>
  {#if editing && !narrow}
    <div class="pp-board__guide" aria-hidden="true"></div>
  {/if}

  {#each visible as widget, position (widget.id)}
    {@const definition = definitionFor(widget.kind)}
    {@const density = contentDensity(widget.width, widget.height)}
    <div
      class="pp-board__cell"
      class:is-dragging={drag?.id === widget.id}
      use:register={widget.id}
      style="grid-column: {widget.column + 1} / span {widget.width}; grid-row: {widget.row + 1} / span {widget.height}; --enter: {position}"
    >
      <WidgetFrame
        index={definition.index}
        code={definition.code}
        title={t(definition.titleKey)}
        editing={editing && !narrow}
        {density}
        onsettings={() => onsettings(widget.id)}
        onhide={() => onhide(widget.id)}
        onremove={() => onremove(widget.id)}
        ondragstart={(event) => begin(event, widget, 'move')}
        onresizestart={limits[widget.kind] &&
        limits[widget.kind].min_width === limits[widget.kind].max_width &&
        limits[widget.kind].min_height === limits[widget.kind].max_height
          ? undefined
          : (event) => begin(event, widget, 'resize')}
      >
        {@render content(widget, density)}
      </WidgetFrame>
    </div>
  {/each}

  {#if ghost}
    <div class="pp-board__ghost" style={ghostStyle} aria-hidden="true"></div>
  {/if}
</div>
