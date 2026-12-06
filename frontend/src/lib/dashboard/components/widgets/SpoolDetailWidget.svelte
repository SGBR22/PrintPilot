<script lang="ts">
  /**
   * Виджет «Отдельная катушка».
   *
   * Крупное сегментированное кольцо и «шильдик» с данными: производитель,
   * материал, цвет и полоса остатка от номинала. Компактный вариант
   * оставляет кольцо и подпись, широкий добавляет номинал и переход в склад.
   */

  import type { LocaleCode, WidgetInstance } from '$lib/api/types';
  import { findSpool, spoolTitle } from '$lib/dashboard/data';
  import type { ContentDensity } from '$lib/dashboard/grid';
  import { formatNumber, formatPercentValue } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { loadSpools, spoolsState } from '$lib/stores/spools.svelte';
  import SpoolRing from '$lib/ui/SpoolRing.svelte';

  import SegmentedBar from '../SegmentedBar.svelte';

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
  const low = $derived((spool?.remaining_percent ?? 100) <= 20);
  const ringSize = $derived(density === 'wide' ? 144 : density === 'compact' ? 92 : 120);
</script>

<div class="spool-widget" data-density={density}>
  {#if offline}
    <div class="pp-w-offline">
      <h3>{t('dashboard.widget.offline')}</h3>
      <p>{spoolsState.error ?? t('stock.offline.hint')}</p>
      <button type="button" class="pp-w-link" onclick={() => void loadSpools()}>
        {t('dashboard.widget.retry')}
      </button>
    </div>
  {:else if !widget.settings.spool_id}
    <div class="empty-spool">
      <span class="empty-spool__ring" aria-hidden="true">
        <span class="empty-spool__dot"></span>
      </span>
      <div class="pp-w-empty">
        <h3>{t('dashboard.widget.spool.none')}</h3>
        <p>{t('dashboard.widget.spool.noneHint')}</p>
        <button type="button" class="pp-w-link" onclick={onconfigure}>
          {t('dashboard.widget.spool.choose')}
        </button>
      </div>
    </div>
  {:else if missing}
    <div class="empty-spool">
      <span class="empty-spool__ring empty-spool__ring--broken" aria-hidden="true">
        <span class="empty-spool__dot"></span>
      </span>
      <div class="pp-w-empty">
        <h3>{t('dashboard.widget.spool.missing')}</h3>
        <p>{t('dashboard.widget.spool.missingHint')}</p>
        <button type="button" class="pp-w-link" onclick={onconfigure}>
          {t('dashboard.widget.spool.choose')}
        </button>
      </div>
    </div>
  {:else if spool}
    <div class="spool-body">
      <SpoolRing
        percent={spool.remaining_percent}
        remainingG={spool.remaining_weight_g}
        nominalG={spool.nominal_weight_g}
        colorHex={spool.color_hex}
        size={ringSize}
        {locale}
        {low}
      />

      <div class="spool-plate">
        <span class="pp-w-caption spool-plate__maker" title={spool.manufacturer}>
          {spool.manufacturer}
        </span>
        <h3 class="spool-plate__name" title={spoolTitle(spool)}>{spool.name}</h3>

        <div class="spool-plate__tags">
          <span class="pp-w-caption">{materialLabel(spool.material)}</span>
          <span class="pp-swatch" style="--swatch: {spool.color_hex}" aria-hidden="true"></span>
          {#if spool.color_name && density !== 'compact'}
            <span class="pp-w-value">{spool.color_name}</span>
          {/if}
        </div>

        <div class="spool-plate__bar">
          <SegmentedBar
            percent={spool.remaining_percent}
            segments={density === 'compact' ? 12 : 18}
            height={4}
            tone={low ? 'accent' : 'ink'}
            label={`${formatPercentValue(spool.remaining_percent, locale)}%`}
          />
          <div class="pp-w-row">
            <span class="pp-w-caption">{t('dashboard.widget.stock.remaining')}</span>
            <span class="pp-w-value">
              {formatNumber(spool.remaining_weight_g, locale)}
              {t('unit.grams')}
            </span>
          </div>
        </div>

        {#if density !== 'compact'}
          <button type="button" class="pp-w-link" onclick={() => onopen(spool.id)}>
            {t('dashboard.widget.spool.open')} →
          </button>
        {/if}
      </div>
    </div>
  {/if}

  <div class="pp-widget__strip" data-state={offline ? 'alert' : low && spool ? 'alert' : 'ok'}>
    <span class="pp-widget__strip-dot" aria-hidden="true"></span>
    <span>{spool ? materialLabel(spool.material) : t('kicker.spool')}</span>
    <span class="pp-widget__strip-value">
      {#if spool}
        {formatPercentValue(spool.remaining_percent, locale)}% · {formatNumber(
          spool.nominal_weight_g,
          locale,
        )}
        {t('unit.grams')}
      {:else if missing}
        {t('dashboard.widget.spool.missing')}
      {:else}
        {t('dashboard.widget.spool.none')}
      {/if}
    </span>
  </div>
</div>

<style>
  .spool-widget {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: 1 1 auto;
    min-height: 0;
  }

  .spool-body {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    flex: 1 1 auto;
    min-height: 0;
    overflow: hidden;
  }

  [data-density='compact'] .spool-body {
    flex-direction: column;
    gap: var(--pp-space-2);
    justify-content: center;
  }

  .spool-plate {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    flex: 1 1 auto;
  }

  [data-density='compact'] .spool-plate {
    align-items: center;
    text-align: center;
  }

  .spool-plate__maker {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .spool-plate__name {
    font-size: 15px;
    font-weight: 500;
    line-height: 1.25;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .spool-plate__tags {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-wrap: wrap;
  }

  [data-density='compact'] .spool-plate__tags {
    justify-content: center;
  }

  .spool-plate__bar {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    padding-top: 2px;
  }

  .empty-spool {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    flex: 1 1 auto;
    min-height: 0;
  }

  .empty-spool__ring {
    position: relative;
    display: grid;
    place-items: center;
    width: 92px;
    height: 92px;
    flex: none;
    border: 1px dashed var(--pp-line-strong);
    border-radius: 50%;
  }

  .empty-spool__ring--broken {
    border-color: var(--pp-accent);
  }

  .empty-spool__dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
    animation: dot-pulse 2.4s var(--pp-ease) infinite;
  }

  @container (max-width: 250px) {
    .empty-spool {
      flex-direction: column;
      justify-content: center;
      gap: var(--pp-space-2);
    }

    .empty-spool__ring {
      width: 68px;
      height: 68px;
    }
  }
</style>
