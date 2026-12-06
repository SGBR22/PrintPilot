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
  import { DEFAULT_LOW_STOCK_THRESHOLD, isPrinterKind, JOG_STEPS_MM } from '$lib/api/types';
  import { spoolTitle } from '$lib/dashboard/data';
  import { t } from '$lib/i18n';
  import { formatNumber, formatPercentValue } from '$lib/format';
  import type { LocaleCode } from '$lib/api/types';
  import { seriesCatalog } from '$lib/printers/series';
  import { printersState } from '$lib/printers/store.svelte';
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
  let printerId = $state(untrack(() => widget.settings.printer_id ?? ''));
  let series = $state<string[]>(untrack(() => [...(widget.settings.series ?? [])]));
  let jogStep = $state(untrack(() => widget.settings.jog_step ?? 10));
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
  const hasSettings = $derived(
    widget.kind === 'spool_detail' ||
      widget.kind === 'low_stock' ||
      isPrinterKind(widget.kind),
  );
  const canApply = $derived(
    widget.kind === 'low_stock' ? thresholdValid : true,
  );
  const printers = $derived(printersState.snapshots);
  const selectedPrinter = $derived(
    printers.find((snapshot) => snapshot.printer.id === printerId),
  );
  const availableSeries = $derived(
    selectedPrinter ? seriesCatalog(selectedPrinter.telemetry) : [],
  );

  function toggleSeries(key: string): void {
    series = series.includes(key) ? series.filter((entry) => entry !== key) : [...series, key];
  }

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
    } else if (isPrinterKind(widget.kind)) {
      updateWidgetSettings(widget.id, {
        ...widget.settings,
        printer_id: printerId === '' ? undefined : printerId,
        ...(widget.kind === 'printer_chart' ? { series } : {}),
        ...(widget.kind === 'printer_controls' ? { jog_step: jogStep } : {}),
      });
    }
    onclose();
  }
</script>

<dialog bind:this={dialogElement} class="pp-settings" onclose={onclose} aria-labelledby="widget-settings-title">
  <div class="pp-settings__body">
    <span class="pp-label">{t('kicker.widget')}</span>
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
    {:else if isPrinterKind(widget.kind)}
      <div class="pp-settings__field">
        <span class="pp-settings__label">
          {t('dashboard.settings.printer')}
          <span class="pp-settings__hint">{t('dashboard.settings.printer.hint')}</span>
        </span>
        {#if printers.length === 0}
          <p class="pp-settings__hint">{t('dashboard.settings.printer.empty')}</p>
        {:else}
          <select class="pp-profile__input" bind:value={printerId} aria-label={t('dashboard.settings.printer')}>
            <option value="">{t('dashboard.settings.printer.none')}</option>
            {#each printers as snapshot (snapshot.printer.id)}
              <option value={snapshot.printer.id}>
                {snapshot.printer.name} · {snapshot.printer.model ?? snapshot.printer.serial}
              </option>
            {/each}
          </select>
        {/if}
      </div>

      {#if widget.kind === 'printer_chart'}
        <div class="pp-settings__field">
          <span class="pp-settings__label">
            {t('dashboard.settings.series')}
            <span class="pp-settings__hint">{t('dashboard.settings.series.hint')}</span>
          </span>
          {#if availableSeries.length === 0}
            <p class="pp-settings__hint">{t('dashboard.settings.series.empty')}</p>
          {:else}
            <div class="series">
              {#each availableSeries as entry (entry.key)}
                <label>
                  <input
                    type="checkbox"
                    checked={series.includes(entry.key)}
                    onchange={() => toggleSeries(entry.key)}
                  />
                  {entry.label}
                </label>
              {/each}
            </div>
          {/if}
        </div>
      {:else if widget.kind === 'printer_controls'}
        <div class="pp-settings__field">
          <span class="pp-settings__label">{t('dashboard.settings.step')}</span>
          <select class="pp-profile__input" bind:value={jogStep}>
            {#each JOG_STEPS_MM as value (value)}
              <option value={value}>{value} {t('printers.jog.mm')}</option>
            {/each}
          </select>
        </div>
      {/if}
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
    color: var(--pp-danger);
    font-size: 12px;
  }

  .pick__empty {
    padding: var(--pp-space-3);
  }

  .series {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 2px 10px;
    max-height: 180px;
    overflow: auto;
  }

  .series label {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
  }
</style>
