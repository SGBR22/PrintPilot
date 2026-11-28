<script lang="ts">
  /**
   * Настройки экземпляра виджета.
   *
   * Диалог показывает только те поля, которые относятся к типу виджета:
   * выбор катушки для «Отдельной катушки» и порог для «Заканчивающихся
   * материалов». У остальных типов настроек нет — вместо пустой формы
   * выводится честное сообщение.
   */

  import { onMount, untrack } from 'svelte';

  import type { ThresholdUnit, WidgetInstance } from '$lib/api/types';
  import { DEFAULT_LOW_STOCK_THRESHOLD } from '$lib/api/types';
  import { spoolTitle } from '$lib/dashboard/data';
  import { t } from '$lib/i18n';
  import { formatNumber, formatPercentValue } from '$lib/format';
  import type { LocaleCode } from '$lib/api/types';
  import { settingsState } from '$lib/stores/settings.svelte';
  import { spoolsState } from '$lib/stores/spools.svelte';
  import { updateWidgetSettings } from '$lib/stores/dashboard.svelte';
  import Button from '$lib/ui/Button.svelte';

  let {
    widget,
    onclose,
  }: {
    widget: WidgetInstance;
    onclose: () => void;
  } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const threshold = $derived(widget.settings.threshold ?? DEFAULT_LOW_STOCK_THRESHOLD);

  // Начальные значения снимаются один раз при открытии диалога: это черновик,
  // а не живая связь с виджетом.
  let spoolId = $state(untrack(() => widget.settings.spool_id ?? ''));
  let search = $state('');
  // `type="number"` отдаёт из привязки число, поэтому черновик принимает оба
  // вида и нормализует их перед проверкой.
  let thresholdValue = $state<string | number>(
    untrack(() => threshold.value ?? DEFAULT_LOW_STOCK_THRESHOLD.value),
  );
  let unit = $state<ThresholdUnit>(
    untrack(() => threshold.unit ?? DEFAULT_LOW_STOCK_THRESHOLD.unit),
  );

  let dialogElement = $state<HTMLDialogElement | null>(null);

  onMount(() => {
    dialogElement?.showModal();
  });

  const filtered = $derived(
    spoolsState.items.filter((spool) => {
      const query = search.trim().toLowerCase();
      if (query === '') return true;
      return (
        spool.name.toLowerCase().includes(query) ||
        spool.manufacturer.toLowerCase().includes(query) ||
        (spool.color_name ?? '').toLowerCase().includes(query)
      );
    }),
  );

  const numeric = $derived(
    typeof thresholdValue === 'number'
      ? thresholdValue
      : Number.parseFloat(String(thresholdValue).replace(',', '.')),
  );
  const thresholdMax = $derived(unit === 'percent' ? 100 : 20_000);
  const thresholdValid = $derived(
    Number.isFinite(numeric) && numeric >= 0 && numeric <= thresholdMax,
  );
  const hasSettings = $derived(widget.kind === 'spool_detail' || widget.kind === 'low_stock');
  const canApply = $derived(
    widget.kind === 'low_stock' ? thresholdValid : true,
  );

  function choose(spool: { id: string }): void {
    spoolId = spool.id;
  }

  function apply(): void {
    if (!canApply) return;
    if (widget.kind === 'spool_detail') {
      updateWidgetSettings(widget.id, spoolId === '' ? {} : { spool_id: spoolId });
    } else if (widget.kind === 'low_stock') {
      updateWidgetSettings(widget.id, {
        threshold: { value: numeric, unit },
      });
    }
    onclose();
  }
</script>

<dialog bind:this={dialogElement} class="pp-settings" onclose={onclose} aria-labelledby="widget-settings-title">
  <div class="pp-settings__body">
    <span class="pp-label">WIDGET</span>
    <h2 id="widget-settings-title">{t('dashboard.settings.title')}</h2>

    {#if widget.kind === 'spool_detail'}
      <div class="pp-settings__field">
        <span class="pp-settings__label">
          {t('dashboard.settings.spool')}
          <span class="pp-settings__hint">{t('dashboard.settings.spool.hint')}</span>
        </span>

        {#if spoolsState.items.length === 0}
          <p class="pp-settings__hint">{t('dashboard.settings.spool.empty')}</p>
        {:else}
          <input
            class="pp-profile__input"
            type="search"
            bind:value={search}
            placeholder={t('stock.search.placeholder')}
            aria-label={t('stock.search')}
          />
          <div class="pp-spool-pick" role="listbox" aria-label={t('dashboard.settings.spool')}>
            {#each filtered as spool (spool.id)}
              <button
                type="button"
                role="option"
                aria-selected={spoolId === spool.id}
                class="pp-spool-option"
                class:is-active={spoolId === spool.id}
                onclick={() => choose(spool)}
              >
                <span class="pp-swatch" style="--swatch: {spool.color_hex}" aria-hidden="true"></span>
                <span class="pp-spool-option__name" title={spoolTitle(spool)}>
                  {spoolTitle(spool)}
                </span>
                <span class="pp-spool-option__value">
                  {formatPercentValue(spool.remaining_percent, locale)}%
                </span>
                <span class="pp-spool-option__value">
                  {formatNumber(spool.remaining_weight_g, locale)} {t('unit.grams')}
                </span>
              </button>
            {/each}
            {#if filtered.length === 0}
              <p class="pp-settings__hint pick__empty">{t('stock.noMatch.title')}</p>
            {/if}
          </div>
        {/if}
      </div>
    {:else if widget.kind === 'low_stock'}
      <div class="pp-settings__field">
        <span class="pp-settings__label">
          {t('dashboard.settings.threshold')}
          <span class="pp-settings__hint">{t('dashboard.settings.threshold.hint')}</span>
        </span>

        <div class="threshold">
          <input
            class="pp-number"
            type="number"
            min="0"
            max={thresholdMax}
            step={unit === 'percent' ? 1 : 10}
            bind:value={thresholdValue}
            aria-label={t('dashboard.settings.threshold')}
          />
          <div class="pp-unit-toggle" role="group" aria-label={t('dashboard.settings.unit')}>
            <button
              type="button"
              class:is-active={unit === 'percent'}
              aria-pressed={unit === 'percent'}
              onclick={() => (unit = 'percent')}
            >
              %
            </button>
            <button
              type="button"
              class:is-active={unit === 'grams'}
              aria-pressed={unit === 'grams'}
              onclick={() => (unit = 'grams')}
            >
              {t('unit.grams')}
            </button>
          </div>
        </div>

        {#if !thresholdValid}
          <p class="error" role="alert">{t('dashboard.settings.invalid')}</p>
        {/if}
      </div>
    {:else}
      <p class="pp-settings__hint">{t('dashboard.settings.none')}</p>
    {/if}
  </div>

  <footer class="pp-settings__foot">
    <Button onclick={onclose}>{t('common.cancel')}</Button>
    {#if hasSettings}
      <Button variant="solid" disabled={!canApply} onclick={apply}>
        {t('dashboard.settings.close')}
      </Button>
    {:else}
      <Button variant="solid" onclick={onclose}>{t('dashboard.settings.close')}</Button>
    {/if}
  </footer>
</dialog>

<style>
  .threshold {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    flex-wrap: wrap;
  }

  .error {
    color: var(--pp-accent);
    font-size: 12px;
  }

  .pick__empty {
    padding: var(--pp-space-3);
  }
</style>
