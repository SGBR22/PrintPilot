<script lang="ts">
  /** Лист снизу: системный `dialog`, поэтому фокус и «Назад» работают сами. */
  import type { Snippet } from 'svelte';

  let { title, onclose, children }: { title: string; onclose: () => void; children: Snippet } = $props();

  let dialog: HTMLDialogElement;

  $effect(() => dialog.showModal());
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions (Esc закрывает сам dialog) -->
<dialog class="m-sheet" bind:this={dialog} aria-label={title} {onclose} onclick={(event) => event.target === dialog && dialog.close()}>
  <div class="m-sheet__body">
    <h2>{title}</h2>
    {@render children()}
  </div>
</dialog>
