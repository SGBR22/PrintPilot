<script lang="ts">
  /** «Принтеры»: все принтеры карточками; клик открывает принтер. */
  import { printerHref } from '$app/router';
  import { fleetStatus } from '$lib/dashboard/overview';
  import { fitSlice, observeFit } from '$lib/dashboard/fit';
  import { t } from '$lib/i18n';
  import { duration, percent, stateLabel, temperature } from '$lib/printers/format';
  import { printersState } from '$lib/printers/store.svelte';

  const printers = $derived(printersState.snapshots);
  let list = $state<HTMLElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  $effect(() => (list ? observeFit(list, (count) => (fit = count)) : undefined));
  const view = $derived(fitSlice(printers, fit));
</script>

{#if printers.length === 0}
  <p class="empty">{t('overview.no_printers')} <a href="#/printers">{t('overview.add_printer')}</a></p>
{:else}
  <ul class="cards" bind:this={list}>
    {#each view.shown as snapshot (snapshot.printer.id)}
      {@const status = fleetStatus(snapshot)}
      {@const tm = snapshot.telemetry}
      <li>
        <a class="card card--{status}" href={printerHref(snapshot.printer.id)}>
          <span class="card__head">
            <i class="dot" aria-hidden="true"></i>
            <span class="card__name">{snapshot.printer.name}</span>
          </span>
          <span class="card__state">
            {status === 'offline' ? t('overview.status.offline') : stateLabel(tm.state)}
          </span>
          {#if status === 'printing'}
            <span class="bar" aria-hidden="true"><i style="width: {tm.progress_percent ?? 0}%"></i></span>
            <span class="card__meta">{percent(tm.progress_percent)} · {duration(tm.remaining_minutes)}</span>
          {:else if status !== 'offline'}
            <span class="card__meta">
              {t('printers.nozzle')} {temperature(tm.nozzle_celsius)} · {t('printers.bed')} {temperature(tm.bed_celsius)}
            </span>
          {/if}
        </a>
      </li>
    {/each}
    {#if view.hidden > 0}
      <li><a class="card card--more" href="#/printers">{t('overview.more', { count: view.hidden })}</a></li>
    {/if}
  </ul>
{/if}

<style>
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    grid-auto-rows: min-content;
    align-content: start;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: hidden;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    height: 100%;
    padding: 8px 10px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    color: var(--pp-ink);
    text-decoration: none;
    transition:
      border-color var(--pp-motion-fast) var(--pp-ease),
      transform var(--pp-motion-fast) var(--pp-ease);
  }

  .card:hover {
    border-color: var(--pp-accent);
    transform: translateY(var(--pp-hover-lift, 0));
  }

  .card__head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .card__name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--pp-font-display);
    font-size: 15px;
  }

  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .card--printing .dot {
    background: var(--pp-accent);
    animation: live 1.6s ease-in-out infinite;
  }

  .card--ready .dot {
    background: var(--pp-success);
  }

  .card--error .dot {
    background: var(--pp-danger);
  }

  .card--error {
    border-color: color-mix(in srgb, var(--pp-danger) 50%, var(--pp-line));
  }

  @keyframes live {
    50% {
      opacity: 0.35;
    }
  }

  .card__state,
  .card__meta {
    font-size: 11px;
    color: var(--pp-ink-muted);
    font-variant-numeric: tabular-nums;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .card__state {
    font-size: 13px;
    color: var(--pp-ink);
  }

  .bar {
    height: 4px;
    border-radius: var(--pp-radius-sm);
    background: var(--pp-line);
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
    background: var(--pp-accent);
  }

  .card--more {
    justify-content: center;
    align-items: center;
    border-style: dashed;
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  .empty {
    margin: 0;
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .empty a {
    color: var(--pp-accent);
  }
</style>
