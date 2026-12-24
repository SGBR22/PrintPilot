<script lang="ts">
  /** «Обзор»: что печатается, что требует внимания и сколько осталось пластика. */
  import { onMount } from 'svelte';

  import { printerHref } from '$app/router';
  import type { PrintJob } from '$lib/api/client';
  import { getAmsUsage, getHistory, sendPrinterCommand } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { LocaleCode, SpoolUsage } from '$lib/api/types';
  import { fillPercent, materialBreakdown } from '$lib/dashboard/data';
  import { activeJobs, type AttentionItem, attentionItems, fleetStatus, fleetSummary, usageByMaterial } from '$lib/dashboard/overview';
  import { formatDate, formatMoney, formatNumber } from '$lib/format';
  import JobCover from '$lib/history/JobCover.svelte';
  import JobDialog from '$lib/history/JobDialog.svelte';
  import { t } from '$lib/i18n';
  import { duration, etaTime, stateLabel, temperature } from '$lib/printers/format';
  import { printersState } from '$lib/printers/store.svelte';
  import { revision } from '$lib/stores/changes.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import AnimatedNumber from '$lib/ui/AnimatedNumber.svelte';

  import { haptic } from './native';
  import { prefs } from './prefs.svelte';

  const USAGE_DAYS = 30;

  let jobs = $state<PrintJob[]>([]);
  let usage = $state<SpoolUsage[]>([]);
  let opened = $state<PrintJob | null>(null);
  let busy = $state(false);
  let error = $state('');

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const active = $derived(activeJobs(printersState.snapshots));
  const attention = $derived(attentionItems(printersState.snapshots, spoolsState.items));
  const fleet = $derived(fleetSummary(printersState.snapshots));
  const materials = $derived(materialBreakdown(spoolsState.items));
  const spent = $derived(usageByMaterial(usage, spoolsState.items));
  const spentMax = $derived(Math.max(1, ...spent.map((item) => item.grams)));
  const recent = $derived(jobs.filter((job) => job.result !== 'running').slice(0, 6));
  const blocks = $derived(prefs.order.filter((block) => !prefs.hidden.includes(block)));
  const today = $derived(new Intl.DateTimeFormat(locale, { weekday: 'long', day: 'numeric', month: 'long' }).format(new Date()));

  onMount(() => void loadSpools());

  $effect(() => {
    void revision('history');
    void getHistory({ days: 90 }).then((history) => (jobs = history.items), () => {});
  });
  $effect(() => {
    void [revision('ams'), revision('spools')];
    void getAmsUsage(USAGE_DAYS).then((result) => (usage = result.items), () => {});
  });

  const kilos = (grams: number) => formatNumber(Math.round(grams / 10) / 100, locale);
  const running = (id: string) => jobs.find((job) => job.printer_id === id && job.result === 'running') ?? jobs.find((job) => job.printer_id === id);

  function describe(item: AttentionItem): { text: string; href: string } {
    switch (item.kind) {
      case 'printer_error':
        return {
          text: item.rejected ? t('overview.alert.rejected', { name: item.name }) : t('overview.alert.error', { name: item.name, code: item.code.toString(16).toUpperCase() }),
          href: printerHref(item.printerId),
        };
      case 'printer_offline':
        return { text: t('overview.alert.offline', { name: item.name }), href: printerHref(item.printerId) };
      case 'ams_wet':
        return { text: t('overview.alert.wet', { name: item.name, unit: item.unit + 1 }), href: printerHref(item.printerId) };
      case 'low_stock':
        return { text: t('overview.alert.low', { name: item.name, percent: Math.round(item.percent) }), href: `#/materials?focus=${encodeURIComponent(item.spoolId)}` };
    }
  }

  async function toggle(id: string, paused: boolean): Promise<void> {
    busy = true;
    error = '';
    try {
      await sendPrinterCommand(id, { command: paused ? 'resume' : 'pause' });
      haptic('confirm');
    } catch (cause) {
      haptic('reject');
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }
</script>

<section class="pp-page overview">
  <header>
    <p class="day">{today}</p>
    <h1 class="pp-page__title">{t('nav.dashboard')}</h1>
  </header>
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#each blocks as block, index (block)}
    <div class="block" data-block={block} style:--i={index}>
      {#if block === 'now'}
        {#if active.length > 0}
          <div class="reel" class:is-single={active.length === 1}>
            {#each active as snapshot (snapshot.printer.id)}
              {@const telemetry = snapshot.telemetry}
              {@const job = running(snapshot.printer.id)}
              {@const paused = telemetry.state === 'PAUSE'}
              <article class="m-card hero">
                <a class="hero__main" href={printerHref(snapshot.printer.id)}>
                  <span class="cover">{#if job}<JobCover {job} />{/if}</span>
                  <span class="hero__name">{snapshot.printer.name}</span>
                  <b><AnimatedNumber value={telemetry.progress_percent ?? 0} format={(value) => String(Math.round(value))} /><small>%</small></b>
                  <span class="hero__job">{telemetry.job ?? stateLabel(telemetry.state)}</span>
                  <span class="track" aria-hidden="true"><i style:--share={(telemetry.progress_percent ?? 0) / 100}></i></span>
                  <span class="facts">
                    <span><small>{t('printers.left')}</small>{duration(telemetry.remaining_minutes)}</span>
                    <span><small>{t('printers.eta')}</small>{etaTime(telemetry.remaining_minutes)}</span>
                    <span><small>{t('printers.nozzle')}</small>{temperature(telemetry.nozzle_celsius)}</span>
                  </span>
                </a>
                <button type="button" class="m-button" disabled={busy} onclick={() => void toggle(snapshot.printer.id, paused)}>
                  {t(paused ? 'printers.control_resume' : 'printers.control_pause')}
                </button>
              </article>
            {/each}
          </div>
        {:else}
          <a class="m-card calm" href="#/printers">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 4h14v7H5z M3 11h18v6h-4 M7 17h10v4H7z" /></svg>
            <span>{printersState.snapshots.length ? t('overview.no_jobs') : t('overview.no_printers')}</span>
          </a>
        {/if}
      {:else if block === 'attention'}
        {#if attention.length > 0}
          <h2>{t('dashboard.kind.attention.title')}</h2>
          <div class="m-list m-card">
            {#each attention.slice(0, 6) as item, at (at)}
              {@const row = describe(item)}
              <a href={row.href}><i class="dot" data-tone={item.tone}></i>{row.text}</a>
            {/each}
          </div>
        {/if}
      {:else if block === 'fleet'}
        {#if printersState.snapshots.length > 0}
          <h2>{t('nav.printers')}</h2>
          <div class="m-card">
            <div class="m-list">
              {#each printersState.snapshots as snapshot (snapshot.printer.id)}
                {@const status = fleetStatus(snapshot)}
                <a href={printerHref(snapshot.printer.id)}>
                  <i class="dot" data-status={status}></i>
                  <span class="grow">{snapshot.printer.name}</span>
                  <span class="muted">{status === 'offline' ? t('overview.status.offline') : stateLabel(snapshot.telemetry.state)}</span>
                </a>
              {/each}
            </div>
            <p class="muted sum">{fleet.printing} {t('overview.status.printing')} · {fleet.ready} {t('overview.status.ready')}{fleet.offline ? ` · ${fleet.offline} ${t('overview.status.offline')}` : ''}</p>
          </div>
        {/if}
      {:else if block === 'stock'}
        <h2>{t('nav.materials')}</h2>
        <a class="m-card stock" href="#/materials">
          <span class="big"><AnimatedNumber value={spoolsState.summary.remaining_total_g} format={kilos} /><small>{t('m.kg')}</small></span>
          <span class="muted">{t('m.stock.of', { count: spoolsState.items.length, percent: Math.round(fillPercent(spoolsState.summary)) })}</span>
          <span class="bar" aria-hidden="true">
            {#each materials.slice(0, 5) as item, at (item.material)}<i style:flex-grow={item.share} style:background="var(--pp-data-{at + 1})"></i>{/each}
          </span>
          <span class="legend">
            {#each materials.slice(0, 5) as item, at (item.material)}<span><i style:background="var(--pp-data-{at + 1})"></i>{t(`material.${item.material}`)} {kilos(item.remaining)}</span>{/each}
          </span>
        </a>
      {:else if block === 'usage'}
        <h2>{t('m.usage', { days: USAGE_DAYS })}</h2>
        <div class="m-card usage">
          {#each spent.slice(0, 5) as item (item.material)}
            <div>
              <span>{t(`material.${item.material}`)}</span>
              <span class="track" aria-hidden="true"><i style:--share={item.grams / spentMax}></i></span>
              <b>{formatNumber(Math.round(item.grams), locale)} {t('m.g')}{item.costMinor !== null && item.currency ? ` · ${formatMoney(item.costMinor, item.currency, locale)}` : ''}</b>
            </div>
          {:else}
            <p class="muted">{t('m.usage.empty')}</p>
          {/each}
        </div>
      {:else if recent.length > 0}
        <h2><a href="#/history">{t('m.recent')}</a></h2>
        <div class="reel small">
          {#each recent as job (job.id)}
            <button type="button" class="m-card past" onclick={() => (opened = job)}>
              <span class="cover"><JobCover {job} /></span>
              <span class="hero__job">{job.name ?? t('history.unnamed')}</span>
              <small class="muted">{t(`history.result.${job.result}`)} · {formatDate(job.started_at, locale)}</small>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/each}
</section>

{#if opened}<JobDialog job={opened} onclose={() => (opened = null)} />{/if}

<style>
  .day {
    color: var(--pp-kicker-ink);
    font: var(--pp-kicker-style) var(--pp-kicker-size) var(--pp-kicker-font);
  }

  .day::first-letter {
    text-transform: uppercase;
  }

  .block {
    display: grid;
    gap: 10px;
    min-width: 0;
  }

  .block:empty {
    display: none;
  }

  h2 {
    margin: 4px 4px 0;
    font-size: 17px;
  }

  .muted {
    color: var(--pp-ink-muted);
    font-size: 14px;
  }

  .error {
    color: var(--pp-danger);
  }

  .grow {
    flex: 1;
    min-width: 0;
  }

  .reel {
    display: grid;
    grid-auto-columns: 88%;
    grid-auto-flow: column;
    gap: 12px;
    margin-inline: calc(var(--m-gutter) * -1);
    padding-inline: var(--m-gutter);
    overflow-x: auto;
    scroll-padding-inline: var(--m-gutter);
    scroll-snap-type: x mandatory;
    scrollbar-width: none;
  }

  .reel.is-single {
    grid-auto-columns: 100%;
  }

  .reel.small {
    grid-auto-columns: 148px;
  }

  .reel > * {
    scroll-snap-align: start;
  }

  .hero {
    display: grid;
    gap: 14px;
    padding: 14px;
  }

  .hero__main {
    display: grid;
    gap: 4px;
  }

  .cover {
    display: block;
    overflow: hidden;
    aspect-ratio: 16 / 10;
    margin-bottom: 8px;
    border-radius: calc(var(--pp-radius) - 4px);
    background: var(--pp-surface-2);
  }

  .hero__name {
    color: var(--pp-ink-soft);
    font-size: 14px;
  }

  .hero b {
    font: var(--pp-title-weight) 64px / 1 var(--pp-font-display);
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.03em;
  }

  .hero b small {
    margin-left: 4px;
    color: var(--pp-ink-muted);
    font-size: 26px;
  }

  .hero__job {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .track {
    display: block;
    overflow: hidden;
    height: 6px;
    margin-block: 8px;
    border-radius: 3px;
    background: var(--pp-surface-2);
  }

  .track i {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--pp-accent);
    transform: scaleX(var(--share));
    transform-origin: left;
    transition: transform 600ms var(--pp-ease-out);
  }

  .facts {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
    font-variant-numeric: tabular-nums;
  }

  .facts small {
    display: block;
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  .calm {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 84px;
  }

  .calm svg {
    width: 34px;
    fill: none;
    stroke: var(--pp-accent);
    stroke-width: 1.4;
  }

  .dot {
    flex: none;
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .dot[data-tone='danger'],
  .dot[data-status='error'] {
    background: var(--pp-danger);
  }

  .dot[data-tone='warning'] {
    background: var(--pp-warning);
  }

  .dot[data-status='ready'] {
    background: var(--pp-success);
  }

  .dot[data-status='printing'] {
    background: var(--pp-accent);
  }

  .sum {
    padding-top: 8px;
  }

  .stock {
    display: grid;
    gap: 8px;
  }

  .big {
    font: var(--pp-title-weight) 44px / 1 var(--pp-font-display);
    font-variant-numeric: tabular-nums;
  }

  .big small {
    margin-left: 6px;
    color: var(--pp-ink-muted);
    font-size: 20px;
  }

  .bar {
    display: flex;
    gap: 3px;
    height: 10px;
    margin-top: 6px;
  }

  .bar i {
    flex: 1 1 0;
    min-width: 4px;
    border-radius: 3px;
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    color: var(--pp-ink-soft);
    font-size: 13px;
  }

  .legend i {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 6px;
    border-radius: 2px;
  }

  .usage {
    display: grid;
    gap: 12px;
  }

  .usage > div {
    display: grid;
    grid-template-columns: 1fr auto;
    font-size: 14px;
  }

  .usage .track {
    grid-area: 2 / 1 / auto / -1;
    margin-block: 4px 0;
  }

  .usage b {
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .past {
    display: grid;
    align-content: start;
    padding: 8px 8px 12px;
    text-align: left;
  }

  .past .cover {
    aspect-ratio: 1;
  }

  @media (min-width: 600px) {
    .reel {
      grid-auto-columns: minmax(320px, 48%);
    }
  }
</style>
