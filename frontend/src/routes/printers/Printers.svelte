<script lang="ts">
  import { onMount } from 'svelte';

  import { navigate, routerState } from '$app/router.svelte';
  import type { PrintJob } from '$lib/api/client';
  import { deletePrinter, getHistory } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { Printer, PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';
  import AddPrinterDialog from '$lib/printers/components/AddPrinterDialog.svelte';
  import FleetCard from '$lib/printers/components/FleetCard.svelte';
  import PrinterDetail from '$lib/printers/components/PrinterDetail.svelte';
  import {
    findSnapshot,
    loadWorkspace,
    printersState,
    startPrinterStream,
  } from '$lib/printers/store.svelte';

  /** Экран одного принтера: у телефона он свой. */
  let { Detail = PrinterDetail }: { Detail?: typeof PrinterDetail } = $props();

  let dialog = $state<{ snapshot?: PrinterSnapshot; reauth?: boolean } | null>(null);
  let askAnother = $state(false);
  let error = $state('');
  let deleting = $state(false);
  let jobs = $state<PrintJob[]>([]);

  onMount(() => {
    const stop = startPrinterStream();
    void loadWorkspace();
    // Обложка последней печати — украшение: без неё карточка остаётся полной.
    const loadJobs = () => void getHistory({ days: 90 }).then((history) => (jobs = history.items), () => {});
    loadJobs();
    const timer = setInterval(loadJobs, 60_000);
    return () => {
      clearInterval(timer);
      stop();
    };
  });

  const detail = $derived(routerState.printerId ? findSnapshot(routerState.printerId) : undefined);
  const fleet = $derived(printersState.snapshots);

  function saved(printer: Printer) {
    const others = printersState.snapshots.some((snapshot) => snapshot.printer.id !== printer.id);
    dialog = null;
    // Единственный принтер открывается сразу: пользователю не нужен лишний
    // экран выбора между одним и тем же.
    if (!others) {
      navigate('printers', printer.id);
      return;
    }
    askAnother = true;
  }

  async function remove(snapshot: PrinterSnapshot) {
    if (deleting) return;
    deleting = true;
    error = '';
    try {
      await deletePrinter(snapshot.printer.id);
      navigate('printers');
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      deleting = false;
    }
  }
</script>

{#if routerState.printerId}
  {#if detail}
    <Detail
      snapshot={detail}
      online={printersState.online}
      onedit={() => (dialog = { snapshot: detail })}
      onreauth={() => (dialog = { snapshot: detail, reauth: true })}
      ondelete={() => void remove(detail)}
    />
  {:else}
    <section class="pp-page">
      <header class="page-head">
        <div>
          <h1 class="pp-page__title">{t('printers.title')}</h1>
          <p class="pp-page__subtitle">
            {printersState.online ? t('printers.checking') : t('printers.offline')}
          </p>
        </div>
        <button type="button" class="add" onclick={() => navigate('printers')}>
          {t('printers.back')}
        </button>
      </header>
    </section>
  {/if}
{:else}
  <section class="pp-page">
    <header class="page-head">
      <div>
        <h1 class="pp-page__title">{t('printers.title')}</h1>
        <p class="pp-page__subtitle">{t('printers.subtitle')}</p>
      </div>
      <button type="button" class="add" onclick={() => (dialog = {})}>
        <span class="add__glyph" aria-hidden="true">+</span>
        {t('printers.add')}
      </button>
    </header>

    {#if !printersState.online}
      <p class="notice" role="status">{t('printers.offline')}</p>
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#if fleet.length === 0}
      <div class="empty pp-dots">
        <span class="empty__glyph" aria-hidden="true"></span>
        <p>{t('printers.empty')}</p>
        <button type="button" class="add" onclick={() => (dialog = {})}>
          <span class="add__glyph" aria-hidden="true">+</span>
          {t('printers.add')}
        </button>
      </div>
    {:else}
      <div class="fleet pp-stagger">
        {#each fleet as snapshot (snapshot.printer.id)}
          <FleetCard
            {snapshot}
            job={jobs.find((job) => job.printer_id === snapshot.printer.id)}
            onopen={() => navigate('printers', snapshot.printer.id)}
            onedit={() => (dialog = { snapshot })}
            ondelete={() => void remove(snapshot)}
          />
        {/each}
      </div>
    {/if}
  </section>
{/if}

{#if dialog}
  <AddPrinterDialog
    editing={dialog.snapshot}
    reauth={dialog.reauth}
    onclose={() => (dialog = null)}
    onsaved={saved}
  />
{/if}

{#if askAnother}
  <div class="overlay">
    <div class="ask" role="dialog" aria-modal="true" aria-labelledby="ask-title">
      <h2 id="ask-title">{t('printers.add_another_title')}</h2>
      <p>{t('printers.add_another_body')}</p>
      <div class="ask__actions">
        <button type="button" class="ghost" onclick={() => { askAnother = false; navigate('printers'); }}>
          {t('printers.add_another_no')}
        </button>
        <button type="button" class="primary" onclick={() => { askAnother = false; dialog = {}; }}>
          {t('printers.add_another_yes')}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .page-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--pp-space-4);
  }

  .add {
    display: inline-flex;
    align-items: center;
    gap: var(--pp-space-2);
    padding: 9px 18px;
    border: 1px solid var(--pp-ink);
    border-radius: 999px;
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    transition:
      background var(--pp-transition),
      border-color var(--pp-transition),
      transform var(--pp-transition);
    flex: none;
  }

  .add:hover {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
    transform: translateY(-1px);
  }

  .add__glyph {
    font-size: 15px;
    line-height: 1;
  }

  .fleet {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 480px), 1fr));
    gap: var(--pp-space-4);
  }

  .notice {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .error {
    color: var(--pp-danger);
    font-size: var(--pp-text-small);
  }

  .empty {
    display: grid;
    justify-items: start;
    gap: var(--pp-space-3);
    padding: var(--pp-space-6);
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius-lg);
    max-width: 560px;
  }

  .empty p {
    color: var(--pp-ink-muted);
  }

  .empty__glyph {
    width: 56px;
    height: 60px;
    border: 2px solid var(--pp-line-strong);
    border-radius: var(--pp-radius);
    position: relative;
  }

  .empty__glyph::before {
    content: '';
    position: absolute;
    inset: 10px 7px 9px;
    border: 1px solid var(--pp-line-strong);
    border-block-end-width: 6px;
  }

  .overlay {
    position: fixed;
    inset: 0;
    z-index: 30;
    display: grid;
    place-items: center;
    padding: var(--pp-space-4);
    background: color-mix(in srgb, var(--pp-bg) 70%, transparent);
  }

  .ask {
    width: min(440px, 100%);
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    padding: var(--pp-space-5);
    background: var(--pp-surface);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-lg);
  }

  .ask h2 {
    font-size: 20px;
    font-weight: 500;
  }

  .ask p {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .ask__actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--pp-space-2);
  }

  .primary,
  .ghost {
    padding: 8px 16px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .primary {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .primary:hover {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
  }

  .ghost:hover {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  @media (max-width: 900px) {
    .page-head {
      flex-direction: column;
      align-items: stretch;
    }

    .add {
      align-self: flex-start;
    }
  }
</style>
