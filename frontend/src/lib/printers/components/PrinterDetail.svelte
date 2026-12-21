<script lang="ts">
  import { navigate } from '$app/router.svelte';
  import type { PrinterSnapshot, PrinterWidget } from '$lib/api/printers';
  import { reconnectPrinter } from '$lib/api/client';
  import { t } from '$lib/i18n';

  import { connectionLabel, duration, linkProblem, stateLabel, widgetAvailable } from '../format';
  import {
    addWidget,
    definitionFor,
    moveWidget,
    PRINTER_WIDGET_LIBRARY,
    removeWidget,
    showWidget,
    updateWidgetSettings,
    type WidgetRect,
  } from '../layout';
  import { historyFor, printersState, resetWorkspace, updateWorkspace } from '../store.svelte';
  import AmsWidget from './AmsWidget.svelte';
  import CameraWidget from './CameraWidget.svelte';
  import ChartWidget from './ChartWidget.svelte';
  import ControlsWidget from './ControlsWidget.svelte';
  import FansWidget from './FansWidget.svelte';
  import InfoWidget from './InfoWidget.svelte';
  import JobWidget from './JobWidget.svelte';
  import LightsWidget from './LightsWidget.svelte';
  import PresetsWidget from './PresetsWidget.svelte';
  import MacrosWidget from './MacrosWidget.svelte';
  import TemperaturesWidget from './TemperaturesWidget.svelte';
  import WidgetBoard from './WidgetBoard.svelte';

  let {
    snapshot,
    online,
    onedit,
    ondelete,
    onreauth,
  }: {
    snapshot: PrinterSnapshot;
    online: boolean;
    onedit: () => void;
    ondelete: () => void;
    onreauth: () => void;
  } = $props();

  let editing = $state(false);
  let library = $state(false);
  let confirming = $state(false);
  let reconnecting = $state(false);

  // Переподключение по кнопке: при любом состоянии, без ожидания паузы повтора (#63).
  async function reconnect() {
    if (reconnecting) return;
    reconnecting = true;
    try {
      await reconnectPrinter(snapshot.printer.id);
    } catch (cause) {
      console.warn('[printers] reconnect failed', cause);
    } finally {
      reconnecting = false;
    }
  }

  const workspace = $derived(printersState.workspace);
  const points = $derived(historyFor(snapshot.printer.id));
  const active = $derived(
    ['RUNNING', 'PREPARE', 'PAUSE'].includes((snapshot.telemetry.state ?? '').toUpperCase()),
  );
  const present = $derived(
    new Set(workspace?.widgets.filter((widget) => !widget.hidden).map((widget) => widget.kind) ?? []),
  );
  const available = $derived(
    PRINTER_WIDGET_LIBRARY.filter(
      // То же правило, что и при отрисовке: иначе скрытые «Макросы» Bambu
      // (встроенные сценарии без макросов прошивки) нельзя было вернуть.
      (definition) => !present.has(definition.kind) && widgetAvailable(definition.kind, snapshot),
    ),
  );

  function move(id: string, rect: WidgetRect) {
    if (workspace) updateWorkspace(moveWidget(workspace, id, rect));
  }

  function remove(id: string) {
    if (workspace) updateWorkspace(removeWidget(workspace, id));
  }

  function add(kind: PrinterWidget['kind']) {
    if (!workspace) return;
    // Скрытый по умолчанию виджет возвращается на сетку, а не дублируется.
    const hidden = workspace.widgets.find((widget) => widget.kind === kind && widget.hidden);
    updateWorkspace(hidden ? showWidget(workspace, hidden) : addWidget(workspace, kind));
  }

  function changeSettings(widget: PrinterWidget, settings: PrinterWidget['settings']): void {
    if (workspace) updateWorkspace(updateWidgetSettings(workspace, widget.id, settings));
  }
</script>

<section class="printer-page">
  <header class="printer-page__head">
    <button type="button" class="back" onclick={() => navigate('printers')}>
      <span aria-hidden="true">←</span> {t('printers.back')}
    </button>
    <div class="titles">
      <h1>{snapshot.printer.name}</h1>
      <p class="pp-label">
        {connectionLabel(snapshot)} · {snapshot.printer.serial}
      </p>
    </div>
    <div class="state">
      <span class="dot" class:is-online={online && snapshot.connection === 'connected'}></span>
      <span>{stateLabel(snapshot.telemetry.state)}</span>
      {#if active && snapshot.telemetry.remaining_minutes !== null}
        <span class="muted">{duration(snapshot.telemetry.remaining_minutes)}</span>
      {/if}
      {#if linkProblem(snapshot, online)}
        <span class="warn">{linkProblem(snapshot, online)}</span>
      {/if}
    </div>
    <div class="layout-actions">
      {#if snapshot.printer.connection.type === 'cloud' && snapshot.connection === 'authentication_required'}
        <button type="button" class="pill" onclick={onreauth}>{t('printers.login')}</button>
      {/if}
      <button type="button" class="pill" disabled={reconnecting} onclick={reconnect} title={t('printers.reconnect.hint')}>
        ↻ {t('printers.reconnect')}
      </button>
      <button type="button" class="pill" onclick={onedit}>{t('printers.edit')}</button>
      {#if confirming}
        <button type="button" class="pill" onclick={ondelete}>{t('printers.confirm_delete')}</button>
        <button type="button" class="pill" onclick={() => (confirming = false)}>{t('printers.cancel')}</button>
      {:else}
        <button type="button" class="pill" onclick={() => (confirming = true)}>{t('printers.delete')}</button>
      {/if}
      <button type="button" class="pill" aria-pressed={editing} onclick={() => (editing = !editing)}>
        {editing ? t('printers.done_editing') : t('printers.edit_layout')}
      </button>
      {#if editing}
        <button type="button" class="pill" onclick={() => (library = !library)}>
          {t('printers.add_widget')}
        </button>
        <button type="button" class="pill" onclick={() => void resetWorkspace()}>
          {t('printers.reset_layout')}
        </button>
      {/if}
    </div>
  </header>

  {#if printersState.layoutError}
    <p class="layout-error" role="status">{t('printers.layout_error')}</p>
  {/if}

  {#if library && editing}
    <div class="library" aria-label={t('printers.add_widget')}>
      {#each available as definition (definition.kind)}
        <button type="button" class="library__item" onclick={() => add(definition.kind)}>
          <span class="library__code">{definition.index} · {definition.code}</span>
          <span class="library__title">{t(definition.titleKey)}</span>
          <span class="library__description">{t(definition.descriptionKey)}</span>
        </button>
      {:else}
        <p class="muted">{t('printers.already_added')}</p>
      {/each}
    </div>
  {/if}

  {#if workspace}
    <WidgetBoard {workspace} {editing} onmove={move} onremove={remove}>
      {#snippet render(widget: PrinterWidget)}
        {#if widget.kind === 'job'}
          <JobWidget {snapshot} />
        {:else if widget.kind === 'temperatures'}
          <TemperaturesWidget {snapshot} />
        {:else if widget.kind === 'ams'}
          <AmsWidget {snapshot} />
        {:else if widget.kind === 'camera'}
          <CameraWidget {snapshot} />
        {:else if widget.kind === 'chart'}
          <ChartWidget
            {points}
            {snapshot}
            settings={widget.settings}
            onSettings={(settings) => changeSettings(widget, settings)}
          />
        {:else if widget.kind === 'controls'}
          <ControlsWidget
            {snapshot}
            settings={widget.settings}
            onSettings={(settings) => changeSettings(widget, settings)}
          />
        {:else if widget.kind === 'fans'}
          <FansWidget {snapshot} />
        {:else if widget.kind === 'lights'}
          <LightsWidget {snapshot} />
        {:else if widget.kind === 'presets'}
          <PresetsWidget {snapshot} />
        {:else if widget.kind === 'macros'}
          <MacrosWidget {snapshot} />
        {:else if widget.kind === 'info'}
          <InfoWidget {snapshot} />
        {/if}
      {/snippet}
    </WidgetBoard>
  {:else}
    <p class="muted">{t('printers.checking')}</p>
  {/if}
</section>

<style>
  .printer-page {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-4);
    padding: var(--pp-space-6) var(--pp-space-6) var(--pp-space-8);
    min-width: 0;
  }

  .printer-page__head {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    flex-wrap: wrap;
    padding-block-end: var(--pp-space-3);
    border-bottom: 1px solid var(--pp-line);
  }

  .back {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    transition: border-color var(--pp-transition), color var(--pp-transition);
  }

  .back:hover {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .titles {
    min-width: 0;
  }

  .titles h1 {
    font-size: 24px;
    font-weight: 500;
    letter-spacing: -0.02em;
  }

  .titles p {
    margin-block-start: 2px;
  }

  .state {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    margin-inline-start: auto;
    font-family: var(--pp-font-data);
    font-size: 12px;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .dot.is-online {
    background: var(--pp-accent);
    box-shadow: 0 0 0 3px var(--pp-accent-soft);
  }

  .warn {
    color: var(--pp-danger);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .layout-actions {
    display: flex;
    gap: var(--pp-space-2);
    flex-wrap: wrap;
  }

  .pill {
    padding: 6px 14px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    transition: background var(--pp-transition), border-color var(--pp-transition), color var(--pp-transition);
  }

  .pill:hover {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .pill[aria-pressed='true'] {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .library {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 220px), 1fr));
    gap: var(--pp-space-2);
    padding: var(--pp-space-3);
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
  }

  .library__item {
    display: flex;
    flex-direction: column;
    gap: 2px;
    text-align: start;
    padding: var(--pp-space-2) var(--pp-space-3);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    transition: border-color var(--pp-transition), background var(--pp-transition);
  }

  .library__item:hover {
    border-color: var(--pp-accent);
    background: var(--pp-accent-soft);
  }

  .library__code {
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.14em;
    color: var(--pp-ink-muted);
  }

  .library__title {
    font-weight: 600;
    font-size: 13px;
  }

  .library__description {
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .muted {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .layout-error {
    color: var(--pp-danger);
    font-size: var(--pp-text-small);
  }

  @media (max-width: 900px) {
    .printer-page {
      padding: var(--pp-space-4);
    }

    .printer-page__head {
      align-items: flex-start;
    }

    .state {
      margin-inline-start: 0;
    }
  }
</style>
