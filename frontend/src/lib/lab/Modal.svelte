<script lang="ts">
  /** Окно лаборатории: заголовок, прокрутка внутри, кнопки всегда на виду. */
  import type { Snippet } from 'svelte';

  import { t } from '$lib/i18n';

  import Icon from './Icon.svelte';

  let { title, wide = false, onclose, children, footer }: { title: string; wide?: boolean; onclose: () => void; children: Snippet; footer: Snippet } =
    $props();

  const id = $props.id();
</script>

<dialog class="lab-dialog" class:wide aria-labelledby={id} {@attach (node) => node.showModal()} {onclose}>
  <div class="frame">
    <header>
      <h2 {id}>{title}</h2>
      <button type="button" class="lab-icon" aria-label={t('lab.close')} onclick={onclose}><Icon name="close" /></button>
    </header>
    <div class="body pp-scroll">{@render children()}</div>
    <footer>{@render footer()}</footer>
  </div>
</dialog>

<style>
  .wide {
    width: min(920px, calc(100vw - 32px));
  }

  .frame {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    max-height: calc(100dvh - 50px);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    padding: var(--pp-space-4) var(--pp-space-5);
  }

  header {
    justify-content: space-between;
    border-bottom: 1px solid var(--pp-line);
  }

  h2 {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .body {
    display: grid;
    gap: var(--pp-space-5);
    align-content: start;
    padding: var(--pp-space-5);
    overflow-y: auto;
  }

  footer {
    flex-wrap: wrap;
    border-top: 1px solid var(--pp-line);
  }
</style>
