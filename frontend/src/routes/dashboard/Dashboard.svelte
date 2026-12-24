<script lang="ts">
  /**
   * Главная страница — рабочее пространство мастерской.
   *
   * Страница состоит из двух режимов. Обычный — только данные и содержимое
   * виджетов. Режим редактирования добавляет сетку, ручки перемещения и
   * изменения размера, инструменты виджета и кнопки сохранения/отмены.
   *
   * Техническая диагностика ядра переехала в «Настройки → Диагностика»:
   * на главной странице остаётся только то, что относится к мастерской.
   */

  import { onMount } from 'svelte';

  import { navigate } from '$app/router.svelte';
  import type { LocaleCode, SpoolInput, WidgetInstance, WidgetKind } from '$lib/api/types';
  import { isPrinterKind } from '$lib/api/types';
  import type { ContentDensity, GridRect } from '$lib/dashboard/grid';
  import PrinterWidgetHost from '$lib/dashboard/components/PrinterWidgetHost.svelte';
  import { profileName, rowCount } from '$lib/dashboard/layout';
  import { definitionFor } from '$lib/dashboard/registry';
  import { formatDateTime } from '$lib/format';
  import { t } from '$lib/i18n';
  import { startPrinterStream } from '$lib/printers/store.svelte';
  import {
    addWidget,
    beginEdit,
    cancelEdit,
    currentProfile,
    currentState,
    dashboardState,
    isEditing,
    loadDashboard,
    moveWidget,
    removeWidget,
    resetLayout,
    saveEdit,
    toggleHidden,
  } from '$lib/stores/dashboard.svelte';
  import { loadSpools, saveSpool, spoolsState } from '$lib/stores/spools.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';
  import SpoolDialog from '$lib/ui/SpoolDialog.svelte';

  import ProfileMenu from '$lib/dashboard/components/ProfileMenu.svelte';
  import WidgetLibrary from '$lib/dashboard/components/WidgetLibrary.svelte';
  import WidgetSettingsDialog from '$lib/dashboard/components/WidgetSettingsDialog.svelte';
  import WorkspaceGrid from '$lib/dashboard/components/WorkspaceGrid.svelte';
  import LowStockWidget from '$lib/dashboard/components/widgets/LowStockWidget.svelte';
  import MaterialBreakdownWidget from '$lib/dashboard/components/widgets/MaterialBreakdownWidget.svelte';
  import QuickActionsWidget from '$lib/dashboard/components/widgets/QuickActionsWidget.svelte';
  import ActiveJobsWidget from '$lib/dashboard/components/widgets/ActiveJobsWidget.svelte';
  import AttentionWidget from '$lib/dashboard/components/widgets/AttentionWidget.svelte';
  import PrintHistoryWidget from '$lib/dashboard/components/widgets/PrintHistoryWidget.svelte';
  import FilamentUsageWidget from '$lib/dashboard/components/widgets/FilamentUsageWidget.svelte';
  import FleetWidget from '$lib/dashboard/components/widgets/FleetWidget.svelte';
  import OverviewSummary from '$lib/dashboard/components/OverviewSummary.svelte';
  import SpoolDetailWidget from '$lib/dashboard/components/widgets/SpoolDetailWidget.svelte';
  import StockSummaryWidget from '$lib/dashboard/components/widgets/StockSummaryWidget.svelte';

  type PendingAction =
    | { kind: 'reset' }
    | { kind: 'remove'; widget: WidgetInstance }
    | null;

  let libraryOpen = $state(false);
  let settingsFor = $state<WidgetInstance | null>(null);
  let spoolDialogOpen = $state(false);
  let pending = $state<PendingAction>(null);
  let saving = $state(false);
  let lastSync = $state<Date | null>(null);

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const editing = $derived(isEditing());
  const workspace = $derived(currentState());
  const profile = $derived(currentProfile());
  const widgets = $derived(profile?.widgets ?? []);
  const visibleWidgets = $derived(widgets.filter((widget) => !widget.hidden));
  const hiddenWidgets = $derived(widgets.filter((widget) => widget.hidden));
  const rows = $derived(rowCount(workspace));
  const currentName = $derived(
    profile ? profileName(profile, t('dashboard.profile.default')) : t('dashboard.profile.default'),
  );
  const lastSyncLabel = $derived(
    lastSync
      ? new Intl.DateTimeFormat(locale === 'ru' ? 'ru-RU' : 'en-US', {
          timeStyle: 'short',
        }).format(lastSync)
      : '—',
  );
  const lastSyncTitle = $derived(lastSync ? formatDateTime(lastSync.toISOString(), locale) : '');

  onMount(() => {
    void refresh();
    const stopPrinters = startPrinterStream();
    window.addEventListener('focus', handleFocus);
    return () => {
      stopPrinters();
      window.removeEventListener('focus', handleFocus);
    };
  });

  function handleFocus(): void {
    if (!lastSync || Date.now() - lastSync.getTime() > 30_000) {
      void loadSpools();
    }
  }

  async function refresh(): Promise<void> {
    await Promise.all([loadDashboard(), loadSpools()]);
    lastSync = new Date();
  }

  function startEdit(): void {
    beginEdit();
  }

  async function persist(): Promise<void> {
    saving = true;
    try {
      await saveEdit();
    } finally {
      saving = false;
    }
  }

  function cancel(): void {
    cancelEdit();
    settingsFor = null;
  }

  function openSettings(widget: WidgetInstance): void {
    // Вне режима редактирования выбор сохраняется сразу: раньше он молча уходил
    // в черновик и терялся при перезапуске, если не нажать «Сохранить».
    settingsFor = widget;
  }

  function openSettingsById(widgetId: string): void {
    const widget = widgets.find((item) => item.id === widgetId);
    if (widget) openSettings(widget);
  }

  function add(kind: WidgetKind): void {
    addWidget(kind);
  }

  function move(widgetId: string, rect: GridRect): void {
    moveWidget(widgetId, rect);
  }

  function hide(widgetId: string): void {
    toggleHidden(widgetId);
  }

  function askRemove(widgetId: string): void {
    const widget = widgets.find((item) => item.id === widgetId);
    if (widget) pending = { kind: 'remove', widget };
  }

  function confirmPending(): void {
    if (!pending) return;
    if (pending.kind === 'remove') removeWidget(pending.widget.id);
    pending = null;
  }

  async function confirmReset(): Promise<void> {
    pending = null;
    await resetLayout();
  }

  function openMaterials(spoolId?: string): void {
    navigate('materials');
    if (spoolId) {
      window.location.hash = `#/materials?focus=${encodeURIComponent(spoolId)}`;
    }
  }

  function openSpoolDialog(): void {
    spoolDialogOpen = true;
  }

  async function handleSpoolSave(input: SpoolInput, version: string): Promise<string | null> {
    const failure = await saveSpool(input, null, version);
    if (!failure) spoolDialogOpen = false;
    return failure;
  }

  function widgetName(widget: WidgetInstance): string {
    return t(definitionFor(widget.kind).titleKey);
  }
</script>

<div class="pp-workspace">
  <header class="pp-workspace__header">
    <div class="pp-workspace__heading">
      <span class="pp-label">{editing ? t('kicker.edit') : t('kicker.workshop')}</span>
      <h1 class="pp-workspace__title">{t('dashboard.title')}</h1>
      <p class="pp-workspace__subtitle">{t('dashboard.subtitle')}</p>

      <div class="pp-workspace__meta">
        <ProfileMenu />
        <span class="pp-workspace__divider" aria-hidden="true"></span>
        <span class="pp-label">{t('dashboard.updated')}</span>
        <span class="pp-w-value" title={lastSyncTitle}>{lastSyncLabel}</span>
        <button
          type="button"
          class="pp-widget__tool"
          title={t('dashboard.refresh')}
          aria-label={t('dashboard.refresh')}
          onclick={() => void refresh()}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M20 12a8 8 0 1 1-2.4-5.7 M20 4v5h-5" />
          </svg>
        </button>
      </div>
      <OverviewSummary />
    </div>

    <div class="pp-workspace__actions">
      <Button onclick={() => (libraryOpen = true)}>+ {t('dashboard.addWidget')}</Button>

      {#if editing}
        <Button onclick={cancel} disabled={saving}>{t('dashboard.cancel')}</Button>
        <Button
          onclick={() => (pending = { kind: 'reset' })}
          disabled={saving}
          title={t('dashboard.reset')}
        >
          {t('dashboard.reset.short')}
        </Button>
        <Button variant="solid" onclick={() => void persist()} disabled={saving}>
          {saving ? t('settings.state.saving') : t('dashboard.save')}
        </Button>
      {:else}
        <Button variant="solid" onclick={startEdit}>{t('dashboard.customize')}</Button>
      {/if}
    </div>
  </header>

  {#if editing}
    <div class="pp-workspace__editbar">
      <span class="pp-label">◧ {t('dashboard.editMode')}</span>
      <span class="pp-workspace__editbar-text">
        <span>{t('dashboard.editMode.hint')}</span>
      </span>
      <span class="pp-w-caption editbar__counter">
        {t('dashboard.widget.hiddenSection')}: {hiddenWidgets.length}
      </span>
    </div>
  {/if}

  {#if dashboardState.saveError}
    <div class="notice" role="alert">
      <div>
        <h2>{t('dashboard.saveFailed')}</h2>
        <p>{dashboardState.saveError}</p>
      </div>
      {#if editing}
        <Button variant="solid" onclick={() => void persist()} disabled={saving}>
          {t('dashboard.retry')}
        </Button>
      {/if}
    </div>
  {/if}

  {#if dashboardState.status === 'error' && !dashboardState.loaded}
    <div class="notice" role="alert">
      <div>
        <h2>{t('dashboard.offline.title')}</h2>
        <p>{dashboardState.error ?? t('dashboard.offline.hint')}</p>
      </div>
      <Button variant="solid" onclick={() => void refresh()}>{t('dashboard.retry')}</Button>
    </div>
  {:else if !dashboardState.loaded}
    <p class="pp-w-caption">{t('dashboard.loading')}</p>
  {:else if visibleWidgets.length === 0}
    <section class="empty-board">
      <span class="pp-label">{t('kicker.empty')}</span>
      <h2>{t('dashboard.widget.stock.empty')}</h2>
      <p>{t('dashboard.library.hint')}</p>
      <Button variant="solid" onclick={() => (libraryOpen = true)}>
        + {t('dashboard.addWidget')}
      </Button>
    </section>
  {:else}
    <WorkspaceGrid
      widgets={widgets}
      limits={dashboardState.limits}
      {editing}
      {rows}
      onrect={move}
      onsettings={openSettingsById}
      onhide={hide}
      onremove={askRemove}
    >
      {#snippet content(widget: WidgetInstance, density: ContentDensity)}
        {#if widget.kind === 'stock_summary'}
          <StockSummaryWidget {density} onadd={openSpoolDialog} />
        {:else if widget.kind === 'spool_detail'}
          <SpoolDetailWidget
            {widget}
            {density}
            onopen={(spoolId) => openMaterials(spoolId)}
            onconfigure={() => openSettings(widget)}
          />
        {:else if widget.kind === 'low_stock'}
          <LowStockWidget {widget} {density} onopenstock={() => openMaterials()} />
        {:else if widget.kind === 'material_breakdown'}
          <MaterialBreakdownWidget {density} onadd={openSpoolDialog} />
        {:else if widget.kind === 'quick_actions'}
          <QuickActionsWidget
            {density}
            onadd={openSpoolDialog}
            onopenstock={() => openMaterials()}
          />
        {:else if widget.kind === 'fleet'}
          <FleetWidget />
        {:else if widget.kind === 'active_jobs'}
          <ActiveJobsWidget />
        {:else if widget.kind === 'filament_usage'}
          <FilamentUsageWidget />
        {:else if widget.kind === 'print_history'}
          <PrintHistoryWidget />
        {:else if widget.kind === 'attention'}
          <AttentionWidget onopenstock={() => openMaterials()} />
        {:else if isPrinterKind(widget.kind)}
          <PrinterWidgetHost {widget} onopen={() => openSettings(widget)} />
        {/if}
      {/snippet}
    </WorkspaceGrid>

    {#if editing && hiddenWidgets.length > 0}
      <div class="pp-hidden-strip">
        <span class="pp-label">{t('dashboard.widget.hiddenSection')}</span>
        {#each hiddenWidgets as widget (widget.id)}
          <button
            type="button"
            class="pp-hidden-chip"
            onclick={() => toggleHidden(widget.id)}
            title={t('dashboard.widget.show')}
          >
            <span aria-hidden="true">◌</span>
            {widgetName(widget)}
            <span aria-hidden="true">↺</span>
          </button>
        {/each}
      </div>
    {/if}
  {/if}

  {#if spoolsState.status === 'error' && dashboardState.loaded}
    <div class="notice notice--inline" role="alert">
      <p>
        {spoolsState.error ?? t('stock.offline.hint')}
      </p>
      <Button onclick={() => void loadSpools()}>{t('dashboard.retry')}</Button>
    </div>
  {/if}
</div>

{#if libraryOpen}
  <WidgetLibrary onadd={add} onclose={() => (libraryOpen = false)} />
{/if}

{#if settingsFor}
  <WidgetSettingsDialog widget={settingsFor} onclose={() => (settingsFor = null)} />
{/if}

{#if spoolDialogOpen}
  <SpoolDialog
    spool={null}
    {locale}
    onsave={handleSpoolSave}
    oncancel={() => (spoolDialogOpen = false)}
  />
{/if}

{#if pending?.kind === 'reset'}
  <ConfirmDialog
    title={t('dashboard.reset.title')}
    message={t('dashboard.reset.hint', { name: currentName })}
    confirmLabel={t('dashboard.reset.confirm')}
    onconfirm={() => void confirmReset()}
    oncancel={() => (pending = null)}
  />
{:else if pending?.kind === 'remove'}
  <ConfirmDialog
    title={t('dashboard.widget.removeTitle')}
    message={t('dashboard.widget.removeHint', { name: widgetName(pending.widget) })}
    confirmLabel={t('dashboard.widget.remove')}
    onconfirm={confirmPending}
    oncancel={() => (pending = null)}
  />
{/if}

<style>
  .notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-4);
    padding: var(--pp-space-3) var(--pp-space-4);
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius);
    background: var(--pp-accent-soft);
  }

  .notice h2 {
    font-size: 14px;
    color: var(--pp-accent);
  }

  .notice p {
    font-size: 12px;
    color: var(--pp-ink-soft);
    overflow-wrap: anywhere;
  }

  .notice--inline {
    border-color: var(--pp-line-strong);
    background: var(--pp-surface);
  }

  .editbar__counter {
    margin-left: auto;
  }

  .empty-board {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--pp-space-3);
    padding: var(--pp-space-7) var(--pp-space-6);
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background-image: radial-gradient(var(--pp-bg-grid) 1px, transparent 1px);
    background-size: 14px 14px;
  }

  .empty-board h2 {
    font-size: 20px;
    font-weight: 500;
  }

  .empty-board p {
    max-width: 52ch;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }
</style>
