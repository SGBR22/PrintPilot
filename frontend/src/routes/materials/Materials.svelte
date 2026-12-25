<script lang="ts">
  /**
   * Склад физических катушек.
   *
   * Данные приходят из ядра и хранятся в SQLite; поиск, фильтр и сортировка
   * работают поверх уже загруженного списка, поэтому интерфейс отвечает
   * мгновенно. Никаких демонстрационных записей здесь нет: пустой склад
   * выглядит пустым.
   */

  import { onMount, tick } from 'svelte';

  import type { LocaleCode, MaterialType, Spool, SpoolInput } from '$lib/api/types';
  import { isBelowThreshold, materialBreakdown } from '$lib/dashboard/data';
  import { formatNumber, formatPercent } from '$lib/format';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import type { SpoolQuery, SpoolSort } from '$lib/spools/query';
  import { DEFAULT_QUERY, SORTS, querySpools } from '$lib/spools/query';
  import { loadSpools, removeSpool, saveSpool, spoolsState } from '$lib/stores/spools.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';
  import SpoolCard from '$lib/ui/SpoolCard.svelte';
  import SpoolDialog from '$lib/ui/SpoolDialog.svelte';

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const summary = $derived(spoolsState.summary);
  const slices = $derived(materialBreakdown(spoolsState.items));
  const low = $derived(
    spoolsState.items
      .filter((spool) => isBelowThreshold(spool, { unit: 'percent', value: 20 }))
      .sort((a, b) => a.remaining_percent - b.remaining_percent)
      .slice(0, 6),
  );

  let search = $state('');
  let material = $state<MaterialType | 'all'>('all');
  let sort = $state<SpoolSort>(DEFAULT_QUERY.sort);
  /** Катушка, открытая по ссылке из виджета главной страницы. */
  let focusId = $state<string | null>(null);

  const query = $derived<SpoolQuery>({ search, material, sort });
  const visible = $derived(querySpools(spoolsState.items, query));
  const filtered = $derived(
    search.trim() !== '' || material !== 'all' || sort !== DEFAULT_QUERY.sort,
  );

  let editor = $state<{ spool: Spool | null } | null>(null);
  let pendingDelete = $state<Spool | null>(null);
  let deleting = $state(false);
  let actionError = $state<string | null>(null);

  onMount(() => {
    // Виджет «Отдельная катушка» ведёт сюда ссылкой `?focus=<id>`:
    // подсвечиваем катушку и прокручиваем к ней список.
    const params = new URLSearchParams(window.location.hash.split('?')[1] ?? '');
    focusId = params.get('focus');

    void loadSpools().then(async () => {
      if (!focusId) return;
      await tick();
      document.getElementById(`spool-${focusId}`)?.scrollIntoView({ block: 'center' });
    });
  });

  function resetFilters(): void {
    search = '';
    material = 'all';
    sort = DEFAULT_QUERY.sort;
  }

  function openCreate(): void {
    actionError = null;
    editor = { spool: null };
  }

  function openEdit(spool: Spool): void {
    actionError = null;
    editor = { spool };
  }

  function closeEditor(): void {
    editor = null;
  }

  async function handleSave(input: SpoolInput, version: string): Promise<string | null> {
    const id = editor?.spool?.id ?? null;
    const failure = await saveSpool(input, id, version);
    if (!failure) {
      editor = null;
      actionError = null;
    }
    return failure;
  }

  function askDelete(spool: Spool): void {
    actionError = null;
    pendingDelete = spool;
  }

  async function confirmDelete(): Promise<void> {
    const target = pendingDelete;
    if (!target) return;
    deleting = true;
    try {
      const failure = await removeSpool(target.id);
      if (failure) actionError = failure;
      pendingDelete = null;
    } finally {
      deleting = false;
    }
  }

  const sortLabelKey = (value: SpoolSort) => `stock.sort.${value}` as const;
</script>

<div class="pp-page">
  <header class="pp-page__header">
    <span class="pp-label">{t('kicker.stock')}</span>
    <h1 class="pp-page__title">{t('materials.title')}</h1>
    <p class="pp-page__subtitle">{t('materials.subtitle')}</p>
  </header>

  <div class="pp-split">
  <aside class="pp-split__side">
  <section class="stats" aria-label={t('stock.stats.label')}>
    <div class="stat">
      <span class="pp-label">{t('stock.stat.spools')}</span>
      <span class="stat__value">{formatNumber(summary.count, locale)}</span>
    </div>
    <div class="stat">
      <span class="pp-label">{t('stock.stat.remaining')}</span>
      <span class="stat__value">
        {formatNumber(summary.remaining_total_g, locale)} {t('unit.grams')}
      </span>
    </div>
    <div class="stat">
      <span class="pp-label">{t('stock.stat.nominal')}</span>
      <span class="stat__value stat__value--muted">
        {formatNumber(summary.nominal_total_g, locale)} {t('unit.grams')}
      </span>
    </div>
    <div class="stat stat--wide">
      <span class="pp-label">{t('stock.stat.stock')}</span>
      <span class="stat__value">{formatPercent(summary.remaining_percent, locale)}</span>
      <span class="stat__bar" aria-hidden="true">
        <span class="stat__fill" style="width: {summary.remaining_percent}%"></span>
      </span>
    </div>

    <div class="stats__action">
      <Button variant="solid" onclick={openCreate}>{t('stock.add')}</Button>
    </div>
  </section>
  {#if slices.length > 0}
    <section class="side">
      <h2>{t('stock.breakdown')}</h2>
      {#each slices as slice (slice.material)}
        <button type="button" class="slice" aria-pressed={material === slice.material} onclick={() => (material = material === slice.material ? 'all' : slice.material)}>
          <span>{materialLabel(slice.material)}<small>× {slice.count}</small></span>
          <span>{formatNumber(slice.remaining, locale)} {t('unit.grams')}</span>
          <span class="stat__bar"><span class="stat__fill" style="width: {slice.share}%"></span></span>
        </button>
      {/each}
    </section>
    <section class="side">
      <h2>{t('stock.low')}</h2>
      {#each low as spool (spool.id)}
        <button type="button" class="slice" onclick={() => openEdit(spool)}>
          <span class="low"><i style:background={spool.color_hex}></i>{spool.name}</span>
          <span>{formatPercent(spool.remaining_percent, locale)}</span>
        </button>
      {:else}
        <p class="shown">{t('stock.low.none')}</p>
      {/each}
    </section>
  {/if}
  </aside>
  <div class="main">

  {#if focusId}
    <div class="focus" role="status">
      <span class="pp-label">{t('materials.focus.badge')}</span>
      <button type="button" class="focus__clear" onclick={() => (focusId = null)}>
        {t('materials.focus.clear')} ×
      </button>
    </div>
  {/if}

  {#if spoolsState.status === 'error'}
    <div class="notice" role="alert">
      <div>
        <h2>{t('stock.offline.title')}</h2>
        <p>{spoolsState.error ?? t('stock.offline.hint')}</p>
      </div>
      <Button onclick={() => void loadSpools()}>{t('stock.retry')}</Button>
    </div>
  {/if}

  {#if actionError}
    <div class="notice" role="alert">
      <div>
        <h2>{t('stock.actionFailed')}</h2>
        <p>{actionError}</p>
      </div>
    </div>
  {/if}

  {#if spoolsState.items.length > 0}
    <div class="toolbar">
      <div class="search">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="11" cy="11" r="6" />
          <path d="M15.5 15.5 20 20" />
        </svg>
        <input
          type="search"
          bind:value={search}
          placeholder={t('stock.search.placeholder')}
          aria-label={t('stock.search')}
        />
      </div>

      <div class="chips" role="group" aria-label={t('stock.filter.material')}>
        <button
          type="button"
          class="chip"
          class:is-active={material === 'all'}
          aria-pressed={material === 'all'}
          onclick={() => (material = 'all')}
        >
          {t('stock.filter.all')}
        </button>
        {#each slices.map((slice) => slice.material).sort() as type (type)}
          <button
            type="button"
            class="chip"
            class:is-active={material === type}
            aria-pressed={material === type}
            onclick={() => (material = type)}
          >
            {materialLabel(type)}
          </button>
        {/each}
      </div>

      <label class="sort">
        <span class="pp-label">{t('stock.sort.label')}</span>
        <select bind:value={sort}>
          {#each SORTS as option (option)}
            <option value={option}>{t(sortLabelKey(option))}</option>
          {/each}
        </select>
      </label>
    </div>
  {/if}

  {#if spoolsState.status === 'loading' && !spoolsState.loaded}
    <p class="placeholder" aria-live="polite">{t('stock.loading')}</p>
  {:else if spoolsState.items.length === 0}
    <section class="empty">
      <span class="pp-label">{t('stock.empty.label')}</span>
      <h2>{t('stock.empty.title')}</h2>
      <p>{t('stock.empty.hint')}</p>
      <Button variant="solid" onclick={openCreate}>{t('stock.empty.action')}</Button>
    </section>
  {:else if visible.length === 0}
    <section class="empty">
      <span class="pp-label">{t('stock.noMatch.label')}</span>
      <h2>{t('stock.noMatch.title')}</h2>
      <p>{t('stock.noMatch.hint')}</p>
      <Button onclick={resetFilters}>{t('stock.noMatch.reset')}</Button>
    </section>
  {:else}
    <div class="spools pp-stagger">
      {#each visible as spool (spool.id)}
        <SpoolCard
          {spool}
          {locale}
          focused={spool.id === focusId}
          onEdit={openEdit}
          onDelete={askDelete}
        />
      {/each}
    </div>

    {#if filtered}
      <p class="shown pp-label">
        {t('stock.shown', { shown: visible.length, total: spoolsState.items.length })}
      </p>
    {/if}
  {/if}
  </div>
  </div>
</div>

{#if editor}
  <SpoolDialog
    spool={editor.spool}
    {locale}
    onsave={handleSave}
    oncancel={closeEditor}
  />
{/if}

{#if pendingDelete}
  <ConfirmDialog
    title={t('spool.deleteTitle')}
    message={t('spool.deleteHint', { name: pendingDelete.name })}
    confirmLabel={t('spool.delete')}
    busyLabel={t('spool.deleting')}
    busy={deleting}
    onconfirm={() => void confirmDelete()}
    oncancel={() => (pendingDelete = null)}
  />
{/if}

<style>
  .main {
    display: grid;
    gap: var(--pp-space-4);
  }

  .side {
    display: grid;
    gap: var(--pp-space-3);
    padding: var(--pp-space-4) var(--pp-space-5);
    border: var(--pp-card-border);
    border-radius: var(--pp-radius);
    background: var(--pp-card, var(--pp-surface));
    box-shadow: var(--pp-shadow);
  }

  .side h2 {
    font-size: 15px;
    font-weight: 500;
  }

  .slice {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 6px;
    font-size: 14px;
    font-variant-numeric: tabular-nums;
    text-align: start;
  }

  .slice:hover,
  .slice[aria-pressed='true'] {
    color: var(--pp-accent);
  }

  .slice small {
    margin-left: 6px;
    color: var(--pp-ink-muted);
  }

  .slice .stat__bar {
    grid-column: 1 / -1;
    margin: 0;
  }

  .low {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .low i {
    flex: none;
    width: 14px;
    height: 14px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
  }

  .stats {
    display: flex;
    align-items: flex-start;
    gap: var(--pp-space-6);
    flex-wrap: wrap;
    padding: 14px var(--pp-space-5) 18px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background:
      radial-gradient(var(--pp-bg-grid) 1px, transparent 1px) 0 0 / 14px 14px,
      var(--pp-card, var(--pp-surface));
  }

  @media (min-width: 1500px) {
    .stats__action {
      width: 100%;
    }

    .stats__action > :global(*) {
      flex: 1;
      justify-content: center;
      text-align: center;
    }
  }

  .stat {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-1);
    min-width: 88px;
  }

  .stat--wide {
    min-width: 150px;
  }

  .stat__value {
    font-family: var(--pp-font-display);
    font-variant-numeric: tabular-nums;
    font-size: 20px;
    line-height: 1.1;
    color: var(--pp-ink);
    white-space: nowrap;
  }

  .stat__value--muted {
    color: var(--pp-ink-muted);
  }

  .stat__bar {
    display: block;
    height: 3px;
    margin-top: var(--pp-space-2);
    background: var(--pp-line);
    border-radius: 999px;
    overflow: hidden;
  }

  .stat__fill {
    display: block;
    height: 100%;
    background: var(--pp-ink);
    transition: width var(--pp-transition);
  }

  .stats__action {
    align-self: center;
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
  }

  .notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-4);
    padding: var(--pp-space-4) var(--pp-space-5);
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius);
    background: var(--pp-accent-soft);
  }

  .notice h2 {
    font-size: 15px;
    color: var(--pp-accent);
  }

  .notice p {
    font-size: var(--pp-text-small);
    color: var(--pp-ink-soft);
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    flex-wrap: wrap;
  }

  .search {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    flex: 1 1 260px;
    min-width: 200px;
    max-width: 340px;
    padding: 0 var(--pp-space-3);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface);
  }

  .search svg {
    width: 15px;
    height: 15px;
    flex: none;
    fill: none;
    stroke: var(--pp-ink-muted);
    stroke-width: 1.5;
    stroke-linecap: round;
  }

  .search input {
    flex: 1 1 auto;
    min-width: 0;
    padding: 8px 0;
    border: 0;
    background: transparent;
    color: var(--pp-ink);
    font: inherit;
    font-size: 14px;
  }

  .search input:focus-visible {
    outline: none;
  }

  .search:focus-within {
    border-color: var(--pp-ink);
  }

  .chips {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .chip {
    padding: 4px 9px;
    border: 1px solid var(--pp-line);
    border-radius: 999px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.06em;
    color: var(--pp-ink-muted);
    transition: color var(--pp-transition), border-color var(--pp-transition),
      background var(--pp-transition);
  }

  .chip:hover {
    color: var(--pp-ink);
    border-color: var(--pp-line-strong);
  }

  .chip.is-active {
    color: var(--pp-ink-inverse);
    background: var(--pp-ink);
    border-color: var(--pp-ink);
  }

  .sort {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    margin-left: auto;
  }

  .sort select {
    padding: 6px var(--pp-space-2);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface);
    color: var(--pp-ink);
    font: inherit;
    font-size: 13px;
  }

  .spools {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(316px, 100%), 1fr));
    gap: var(--pp-space-4);
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--pp-space-3);
    padding: var(--pp-space-7) var(--pp-space-6);
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background:
      radial-gradient(var(--pp-bg-grid) 1px, transparent 1px) 0 0 / 14px 14px,
      var(--pp-surface);
  }

  .empty h2 {
    font-size: 20px;
    font-weight: 500;
  }

  .empty p {
    max-width: 52ch;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .placeholder {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .shown {
    padding-top: var(--pp-space-2);
  }

  .focus {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    padding: var(--pp-space-2) var(--pp-space-4);
    border-left: 2px solid var(--pp-accent);
    background: var(--pp-surface);
  }

  .focus__clear {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    border-bottom: 1px solid var(--pp-line-strong);
  }

  .focus__clear:hover {
    color: var(--pp-ink);
    border-color: var(--pp-ink);
  }

  @media (max-width: 760px) {
    .stats {
      gap: var(--pp-space-4);
    }

    .stat__value {
      font-size: 17px;
    }
  }
</style>
