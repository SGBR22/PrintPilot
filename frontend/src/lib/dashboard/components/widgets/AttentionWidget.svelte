<script lang="ts">
  /** «Внимание»: ошибки принтеров, офлайн, влажный AMS, кончающиеся катушки. */
  import { printerHref } from '$app/router';
  import { attentionItems, type AttentionItem } from '$lib/dashboard/overview';
  import { fitSlice, observeFit } from '$lib/dashboard/fit';
  import { t } from '$lib/i18n';
  import { printersState } from '$lib/printers/store.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';

  let { onopenstock }: { onopenstock: () => void } = $props();

  $effect(() => {
    if (!spoolsState.loaded && spoolsState.status === 'idle') void loadSpools();
  });

  const items = $derived(attentionItems(printersState.snapshots, spoolsState.items));
  let list = $state<HTMLElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  $effect(() => (list ? observeFit(list, (count) => (fit = count)) : undefined));
  const view = $derived(fitSlice(items, fit));

  function text(item: AttentionItem): string {
    switch (item.kind) {
      case 'printer_error':
        return item.rejected
          ? t('overview.alert.rejected', { name: item.name })
          : t('overview.alert.error', { name: item.name, code: `0x${item.code.toString(16).toUpperCase()}` });
      case 'printer_offline':
        return t('overview.alert.offline', { name: item.name });
      case 'ams_wet':
        return t('overview.alert.wet', { name: item.name, unit: item.unit + 1 });
      case 'low_stock':
        return t('overview.alert.low', { name: item.name, percent: Math.round(item.percent) });
    }
  }
</script>

{#if items.length === 0}
  <p class="calm"><i aria-hidden="true">✓</i> {t('overview.all_good')}</p>
{:else}
  <ul class="alerts" class:is-roomy={items.length <= 2} bind:this={list}>
    {#each view.shown as item, index (index)}
      <li>
        {#if item.kind === 'low_stock'}
          <button type="button" class="alert alert--{item.tone}" onclick={onopenstock}>{text(item)}</button>
        {:else}
          <a class="alert alert--{item.tone}" href={printerHref(item.printerId)}>{text(item)}</a>
        {/if}
      </li>
    {/each}
    {#if view.hidden > 0}
      <li class="more">{t('overview.more', { count: view.hidden })}</li>
    {/if}
  </ul>
{/if}

<style>
  .alerts {
    display: flex;
    flex-direction: column;
    justify-content: safe center;
    gap: 4px;
    height: 100%;
    min-height: 0;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: hidden;
  }

  .alert {
    display: block;
    width: 100%;
    padding: 5px 8px 5px 10px;
    border-inline-start: 3px solid var(--pp-warning);
    border-radius: var(--pp-radius-sm);
    background: color-mix(in srgb, var(--pp-warning) 8%, transparent);
    color: var(--pp-ink);
    font-size: 13px;
    text-align: start;
    text-decoration: none;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .is-roomy .alert {
    padding: 12px 14px;
    font-size: 15px;
    white-space: normal;
  }

  .alert--danger {
    border-inline-start-color: var(--pp-danger);
    background: color-mix(in srgb, var(--pp-danger) 10%, transparent);
  }

  .alert:hover {
    background: color-mix(in srgb, var(--pp-accent) 10%, transparent);
  }

  .calm {
    display: grid;
    grid-auto-flow: column;
    place-content: center;
    gap: 6px;
    height: 100%;
    margin: 0;
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .calm i {
    font-style: normal;
    color: var(--pp-success);
  }

  .more {
    font-size: 13px;
    color: var(--pp-ink-muted);
  }
</style>
