<script lang="ts">
  /**
   * Виджет «Отдельная катушка».
   *
   * Главный элемент — сегментированное кольцо остатка: оно же используется
   * в складе, поэтому показатель читается одинаково в обоих разделах.
   * Компактный вариант оставляет кольцо и подпись, широкий добавляет сведения
   * о материале и переход в склад.
   */

  import type { LocaleCode, WidgetInstance } from '$lib/api/types';
  import { findSpool, spoolTitle } from '$lib/dashboard/data';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import SpoolRing from '$lib/ui/SpoolRing.svelte';

  let {
    widget,
    density,
    onopen,
    onconfigure,
  }: {
    widget: WidgetInstance;
    density: ContentDensity;
    onopen: (spoolId: string) => void;
    onconfigure: () => void;
  } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const spool = $derived(findSpool(spoolsState.items, widget.settings.spool_id));
  const offline = $derived(spoolsState.status === 'error');
  const missing = $derived(
    Boolean(widget.settings.spool_id) && spoolsState.loaded && !spool,
  );
  const ringSize = $derived(density === 'wide' ? 144 : density === 'compact' ? 92 : 120);
</script>

{#if offline}
  <div class="pp-w-offline">
    <h3>{t('dashboard.widget.offline')}</h3>
    <p>{spoolsState.error ?? t('stock.offline.hint')}</p>
    <button type="button" class="pp-w-link" onclick={() => void loadSpools()}>
      {t('dashboard.widget.retry')}
    </button>
  </div>
{:else if !widget.settings.spool_id}
  <div class="pp-w-empty">
    <span class="pp-w-caption">SPOOL</span>
    <h3>{t('dashboard.widget.spool.none')}</h3>
    <p>{t('dashboard.widget.spool.noneHint')}</p>
    <button type="button" class="pp-w-link" onclick={onconfigure}>
      {t('dashboard.widget.spool.choose')}
    </button>
  </div>
{:else if missing}
  <div class="pp-w-empty">
    <span class="pp-w-caption">SPOOL</span>
    <h3>{t('dashboard.widget.spool.missing')}</h3>
    <p>{t('dashboard.widget.spool.missingHint')}</p>
    <button type="button" class="pp-w-link" onclick={onconfigure}>
      {t('dashboard.widget.spool.choose')}
    </button>
  </div>
{:else if spool}
  <div class="detail" data-density={density}>
    <SpoolRing
      percent={spool.remaining_percent}
      remainingG={spool.remaining_weight_g}
      nominalG={spool.nominal_weight_g}
      colorHex={spool.color_hex}
      size={ringSize}
      {locale}
      low={spool.remaining_percent <= 20}
    />

    <div class="detail__text">
      <span class="pp-w-caption" title={spool.manufacturer}>{spool.manufacturer}</span>
      <h3 class="detail__name" title={spoolTitle(spool)}>{spool.name}</h3>
      <div class="detail__tags">
        <span class="pp-w-caption">{materialLabel(spool.material)}</span>
        <span class="swatch" style="--swatch: {spool.color_hex}" aria-hidden="true"></span>
        {#if spool.color_name && density !== 'compact'}
          <span class="pp-w-value">{spool.color_name}</span>
        {/if}
      </div>

      {#if density === 'wide'}
        <div class="pp-w-rule"></div>
        <div class="detail__row">
          <span class="pp-w-caption">{t('dashboard.widget.stock.nominal')}</span>
          <span class="pp-w-value">
            {formatNumber(spool.nominal_weight_g, locale)} {t('unit.grams')}
          </span>
        </div>
        <button type="button" class="pp-w-link" onclick={() => onopen(spool.id)}>
          {t('dashboard.widget.spool.open')} →
        </button>
      {:else if density === 'regular'}
        <button type="button" class="pp-w-link" onclick={() => onopen(spool.id)}>
          {t('dashboard.widget.spool.open')} →
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .detail {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--pp-space-3);
    min-height: 0;
    flex: 1 1 auto;
    overflow: hidden;
  }

  [data-density='compact'] {
    flex-direction: column;
    gap: 2px;
  }

  .detail__text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    justify-content: center;
  }

  [data-density='compact'] .detail__text {
    align-items: center;
    text-align: center;
    width: 100%;
  }

  .detail__name {
    font-size: 14px;
    font-weight: 500;
    line-height: 1.25;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .detail__tags {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .swatch {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--swatch, var(--pp-ink-muted));
    border: 1px solid var(--pp-line-strong);
    flex: none;
  }

  .detail__row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-2);
  }
</style>
