<script lang="ts">
  /**
   * Карточки катушек под ответом помощника. От ядра приходят только номера
   * и слот: остаток и название — живые, со склада.
   */
  import { untrack } from 'svelte';

  import type { ShowSpools } from '$lib/api/client';
  import type { LocaleCode } from '$lib/api/types';
  import { formatNumber } from '$lib/format';
  import { t } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import SpoolCard from '$lib/ui/SpoolCard.svelte';

  let { action }: { action: ShowSpools } = $props();

  const FEW = 3;
  let all = $state(false);
  const locale = $derived(settingsState.values.locale as LocaleCode);
  const shown = $derived(all ? action.spools : action.spools.slice(0, FEW));

  $effect(() => {
    untrack(() => {
      if (!spoolsState.loaded) void loadSpools();
    });
  });
</script>

{#if action.none_low}<p class="none">{t('assistant.spools.none_low')}</p>{/if}
<ul class="spools">
  {#each shown as { id, place } (id)}
    {@const spool = spoolsState.items.find((item) => item.id === id)}
    {#if spool}
      <li>
        <a
          href="#/materials?focus={encodeURIComponent(id)}"
          aria-label={t('assistant.spools.open', {
            name: `${spool.manufacturer} ${spool.name}`,
            grams: formatNumber(spool.remaining_weight_g, locale),
            percent: Math.round(spool.remaining_percent),
          })}
        >
          <SpoolCard {spool} {locale} />
        </a>
        {#if place}
          <span class="place">{t('assistant.spools.place', { printer: place.printer, unit: place.unit + 1, slot: place.slot + 1 })}</span>
        {/if}
      </li>
    {:else if spoolsState.loaded}
      <li class="gone">{t('assistant.spools.gone')}</li>
    {/if}
  {/each}
</ul>
{#if !all && action.spools.length > FEW}
  <button type="button" class="more" onclick={() => (all = true)}>{t('assistant.spools.more', { count: action.spools.length - FEW })}</button>
{/if}

<style>
  .none {
    margin-top: 10px;
    color: var(--pp-ink-soft);
    font-size: 0.85rem;
  }

  .spools {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 270px), 1fr));
    gap: 10px;
    margin: 10px 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    min-width: 0;
  }

  a {
    display: block;
    border-radius: var(--pp-radius);
    color: var(--pp-ink);
    text-decoration: none;
  }

  .place {
    display: block;
    margin: 6px 4px 0;
    color: var(--pp-ink-soft);
    font-size: 0.8rem;
  }

  .gone {
    padding: 14px;
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius);
    color: var(--pp-ink-muted);
    font-size: 0.85rem;
  }

  .more {
    min-height: 44px;
    padding: 0 4px;
    color: var(--pp-accent);
    font-weight: 600;
  }
</style>
