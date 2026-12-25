<script lang="ts">
  /**
   * Карточка одной физической катушки.
   *
   * Содержит только то, что есть в базе: остаток, цвет, массу, стоимость и
   * дату. Ничего декоративного — акцент используется один раз, для маркера
   * низкого остатка.
   */

  import type { LocaleCode, Spool } from '$lib/api/types';
  import { formatDate, formatMoney } from '$lib/format';
  import { t } from '$lib/i18n';
  import { LOW_STOCK_PERCENT } from '$lib/spools/query';
  import { materialLabel, spoolSerial } from '$lib/spools/labels';
  import SpoolRing from '$lib/ui/SpoolRing.svelte';

  let {
    spool,
    locale,
    focused = false,
    onEdit,
    onDelete,
  }: {
    spool: Spool;
    locale: LocaleCode;
    /** Катушка открыта по ссылке из виджета главной страницы. */
    focused?: boolean;
    /** Без обработчиков карточка только показывает катушку. */
    onEdit?: (spool: Spool) => void;
    onDelete?: (spool: Spool) => void;
  } = $props();

  const low = $derived(spool.remaining_percent <= LOW_STOCK_PERCENT);
  const empty = $derived(spool.remaining_weight_g === 0);
</script>

<article
  id="spool-{spool.id}"
  class="spool"
  class:spool--low={low}
  class:spool--view={!onEdit}
  data-focused={focused ? 'true' : 'false'}
>
  <header class="spool__head">
    <span class="spool__material pp-label">{materialLabel(spool.material)}</span>
    <span class="spool__serial pp-label">#{spoolSerial(spool.id)}</span>
    <span class="spool__swatch" style="--swatch: {spool.color_hex}" aria-hidden="true"></span>

    {#if onEdit && onDelete}
    <div class="spool__actions">
      <button
        type="button"
        class="spool__action"
        onclick={() => onEdit(spool)}
        title={t('spool.edit')}
        aria-label={t('spool.edit')}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M4 20h4L20 8l-4-4L4 16v4z M14 6l4 4" />
        </svg>
      </button>
      <button
        type="button"
        class="spool__action spool__action--danger"
        onclick={() => onDelete(spool)}
        title={t('spool.delete')}
        aria-label={t('spool.delete')}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v6 M14 11v6" />
        </svg>
      </button>
    </div>
    {/if}
  </header>

  <div class="spool__body">
    <SpoolRing
      percent={spool.remaining_percent}
      remainingG={spool.remaining_weight_g}
      nominalG={spool.nominal_weight_g}
      colorHex={spool.color_hex}
      {locale}
      {low}
      size={onEdit ? undefined : 104}
    />

    <div class="spool__text">
      <span class="pp-label">{spool.manufacturer}</span>
      <h3 class="spool__name">{spool.name}</h3>
      <p class="spool__color">
        <span class="spool__dot" style="--swatch: {spool.color_hex}" aria-hidden="true"></span>
        {spool.color_name ?? spool.color_hex.toUpperCase()}
      </p>

      {#if onEdit}
      <dl class="spool__facts">
        <div>
          <dt>{t('spool.addedAt')}</dt>
          <dd>{formatDate(spool.added_at, locale)}</dd>
        </div>
        {#if spool.purchase_cost}
          <div>
            <dt>{t('spool.cost')}</dt>
            <dd>
              {formatMoney(
                spool.purchase_cost.amount_minor,
                spool.purchase_cost.currency,
                locale,
              )}
            </dd>
          </div>
        {/if}
      </dl>
      {/if}
    </div>
  </div>

  {#if low}
    <p class="spool__status">
      <span class="spool__statusDot" aria-hidden="true"></span>
      {empty ? t('spool.empty') : t('spool.low')}
    </p>
  {/if}
</article>

<style>
  .spool {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    padding: var(--pp-space-4);
    background: var(--pp-card, var(--pp-surface));
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
    border-radius: var(--pp-radius);
    transition: border-color var(--pp-transition);
  }

  .spool[data-focused='true'] {
    border-color: var(--pp-accent);
    box-shadow: inset 0 0 0 1px var(--pp-accent);
  }

  .spool:hover {
    border-color: var(--pp-line-strong);
  }

  .spool--low {
    border-color: var(--pp-line-strong);
  }

  .spool__head {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    min-height: 22px;
  }

  .spool__material {
    color: var(--pp-ink);
  }

  .spool__serial {
    color: var(--pp-ink-muted);
  }

  .spool__swatch {
    width: 12px;
    height: 12px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--swatch);
  }

  .spool__actions {
    display: flex;
    align-items: center;
    gap: 2px;
    margin-left: auto;
    opacity: 0.45;
    transition: opacity var(--pp-transition);
  }

  .spool:hover .spool__actions,
  .spool:focus-within .spool__actions {
    opacity: 1;
  }

  .spool__action {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border: 1px solid transparent;
    border-radius: var(--pp-radius-sm);
    color: var(--pp-ink-muted);
    transition: color var(--pp-transition), border-color var(--pp-transition);
  }

  .spool__action:hover {
    color: var(--pp-ink);
    border-color: var(--pp-line-strong);
  }

  .spool__action--danger:hover {
    color: var(--pp-danger);
    border-color: var(--pp-danger);
  }

  .spool__action svg {
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .spool__body {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
  }

  /* В ответе помощника места мало: название важнее, переносим его. */
  .spool--view {
    padding: var(--pp-space-3);
  }

  .spool--view .spool__body {
    gap: var(--pp-space-3);
  }

  .spool--view .spool__name {
    overflow-wrap: anywhere;
    white-space: normal;
  }

  .spool__text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .spool__name {
    font-size: 15px;
    font-weight: 550;
    letter-spacing: -0.01em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .spool__color {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--pp-text-small);
    color: var(--pp-ink-soft);
    min-width: 0;
  }

  .spool__dot {
    width: 8px;
    height: 8px;
    flex: none;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    background: var(--swatch);
  }

  .spool__facts {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin: var(--pp-space-2) 0 0;
  }

  .spool__facts > div {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--pp-space-2);
    font-size: 11px;
    font-family: var(--pp-font-data);
  }

  dt {
    color: var(--pp-ink-muted);
    text-transform: var(--pp-label-transform);
    letter-spacing: var(--pp-label-tracking);
    font-size: var(--pp-label-size);
  }

  dd {
    margin: 0;
    white-space: nowrap;
    color: var(--pp-ink-soft);
    font-variant-numeric: tabular-nums;
  }

  .spool__status {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: auto;
    padding-top: var(--pp-space-2);
    border-top: 1px solid var(--pp-line);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-accent);
  }

  .spool__statusDot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--pp-accent);
  }

  @media (max-width: 420px) {
    .spool__actions {
      opacity: 1;
    }
  }
</style>
