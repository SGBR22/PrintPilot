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
          class="torch"
          class:is-on={on}
          aria-pressed={on}
          aria-label={`${lightLabel(light.node)}: ${on ? t('unit.on') : t('unit.off')}`}
          disabled={busy !== null || !enabled}
          onclick={() => toggle(light.node, !on)}
        >
          <span class="torch__scene" aria-hidden="true">
            <svg class="torch__icon" viewBox="0 0 32 32">
              <path class="torch__body" d="M7 10h9v12H7zM16 8l6 3v10l-6 3z" />
              <path class="torch__lens" d="M22 12h3v8h-3z" />
              <path class="torch__beam" d="M27 10h4M27 16h6M27 22h4" />
            </svg>
          </span>
          <span class="torch__copy">
            <span class="torch__name">{lightLabel(light.node)}</span>
            <span class="torch__mode">{on ? t('unit.on') : t('unit.off')}</span>
          </span>
          <span class="torch__switch" aria-hidden="true"><span></span></span>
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
    gap: 6px;
  }

  .torch {
    display: grid;
    grid-template-columns: 44px minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--pp-space-2);
    width: 100%;
    padding: 6px 8px;
    border: 1px solid var(--pp-line);
    background: var(--pp-bg);
    text-align: start;
    transition:
      border-color var(--pp-motion-fast) var(--pp-ease),
      background-color var(--pp-motion-fast) var(--pp-ease);
  }

  .torch:hover:not(:disabled),
  .torch:focus-visible {
    border-color: var(--pp-line-strong);
  }

  .torch.is-on {
    border-color: var(--pp-accent);
    background: color-mix(in srgb, var(--pp-accent) 5%, transparent);
  }

  .torch__scene {
    display: grid;
    place-items: center;
    width: 40px;
    height: 34px;
  }

  .torch__icon {
    width: 32px;
    height: 30px;
    overflow: visible;
  }

  .torch__body {
    fill: none;
    stroke: var(--pp-ink);
    stroke-width: 1.4;
  }

  .torch__lens {
    fill: var(--pp-line-strong);
    transition: fill var(--pp-motion-fast) var(--pp-ease);
  }

  .torch__beam {
    stroke: var(--pp-accent);
    stroke-width: 1.6;
    stroke-linecap: round;
    opacity: 0;
    transition: opacity var(--pp-motion-fast) var(--pp-ease);
  }

  .torch.is-on .torch__lens {
    fill: var(--pp-accent);
  }

  .torch.is-on .torch__beam {
    opacity: 1;
    animation: beam 1.8s ease-in-out infinite;
  }

  .torch__copy {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .torch__name {
    font-size: var(--pp-text-small);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .torch__mode {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
  }

  .torch__switch {
    width: 30px;
    height: 16px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    padding: 2px;
    display: flex;
  }

  .torch__switch span {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--pp-line-strong);
    transition: transform var(--pp-motion-fast) var(--pp-ease), background-color var(--pp-motion-fast) var(--pp-ease);
  }

  .torch.is-on .torch__switch span {
    transform: translateX(14px);
    background: var(--pp-accent);
  }

  @keyframes beam {
    0%, 100% { opacity: 0.55; }
    50% { opacity: 1; }
  }

  .empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .error {
    color: var(--pp-danger);
    font-size: 12px;
  }

  @media (prefers-reduced-motion: reduce) {
    .torch,
    .torch__lens,
    .torch__beam,
    .torch__switch span {
      transition: none;
    }
    .torch.is-on .torch__beam {
      animation: none;
    }
  }
</style>
