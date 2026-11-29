<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { canControl, lightLabel } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  const lights = $derived(snapshot.telemetry.lights ?? []);
  const enabled = $derived(canControl(snapshot));
  let busy = $state<string | null>(null);
  let error = $state('');

  async function toggle(node: string, on: boolean) {
    if (!enabled) return;
    busy = node;
    error = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, { command: 'set_light', node, on });
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = null;
    }
  }
</script>

{#if lights.length === 0}
  <p class="empty">{t('printers.lights_empty')}</p>
{:else}
  <ul class="lights">
    {#each lights as light (light.node)}
      {@const on = light.mode === 'on'}
      <li>
        <button
          type="button"
          class="light"
          aria-pressed={on}
          disabled={busy !== null || !enabled}
          onclick={() => toggle(light.node, !on)}
        >
          <span class="light__dot" class:is-on={on} aria-hidden="true"></span>
          <span>{lightLabel(light.node)}</span>
          <span class="light__mode">{on ? t('unit.on') : t('unit.off')}</span>
        </button>
      </li>
    {/each}
  </ul>
{/if}
{#if error}<p role="alert" class="error">{error}</p>{/if}

<style>
  .lights {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .light {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--pp-space-2);
    width: 100%;
    padding: 6px 8px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    font-size: var(--pp-text-small);
    text-align: start;
    transition: border-color var(--pp-transition), background var(--pp-transition);
  }

  .light:hover:not(:disabled) {
    border-color: var(--pp-accent);
  }

  .light[aria-pressed='true'] {
    border-color: var(--pp-line-strong);
    background: var(--pp-surface-2);
  }

  .light__dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1px solid var(--pp-line-strong);
    background: transparent;
  }

  .light__dot.is-on {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
  }

  .light__mode {
    font-family: var(--pp-font-mono);
    font-size: 9px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
  }

  .empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .error {
    color: var(--pp-accent);
    font-size: 12px;
  }
</style>
