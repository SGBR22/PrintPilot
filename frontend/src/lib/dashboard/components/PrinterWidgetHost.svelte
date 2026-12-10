<script lang="ts">
  /**
   * Виджет принтера на главном экране.
   *
   * Каждый экземпляр привязан к одному принтеру через `settings.printer_id`.
   * Пока принтер не выбран или удалён, виджет показывает заглушку и не
   * отправляет команды — «общих» виджетов, управляющих всеми принтерами, нет.
   */

  import type { WidgetInstance } from '$lib/api/types';
  import { isPrinterKind } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import AmsWidget from '$lib/printers/components/AmsWidget.svelte';
  import CameraWidget from '$lib/printers/components/CameraWidget.svelte';
  import ChartWidget from '$lib/printers/components/ChartWidget.svelte';
  import ControlsWidget from '$lib/printers/components/ControlsWidget.svelte';
  import FansWidget from '$lib/printers/components/FansWidget.svelte';
  import InfoWidget from '$lib/printers/components/InfoWidget.svelte';
  import JobWidget from '$lib/printers/components/JobWidget.svelte';
  import LightsWidget from '$lib/printers/components/LightsWidget.svelte';
  import PresetsWidget from '$lib/printers/components/PresetsWidget.svelte';
  import MacrosWidget from '$lib/printers/components/MacrosWidget.svelte';
  import TemperaturesWidget from '$lib/printers/components/TemperaturesWidget.svelte';
  import { historyFor, printersState } from '$lib/printers/store.svelte';
  import { updateWidgetSettings } from '$lib/stores/dashboard.svelte';

  let {
    widget,
    onopen,
  }: {
    widget: WidgetInstance;
    onopen: () => void;
  } = $props();

  const printerId = $derived(widget.settings.printer_id ?? '');
  const snapshot = $derived(
    printersState.snapshots.find((entry) => entry.printer.id === printerId),
  );
  const points = $derived(printerId ? historyFor(printerId) : []);

  function changeSettings(settings: WidgetInstance['settings']): void {
    updateWidgetSettings(widget.id, settings);
  }
</script>

{#if !printerId}
  <div class="placeholder">
    <span class="pp-label">{t('dashboard.printer_widget.unbound')}</span>
    <p>{t('dashboard.printer_widget.unbound_hint')}</p>
    <button type="button" onclick={onopen}>{t('dashboard.printer_widget.choose')}</button>
  </div>
{:else if !snapshot}
  <div class="placeholder">
    <span class="pp-label">{t('dashboard.printer_widget.missing')}</span>
    <p>{t('dashboard.printer_widget.missing_hint')}</p>
    <button type="button" onclick={onopen}>{t('dashboard.printer_widget.choose')}</button>
  </div>
{:else if isPrinterKind(widget.kind)}
  {#if widget.kind === 'printer_job'}
    <JobWidget {snapshot} />
  {:else if widget.kind === 'printer_temperatures'}
    <TemperaturesWidget {snapshot} />
  {:else if widget.kind === 'printer_ams'}
    <AmsWidget {snapshot} />
  {:else if widget.kind === 'printer_camera'}
    <CameraWidget {snapshot} />
  {:else if widget.kind === 'printer_chart'}
    <ChartWidget
      {points}
      {snapshot}
      settings={widget.settings}
      onSettings={changeSettings}
    />
  {:else if widget.kind === 'printer_controls'}
    <ControlsWidget
      {snapshot}
      settings={widget.settings}
      onSettings={changeSettings}
    />
  {:else if widget.kind === 'printer_fans'}
    <FansWidget {snapshot} />
  {:else if widget.kind === 'printer_lights'}
    <LightsWidget {snapshot} />
  {:else if widget.kind === 'printer_presets'}
    <PresetsWidget {snapshot} />
  {:else if widget.kind === 'printer_macros'}
    <MacrosWidget {snapshot} />
  {:else if widget.kind === 'printer_info'}
    <InfoWidget {snapshot} />
  {/if}
{/if}

<style>
  .placeholder {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: center;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 80px;
    border: 1px dashed var(--pp-line-strong);
    padding: var(--pp-space-3);
  }

  .placeholder p {
    margin: 0;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .placeholder button {
    border: 1px solid var(--pp-accent);
    color: var(--pp-accent);
    padding: 3px 8px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    text-transform: var(--pp-label-transform);
    letter-spacing: var(--pp-label-tracking);
  }

  .placeholder button:hover {
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }
</style>
