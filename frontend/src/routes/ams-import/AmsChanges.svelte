<script lang="ts">
  /** Предложение сохранить катушки, которые поставили в AMS вместо прежних. */
  import { amsImportHref } from '$app/router';
  import { confirmAmsImport, getAmsChanges } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { AmsSlotChange } from '$lib/api/printers';
  import { t } from '$lib/i18n';
  import { revision } from '$lib/stores/changes.svelte';
  import Button from '$lib/ui/Button.svelte';

  const POLL_MS = 15_000;

  let changes = $state<AmsSlotChange[]>([]);
  let busy = $state(false);
  let error = $state('');
  /** Один диалог на принтер, даже если сменили все слоты. */
  const printers = $derived([...new Set(changes.map((change) => change.printer_id))]);

  const slotName = (change: AmsSlotChange) =>
    `${String.fromCharCode(65 + change.ams_unit)}${change.slot + 1}`;

  async function refresh(): Promise<void> {
    // Нет связи с ядром — об этом уже говорит сайдбар.
    changes = await getAmsChanges().catch(() => changes);
  }

  $effect(() => {
    void revision('ams');
    void refresh();
    const timer = setInterval(() => void refresh(), POLL_MS);
    return () => clearInterval(timer);
  });

  async function skip(printer: string): Promise<void> {
    busy = true;
    error = '';
    try {
      await confirmAmsImport(
        printer,
        changes
          .filter((change) => change.printer_id === printer)
          .map(({ ams_unit, slot }) => ({ ams_unit, slot, action: 'skip' })),
      );
      await refresh();
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }
</script>

{#each printers as printer (printer)}
  <section class="card" aria-live="polite" aria-label={t('amsChanges.title')}>
    <strong>{t('amsChanges.title')}</strong>
    <ul>
      {#each changes.filter((change) => change.printer_id === printer) as change (`${change.ams_unit}:${change.slot}`)}
        <li>
          <span class="swatch" style:background={change.color_hex ?? 'var(--pp-ink-muted)'} aria-hidden="true"></span>
          {t('amsChanges.slot', { slot: slotName(change), material: change.material ?? '—' })}
          {#if change.remaining_percent !== null}· {change.remaining_percent} %{/if}
        </li>
      {/each}
    </ul>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="buttons">
      <Button variant="solid" onclick={() => (window.location.hash = amsImportHref(printer))}>{t('amsChanges.save')}</Button>
      <Button disabled={busy} onclick={() => void skip(printer)}>{t('amsImport.action.skip')}</Button>
    </div>
  </section>
{/each}

<style>
  .card {
    display: grid;
    gap: 8px;
    padding: 14px 16px;
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface-opaque, var(--pp-surface));
    box-shadow: var(--pp-shadow-hover);
    color: var(--pp-ink);
    font-size: 0.9rem;
  }

  ul {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .swatch {
    display: inline-block;
    width: 12px;
    height: 12px;
    margin-inline-end: 4px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    vertical-align: -1px;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .error {
    margin: 0;
    color: var(--pp-danger);
  }
</style>
