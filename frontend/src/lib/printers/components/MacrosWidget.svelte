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
  <ul class="macros">
    {#each macros as macro (macro)}
      <li>
        <button type="button" class="macros__run" disabled={busy !== null || !enabled} onclick={() => run(macro)}>
          <span>{macro}</span>
          <span class="macros__hint">{busy === macro ? '…' : '▸'}</span>
        </button>
      </li>
    {/each}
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
