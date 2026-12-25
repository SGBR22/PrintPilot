<script lang="ts">
  /** Шапка «Обзора»: принтеры по состояниям и склад одной строкой. */
  import type { LocaleCode } from '$lib/api/types';
  import { fleetSummary, type FleetStatus } from '$lib/dashboard/overview';
  import { formatNumber } from '$lib/format';
  import { t, tn } from '$lib/i18n';
  import { printersState } from '$lib/printers/store.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { spoolsState } from '$lib/stores/spools.svelte';

  const STATUSES: readonly FleetStatus[] = ['printing', 'ready', 'error', 'offline'];
  const summary = $derived(fleetSummary(printersState.snapshots));
  const locale = $derived(settingsState.values.locale as LocaleCode);
  const grams = $derived(spoolsState.items.reduce((sum, spool) => sum + spool.remaining_weight_g, 0));
</script>

<ul class="summary" aria-label={t('overview.summary')}>
  {#each STATUSES as status (status)}
    <li class="chip chip--{status}" class:is-zero={summary[status] === 0}>
      <i aria-hidden="true"></i>
      <span class="chip__value">{summary[status]}</span>
      <span class="chip__label">{tn(`overview.status.${status}`, summary[status])}</span>
    </li>
  {/each}
  <li class="chip chip--stock">
    <span class="chip__value">{spoolsState.items.length}</span>
    <span class="chip__label">{tn('overview.spools', spoolsState.items.length, { grams: formatNumber(grams / 1000, locale) })}</span>
  </li>
</ul>

<style>
  .summary {
    display: flex;
    flex-wrap: wrap;
    gap: var(--pp-space-2);
    margin: var(--pp-space-3) 0 0;
    padding: 0;
    list-style: none;
  }

  .chip {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    padding: 4px 10px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-control);
  }

  .chip i {
    align-self: center;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .chip--printing i {
    background: var(--pp-accent);
  }

  .chip--ready i {
    background: var(--pp-success);
  }

  .chip--error i {
    background: var(--pp-danger);
  }

  .chip--error:not(.is-zero) {
    border-color: var(--pp-danger);
  }

  .chip.is-zero {
    opacity: 0.55;
  }

  .chip__value {
    font-family: var(--pp-font-data);
    font-size: 15px;
    font-variant-numeric: tabular-nums;
  }

  .chip__label {
    font-size: 13px;
    color: var(--pp-ink-muted);
  }
</style>
