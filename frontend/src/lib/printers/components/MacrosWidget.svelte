<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { canControl } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  let busy = $state<string | null>(null);
  let error = $state('');
  const macros = $derived(snapshot.capabilities.macros);
  const enabled = $derived(canControl(snapshot));

  // Скролла нет: показываем столько макросов, сколько влезает, остальные —
  // следующими страницами по кнопке «ещё».
  let list = $state<HTMLElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  let page = $state(0);
  const perPage = $derived(macros.length > fit ? Math.max(1, fit - 1) : macros.length);
  const pages = $derived(Math.max(1, Math.ceil(macros.length / Math.max(1, perPage))));
  const shown = $derived(macros.slice((page % pages) * perPage, (page % pages) * perPage + perPage));
  const rest = $derived(macros.length - shown.length);

  $effect(() => {
    const node = list;
    if (!node) return undefined;
    const measure = () => {
      const item = node.querySelector('li');
      if (!item) return;
      const gap = Number.parseFloat(getComputedStyle(node).rowGap) || 0;
      const step = item.getBoundingClientRect().height + gap;
      if (step > 0) fit = Math.max(1, Math.floor((node.clientHeight + gap) / step));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  });

  async function run(name: string) {
    busy = name;
    error = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, { command: 'run_macro', name });
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = null;
    }
  }
</script>

{#if macros.length === 0}
  <p class="macros__empty">{t('printers.macros_empty')}</p>
{:else}
  <ul class="macros" bind:this={list}>
    {#each shown as macro (macro)}
      <li>
        <button type="button" class="macros__run" disabled={busy !== null || !enabled} onclick={() => run(macro)}>
          <span>{macro}</span>
          <span class="macros__hint">{busy === macro ? '…' : '▸'}</span>
        </button>
      </li>
    {/each}
    {#if rest > 0}
      <li>
        <button type="button" class="macros__run macros__more" onclick={() => (page += 1)}>
          <span>{t('printers.macros_more', { count: rest })}</span>
          <span class="macros__hint">↻</span>
        </button>
      </li>
    {/if}
  </ul>
{/if}
{#if error}<p role="alert" class="macros__error">{error}</p>{/if}

<style>
  .macros {
    display: grid;
    gap: 2px;
    overflow: hidden;
    height: 100%;
    align-content: start;
  }

  .macros__run {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    gap: var(--pp-space-2);
    padding: 5px 8px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.04em;
    text-align: start;
  }

  .macros__run:hover:not(:disabled) {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .macros__run:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .macros__more {
    border-style: dashed;
    color: var(--pp-ink-muted);
  }

  .macros__hint {
    color: var(--pp-ink-muted);
  }

  .macros__empty,
  .macros__error {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .macros__error {
    color: var(--pp-danger);
  }
</style>
