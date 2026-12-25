<script lang="ts">
  /**
   * Принтер на телефоне: всё, что умеет настольное рабочее место, разложено
   * по трём вкладкам. Одновременно живут только виджеты открытой.
   */
  import { onMount } from 'svelte';

  import { reconnectPrinter, sendPrinterCommand } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { Heater, PrinterCommand, PrinterSnapshot, PrinterWidgetSettings } from '$lib/api/printers';
  import { t } from '$lib/i18n';
  import AmsWidget from '$lib/printers/components/AmsWidget.svelte';
  import ChartWidget from '$lib/printers/components/ChartWidget.svelte';
  import ControlsWidget from '$lib/printers/components/ControlsWidget.svelte';
  import FansWidget from '$lib/printers/components/FansWidget.svelte';
  import InfoWidget from '$lib/printers/components/InfoWidget.svelte';
  import JobWidget from '$lib/printers/components/JobWidget.svelte';
  import LightsWidget from '$lib/printers/components/LightsWidget.svelte';
  import MacrosWidget from '$lib/printers/components/MacrosWidget.svelte';
  import PresetsWidget from '$lib/printers/components/PresetsWidget.svelte';
  import { canControl, connectionLabel, isPrinting, linkProblem, stateLabel, temperature, widgetAvailable } from '$lib/printers/format';
  import { historyFor } from '$lib/printers/store.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  import PrinterCamera from './PrinterCamera.svelte';
  import HoldButton from './HoldButton.svelte';
  import { haptic, keepAwake } from './native';
  import Sheet from './Sheet.svelte';
  import TemperatureSheet from './TemperatureSheet.svelte';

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

  const PARTS = ['print', 'control', 'data'] as const;

  let part = $state<(typeof PARTS)[number]>('print');
  let heater = $state<Heater | null>(null);
  let menu = $state(false);
  let ask = $state<'stop' | 'delete' | null>(null);
  let busy = $state(false);
  let error = $state('');
  let chart = $state<PrinterWidgetSettings>({});
  let jog = $state<PrinterWidgetSettings>({});

  const telemetry = $derived(snapshot.telemetry);
  const printing = $derived(isPrinting(snapshot));
  const paused = $derived((telemetry.state ?? '').toUpperCase() === 'PAUSE');
  const connected = $derived(canControl(snapshot));
  const problem = $derived(linkProblem(snapshot, online));
  // Без связи камера остаётся на месте: иначе кнопки прыгнут под пальцем.
  const camera = $derived(part !== 'data' && snapshot.capabilities.camera);
  const heaters = $derived([
    { id: 'nozzle' as const, label: t('printers.nozzle'), now: telemetry.nozzle_celsius, target: telemetry.nozzle_target_celsius },
    { id: 'bed' as const, label: t('printers.bed'), now: telemetry.bed_celsius, target: telemetry.bed_target_celsius },
  ]);

  onMount(() => {
    keepAwake(true);
    return () => keepAwake(false);
  });

  async function send(command: PrinterCommand): Promise<void> {
    // Аварийная остановка не ждёт ответа на предыдущую команду.
    if (busy && command.command !== 'emergency_stop') return;
    busy = true;
    error = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, command);
      haptic('confirm');
    } catch (cause) {
      haptic('reject');
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }

  async function reconnect(): Promise<void> {
    menu = false;
    try {
      await reconnectPrinter(snapshot.printer.id);
    } catch (cause) {
      error = errorMessage(cause);
    }
  }
</script>

<section class="pp-page printer" class:beside={camera}>
  <header>
    <a class="m-round" href="#/printers" aria-label={t('printers.back')}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" /></svg></a>
    <div>
      <h1>{snapshot.printer.name}</h1>
      <span class="sub"><i class:live={printing && !problem} class:off={Boolean(problem)}></i>{problem || stateLabel(telemetry.state)} · {connectionLabel(snapshot)}</span>
    </div>
    <button type="button" class="m-round" aria-label={t('m.printer.menu')} onclick={() => (menu = true)}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 6v.01M12 12v.01M12 18v.01" /></svg></button>
  </header>

  {#if snapshot.connection === 'authentication_required'}
    <button type="button" class="m-button is-main" onclick={onreauth}>{t('m.printer.reauth')}</button>
  {/if}

  <div class="m-seg" role="tablist" style:--at={PARTS.indexOf(part)} style:--of={PARTS.length}>
    {#each PARTS as item (item)}
      <button type="button" role="tab" aria-selected={part === item} onclick={() => ((part = item), haptic())}>{t(`m.printer.${item}`)}</button>
    {/each}
  </div>

  <!-- Вне вкладок: переход между ними не создаёт камеру заново. Ошибка рядом, чтобы её было видно при прокрутке. -->
  {#if camera || error}
    <div class="pinned">
      {#if camera}<PrinterCamera {snapshot} small={part === 'control'} />{/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>
  {/if}

  {#key part}
    <div class="blocks">
      {#if part === 'print'}
        <div class="m-card job"><JobWidget {snapshot} /></div>
        <div class="heat">
          {#each heaters as item (item.id)}
            <button type="button" class="m-card" disabled={!connected} onclick={() => (heater = item.id)}>
              <span>{item.label}</span>
              <b>{temperature(item.now)}</b>
              <small class:hot={Boolean(item.target)}>{item.target ? `→ ${temperature(item.target)}` : t('m.heat.off')}</small>
            </button>
          {/each}
          {#if telemetry.chamber_celsius !== null}
            <div class="m-card"><span>{t('printers.chamber')}</span><b>{temperature(telemetry.chamber_celsius)}</b><small></small></div>
          {/if}
        </div>
        {#if widgetAvailable('ams', snapshot)}<div class="m-card ams"><AmsWidget {snapshot} /></div>{/if}
        {#if printing}
          <div class="pair">
            <button type="button" class="m-button is-main" disabled={busy || !connected} onclick={() => void send({ command: paused ? 'resume' : 'pause' })}>
              {t(paused ? 'printers.control_resume' : 'printers.control_pause')}
            </button>
            <button type="button" class="m-button" disabled={busy || !connected} onclick={() => (ask = 'stop')}>{t('m.printer.stop')}</button>
          </div>
        {/if}
      {:else if part === 'control'}
        <div class="m-card controls"><ControlsWidget {snapshot} settings={jog} onSettings={(value) => (jog = value)} /></div>
        {#if widgetAvailable('lights', snapshot)}
          <h2>{t('printers.widget.lights.title')}</h2>
          <div class="m-card lights"><LightsWidget {snapshot} /></div>
        {/if}
        {#if widgetAvailable('fans', snapshot)}
          <h2>{t('printers.widget.fans.title')}</h2>
          <div class="m-card fans"><FansWidget {snapshot} /></div>
        {/if}
        <h2>{t('printers.widget.presets.title')}</h2>
        <div class="m-card presets"><PresetsWidget {snapshot} /></div>
        {#if widgetAvailable('macros', snapshot)}
          <h2>{t('printers.widget.macros.title')}</h2>
          <div class="m-card macros"><MacrosWidget {snapshot} /></div>
        {/if}
      {:else}
        <h2>{t('printers.widget.chart.title')}</h2>
        <div class="m-card chart"><ChartWidget points={historyFor(snapshot.printer.id)} {snapshot} settings={chart} onSettings={(value) => (chart = value)} /></div>
        <h2>{t('printers.widget.info.title')}</h2>
        <div class="m-card info"><InfoWidget {snapshot} /></div>
      {/if}
      {#if part !== 'data'}
        <HoldButton label={t('m.printer.emergency')} disabled={!connected} onhold={() => void send({ command: 'emergency_stop' })}>{t('m.printer.emergency')}</HoldButton>
      {/if}
    </div>
  {/key}
</section>

{#if heater}
  <TemperatureSheet {snapshot} {heater} onclose={() => (heater = null)} />
{/if}

{#if menu}
  <Sheet title={snapshot.printer.name} onclose={() => (menu = false)}>
    <div class="m-list">
      {#if snapshot.capabilities.ams}
        <a href="#/ams-import/{encodeURIComponent(snapshot.printer.id)}">{t('m.printer.ams_import')}</a>
      {/if}
      <button type="button" onclick={() => void reconnect()}>{t('m.printer.reconnect')}</button>
      <button type="button" onclick={() => ((menu = false), onedit())}>{t('printers.edit')}</button>
      <button type="button" class="is-danger" onclick={() => ((menu = false), (ask = 'delete'))}>{t('printers.delete')}</button>
    </div>
  </Sheet>
{/if}

{#if ask}
  <ConfirmDialog
    title={t(ask === 'stop' ? 'm.printer.stop_title' : 'm.printer.delete_title')}
    message={ask === 'stop' ? t('m.printer.stop_hint', { job: telemetry.job ?? '—' }) : snapshot.printer.name}
    confirmLabel={t(ask === 'stop' ? 'm.printer.stop_confirm' : 'printers.confirm_delete')}
    onconfirm={() => {
      if (ask === 'stop') void send({ command: 'stop' });
      else ondelete();
      ask = null;
    }}
    oncancel={() => (ask = null)}
  />
{/if}

<style>
  header {
    display: grid;
    grid-template-columns: 48px minmax(0, 1fr) 48px;
    align-items: center;
    gap: 8px;
    margin-inline: -8px;
  }

  h1 {
    overflow: hidden;
    font: var(--pp-title-weight) 24px / 1.2 var(--pp-font-display);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  h2 {
    margin: 8px 4px -4px;
    color: var(--pp-ink-soft);
    font-size: 15px;
  }

  .sub {
    display: block;
    overflow: hidden;
    color: var(--pp-ink-soft);
    font-size: 13px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sub i {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 6px;
    border-radius: 50%;
    background: var(--pp-success);
  }

  .sub .live {
    background: var(--pp-accent);
    animation: m-pulse 1.8s ease-in-out infinite;
  }

  .sub .off {
    background: var(--pp-ink-muted);
  }

  .blocks {
    display: grid;
    gap: 12px;
    min-width: 0;
    animation: m-rise 320ms var(--pp-ease-out);
  }

  .pinned {
    position: sticky;
    top: 0;
    z-index: 5;
    display: grid;
    gap: 8px;
  }

  /* Телефон лежит: камера слева на всю высоту, управление справа. */
  @media (orientation: landscape) and (max-height: 520px) {
    .beside {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      align-items: start;
      max-width: none;
    }

    .beside > :global(*) {
      grid-column: 2;
    }

    .beside > .pinned {
      grid-area: 1 / 1 / span 5;
    }
  }

  .heat {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(96px, 1fr));
    gap: 10px;
  }

  .heat .m-card {
    display: grid;
    gap: 2px;
    padding: 14px;
    text-align: left;
  }

  .heat span,
  .heat small {
    min-height: 18px;
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  .heat b {
    font: 500 22px var(--pp-font-data);
    font-variant-numeric: tabular-nums;
  }

  .heat .hot {
    color: var(--pp-accent);
  }

  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .error {
    padding: 10px 14px;
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    color: var(--pp-danger);
  }
</style>
