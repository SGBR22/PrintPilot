<script lang="ts">
  /** Приём печати из Bambu Studio: включение, сертификат, что видно сейчас. */
  import type { BridgeView } from '$lib/api/client';
  import { getBridge, selectBridgePrinter } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import Button from '$lib/ui/Button.svelte';

  const REFRESH_MS = 3000;

  let view = $state<BridgeView | null>(null);
  let chosen = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);
  let copied = $state(false);

  const printers = $derived(
    printersState.snapshots
      .map((snapshot) => snapshot.printer)
      .filter(({ connection }) => connection.type === 'cloud' || connection.protocol === 'bambu'),
  );
  const target = $derived(chosen || view?.printer_id || printers[0]?.id || '');

  $effect(() => startPrinterStream());
  $effect(() => {
    let current = true;
    const load = (): void => {
      if (busy) return;
      getBridge().then(
        (next) => {
          if (!current || busy) return;
          view = next;
        },
        (cause) => {
          if (current) error = errorMessage(cause);
        },
      );
    };
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => {
      current = false;
      clearInterval(timer);
    };
  });

  async function select(printerId: string | null): Promise<void> {
    busy = true;
    error = null;
    try {
      view = await selectBridgePrinter(printerId);
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }

  async function copy(text: string): Promise<void> {
    await navigator.clipboard.writeText(text);
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }
</script>

<section class="panel pp-enter">
  <h2>{t('bridge.title')} <span class="pp-chip">{t('bridge.experimental')}</span></h2>
  <p>{t('bridge.about')}</p>

  <div class="row">
    <select
      value={target}
      disabled={busy || printers.length === 0}
      aria-label={t('history.filter.printer')}
      onchange={(event) => {
        chosen = event.currentTarget.value;
        if (view?.printer_id) void select(chosen);
      }}
    >
      {#each printers as printer (printer.id)}<option value={printer.id}>{printer.name}</option>{/each}
    </select>
    <label class="switch">
      <span>{t('bridge.enable')}</span>
      <input
        type="checkbox"
        role="switch"
        checked={Boolean(view?.printer_id)}
        disabled={busy || !target}
        onchange={() => void select(view?.printer_id ? null : target)}
      />
    </label>
  </div>
  {#if printers.length === 0}<p class="muted">{t('bridge.no_printers')}</p>{/if}
  {#if error}<p class="bad" role="alert">{error}</p>{/if}
  {#if view?.error}<p class="bad" role="alert">{t(`bridge.error.${view.error}`)}</p>{/if}

  {#if view?.listening}
    <p class="muted">{t('bridge.limits')}</p>
    <ol>
      <li class:done={view.trusted === true}>
        <b>{t('bridge.step.trust')}</b>
        {#if view.trusted === true}
          <p class="muted">{t('bridge.trusted')}</p>
        {:else if view.trust_command}
          <p class="muted">{t('bridge.trust.hint')}</p>
          <pre>{view.trust_command}</pre>
          <Button onclick={() => void copy(view?.trust_command ?? '')}>{t(copied ? 'bridge.copied' : 'bridge.copy')}</Button>
        {:else}
          <p class="muted">{t('bridge.trust.manual')}</p>
          <pre>{view.certificate_path}</pre>
        {/if}
      </li>
      <li class:done={view.connected}>
        <b>{t('bridge.step.connect')}</b>
        <p class="muted">{t('bridge.connect.hint', { name: view.name ?? '', address: view.address ?? '' })}</p>
      </li>
      <li class:done={Boolean(view.last_file)}>
        <b>{t('bridge.step.print')}</b>
        <p class="muted">{view.last_file ? t('bridge.last', { name: view.last_file }) : t('bridge.print.hint')}</p>
      </li>
    </ol>
    <p class="state"><i class:on={view.connected}></i>{t(view.connected ? 'bridge.connected' : 'bridge.waiting')}</p>
    <p class={view.developer_mode === false ? 'bad' : 'muted'}>
      {t(view.developer_mode === false ? 'bridge.developer.off' : 'bridge.developer.hint')}
    </p>
  {/if}
</section>

<style>
  .panel {
    display: grid;
    gap: var(--pp-space-4);
    padding: var(--pp-space-5);
    border: var(--pp-card-border);
    border-radius: var(--pp-radius);
    background: var(--pp-card, var(--pp-surface));
    box-shadow: var(--pp-shadow);
    font-size: 14px;
  }

  h2 {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin: 0;
    font-size: 18px;
  }

  p {
    max-width: 72ch;
    margin: 0;
  }

  .muted {
    color: var(--pp-ink-muted);
  }

  .bad {
    color: var(--pp-danger);
  }

  .row,
  .switch {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--pp-space-4);
  }

  select {
    min-width: 200px;
    padding: 8px 12px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    background: var(--pp-surface-opaque, var(--pp-surface));
    color: var(--pp-ink);
    font: inherit;
  }

  ol {
    display: grid;
    gap: var(--pp-space-4);
    margin: 0;
    padding: 0;
    list-style: none;
    counter-reset: step;
  }

  @media (min-width: 1500px) {
    ol {
      grid-template-columns: repeat(3, minmax(0, 1fr));
      gap: var(--pp-space-6);
    }
  }

  li {
    position: relative;
    display: grid;
    justify-items: start;
    gap: 8px;
    padding-left: 42px;
    counter-increment: step;
  }

  li::before {
    content: counter(step);
    position: absolute;
    left: 0;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    font-size: 13px;
  }

  li.done::before {
    content: '✓';
    border-color: var(--pp-success);
    color: var(--pp-success);
  }

  pre {
    max-width: 100%;
    margin: 0;
    padding: 10px 12px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface-2);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .state {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .state i {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .state i.on {
    background: var(--pp-success);
  }
</style>
