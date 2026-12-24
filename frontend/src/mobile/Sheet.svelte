<script lang="ts">
  /** Лист снизу: системный `dialog`, поэтому фокус и «Назад» работают сами. */
  import type { Snippet } from 'svelte';

  let { title, onclose, children }: { title: string; onclose: () => void; children: Snippet } = $props();

  let dialog: HTMLDialogElement;

  $effect(() => dialog.showModal());

  // Лист идёт за пальцем, взятый за заголовок: содержимое прокручивается отдельно.
  let from: number | null = null;
  function move(event: PointerEvent): void {
    if (from !== null) dialog.style.transform = `translateY(${Math.max(0, event.clientY - from)}px)`;
  }
  function release(event: PointerEvent): void {
    if (from === null) return;
    const far = event.type === 'pointerup' && event.clientY - from > 90;
    from = null;
    if (far) dialog.close();
    else dialog.style.transform = '';
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions (Esc закрывает сам dialog) -->
<dialog class="m-sheet" bind:this={dialog} aria-label={title} {onclose} onclick={(event) => event.target === dialog && dialog.close()}>
  <div class="m-sheet__body">
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (жест дублирует «Назад» и нажатие мимо окна) -->
    <h2
      onpointerdown={(event) => {
        from = event.clientY;
        event.currentTarget.setPointerCapture(event.pointerId);
      }}
      onpointermove={move}
      onpointerup={release}
      onpointercancel={release}
    >
      {title}
    </h2>
    {@render children()}
  </div>
</dialog>

<style>
  h2 {
    margin-top: -24px;
    padding-top: 28px;
    touch-action: none;
  }

  h2::before {
    content: '';
    position: absolute;
    top: 10px;
    left: calc(50% - 18px);
    width: 36px;
    height: 4px;
    border-radius: 2px;
    background: var(--pp-line-strong);
  }

  .m-sheet {
    transition: transform 180ms var(--pp-ease-out);
  }
</style>
