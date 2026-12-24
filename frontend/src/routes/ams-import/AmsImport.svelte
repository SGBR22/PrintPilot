<script lang="ts">
  /**
   * Импорт катушек из AMS в склад с подтверждением пользователя.
   *
   * Ядро строит план по живому снимку AMS: пустые треи пропускаются,
   * привязанные слоты помечаются, совпадения по материалу и цвету предлагают
   * привязку вместо дубликата. Экран только показывает план и отправляет
   * решения; никакой логики дедупликации здесь нет.
   */

  import { onMount } from 'svelte';

  import { parseAmsImportPrinterId } from '$app/router';
  import { confirmAmsImport, getAmsImportPlan, unlinkAmsSlot } from '$lib/api/client';
  import { ApiError, errorMessage } from '$lib/api/errors';
  import type {
    AmsImportAction,
    AmsImportView,
    AmsTrayImport,
  } from '$lib/api/printers';
  import type { LocaleCode, SpoolInput } from '$lib/api/types';
  import { formatNumber } from '$lib/format';
  import { t } from '$lib/i18n';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';

  /** Решение по трею в редактируемом виде: черновик можно поправить до отправки. */
  interface DecisionDraft {
    action: AmsImportAction;
    spool: SpoolInput | null;
    spool_id: string | null;
    previous_empty: boolean;
  }

  const locale = $derived(settingsState.values.locale as LocaleCode);

  let printerId = $state<string | null>(null);
  let plan = $state<AmsImportView | null>(null);
  let loading = $state(true);
  let unavailable = $state(false);
  let error = $state<string | null>(null);
  let submitting = $state(false);
  let decisions = $state<Record<string, DecisionDraft>>({});

  /** Треи, по которым есть что решать (не пустые и не привязанные). */
  const actionable = $derived(
    (plan?.trays ?? []).filter(
      (tray) => tray.status === 'new' || tray.status === 'matches_existing',
    ),
  );
  /** Уже привязанные слоты: привязку можно снять после замены катушки. */
  const linkedTrays = $derived((plan?.trays ?? []).filter((tray) => tray.status === 'linked'));
  let unlinking = $state<string | null>(null);
  let unlinkError = $state<string | null>(null);

  const changeOf = (tray: AmsTrayImport) =>
    plan?.changes.find((change) => change.ams_unit === tray.ams_unit && change.slot === tray.slot);
  const isChosen = (id: string, except: string) =>
    Object.entries(decisions).some(
      ([slot, entry]) => slot !== except && entry.action === 'link_existing' && entry.spool_id === id,
    );

  function key(tray: AmsTrayImport): string {
    return `${tray.ams_unit}:${tray.slot}`;
  }

  // В подзаголовке — имя принтера, а не его внутренний идентификатор.
  const printerName = $derived(
    printersState.snapshots.find((snapshot) => snapshot.printer.id === printerId)?.printer.name ??
      printerId ??
      '—',
  );

  onMount(() => {
    printerId = parseAmsImportPrinterId(window.location.hash);
    void load();
    return startPrinterStream();
  });

  async function load(): Promise<void> {
    if (!printerId) {
      error = t('amsImport.loadError');
      loading = false;
      return;
    }
    loading = true;
    unavailable = false;
    error = null;
    try {
      plan = await getAmsImportPlan(printerId);
      const next: Record<string, DecisionDraft> = {};
      const taken = new Set<string>();
      for (const tray of plan.trays) {
        // Две одинаковые катушки не должны получить одну и ту же запись склада.
        const match = tray.candidates.find((candidate) => !taken.has(candidate.spool_id));
        if (match) taken.add(match.spool_id);
        if (tray.status === 'new' || (tray.status === 'matches_existing' && !match)) {
          next[key(tray)] = {
            action: 'create_new',
            spool: tray.draft ? { ...tray.draft } : null,
            spool_id: null,
            previous_empty: false,
          };
        } else if (tray.status === 'matches_existing') {
          // По умолчанию — привязка к первому совпадению: так склад не
          // разрастается дубликатами, а пользователь может выбрать «новая».
          next[key(tray)] = {
            action: 'link_existing',
            spool: tray.draft ? { ...tray.draft } : null,
            spool_id: match?.spool_id ?? null,
            previous_empty: false,
          };
        }
      }
      decisions = next;
    } catch (cause) {
      if (cause instanceof ApiError && cause.code === 'ams_unavailable') {
        unavailable = true;
      } else {
        error = errorMessage(cause);
      }
    } finally {
      loading = false;
    }
  }

  function setAction(tray: AmsTrayImport, action: AmsImportAction): void {
    const entry = decisions[key(tray)];
    if (!entry) return;
    entry.action = action;
    if (action === 'link_existing') {
      entry.spool_id ??= [...tray.candidates, ...(plan?.others ?? [])][0]?.spool_id ?? null;
    }
  }

  async function unlink(tray: AmsTrayImport): Promise<void> {
    if (!printerId || unlinking) return;
    unlinking = key(tray);
    unlinkError = null;
    try {
      await unlinkAmsSlot(printerId, tray.ams_unit, tray.slot);
      // Слот снова свободен: перестраиваем план, чтобы предложить импорт.
      await load();
    } catch (cause) {
      unlinkError = errorMessage(cause);
    } finally {
      unlinking = null;
    }
  }

  async function submit(): Promise<void> {
    if (!printerId || submitting) return;
    // «Пропустить» тоже отправляется: ядро больше не спросит об этой катушке.
    const payload = Object.entries(decisions).map(([slotKey, entry]) => {
        const [unit = 0, slot = 0] = slotKey.split(':').map(Number);
        return {
          ams_unit: unit,
          slot,
          action: entry.action,
          spool: entry.action === 'create_new' ? entry.spool : null,
          spool_id: entry.action === 'link_existing' ? entry.spool_id : null,
          previous_empty: entry.previous_empty,
        };
      });
    submitting = true;
    error = null;
    try {
      await confirmAmsImport(printerId, payload);
      // Новые катушки уже на складе: возвращаем пользователя к нему.
      window.location.hash = '#/materials';
    } catch (cause) {
      error = errorMessage(cause);
      submitting = false;
    }
  }
</script>

<section class="pp-page screen" aria-busy={loading}>
  <header class="head">
    <div>
      <h1 class="pp-page__title">{t('amsImport.title')}</h1>
      <p class="pp-page__subtitle">
        {t('amsImport.subtitle').replace('{printer}', printerName)}
      </p>
    </div>
    {#if printerId}
      <a class="btn back" href="#/printers/{encodeURIComponent(printerId)}">
        {t('amsImport.back')}
      </a>
    {/if}
  </header>

  {#if loading}
    <p class="state">{t('amsImport.loading')}</p>
  {:else if unavailable}
    <div class="state">
      <p>{t('amsImport.unavailable')}</p>
      <Button onclick={() => void load()}>{t('amsImport.retry')}</Button>
    </div>
  {:else if error && !plan}
    <div class="state">
      <p>{error}</p>
      <Button onclick={() => void load()}>{t('amsImport.retry')}</Button>
    </div>
  {:else if plan}
    {#if plan.refreshed_weights > 0}
      <p class="notice">
        {t('amsImport.refreshed').replace('{count}', formatNumber(plan.refreshed_weights, locale))}
      </p>
    {/if}

    {#if actionable.length === 0}
      <p class="state">{t('amsImport.empty')}</p>
    {:else}
      <ul class="trays">
        {#each actionable as tray (key(tray))}
          {@const entry = decisions[key(tray)]}
          {@const trayKey = key(tray)}
          {@const previous = changeOf(tray)?.previous}
          {@const rest = plan.others.filter(
            (other) => !tray.candidates.some((candidate) => candidate.spool_id === other.spool_id),
          )}
          <li class="tray">
            <header class="tray__head">
              <span
                class="swatch"
                style="background: {tray.color_hex ?? 'var(--pp-ink-muted)'}"
                aria-hidden="true"
              ></span>
              <span class="tray__title">
                {t('amsImport.unit')}
                {tray.ams_unit + 1} · {t('amsImport.slot')}
                {tray.slot + 1}
              </span>
              <span class="tray__material">
                {tray.material_raw && tray.material_raw !== materialLabel(tray.material)
                  ? `${tray.material_raw} (${materialLabel(tray.material)})`
                  : materialLabel(tray.material)}
              </span>
              <span class="tray__remain">
                {t('amsImport.remaining')}:
                {tray.remaining_percent === null ? '—' : `${tray.remaining_percent} %`}
              </span>
            </header>

            <div class="tray__actions" role="radiogroup">
              <label>
                <input
                  type="radio"
                  name="action-{trayKey}"
                  checked={entry?.action === 'link_existing'}
                  disabled={plan.others.length === 0}
                  onchange={() => setAction(tray, 'link_existing')}
                />
                {t('amsImport.action.link')}
              </label>
              <label>
                <input
                  type="radio"
                  name="action-{trayKey}"
                  checked={entry?.action === 'create_new'}
                  onchange={() => setAction(tray, 'create_new')}
                />
                {t('amsImport.action.new')}
              </label>
              <label>
                <input
                  type="radio"
                  name="action-{trayKey}"
                  checked={entry?.action === 'skip'}
                  onchange={() => setAction(tray, 'skip')}
                />
                {t('amsImport.action.skip')}
              </label>
            </div>

            {#if entry?.action === 'link_existing'}
              <label class="field field--wide">
                <span>{t('amsImport.candidates')}</span>
                <select
                  value={entry.spool_id ?? ''}
                  onchange={(event) => {
                    entry.spool_id = (event.target as HTMLSelectElement).value;
                  }}
                >
                  {#each [...tray.candidates, ...rest] as candidate (candidate.spool_id)}
                    <option value={candidate.spool_id} disabled={isChosen(candidate.spool_id, trayKey)}>
                      {candidate.manufacturer}
                      {candidate.name} — {formatNumber(candidate.remaining_weight_g, locale)}
                      / {formatNumber(candidate.nominal_weight_g, locale)} г
                    </option>
                  {/each}
                </select>
              </label>
            {:else if entry?.action === 'create_new' && entry.spool}
              <div class="fields">
                <label class="field">
                  <span>{t('amsImport.field.manufacturer')}</span>
                  <input type="text" bind:value={entry.spool.manufacturer} />
                </label>
                <label class="field">
                  <span>{t('amsImport.field.name')}</span>
                  <input type="text" bind:value={entry.spool.name} />
                </label>
                <label class="field">
                  <span>{t('amsImport.field.nominal')}</span>
                  <input type="number" min="50" max="20000" bind:value={entry.spool.nominal_weight_g} />
                </label>
                <label class="field">
                  <span>{t('amsImport.field.remainingG')}</span>
                  <input
                    type="number"
                    min="0"
                    max={entry.spool.nominal_weight_g}
                    bind:value={entry.spool.remaining_weight_g}
                  />
                </label>
              </div>
            {/if}
            {#if entry && previous && !(entry.action === 'link_existing' && entry.spool_id === previous.spool_id)}
              <label class="previous">
                <input type="checkbox" bind:checked={entry.previous_empty} />
                {t('amsImport.previousEmpty', {
                  name: `${previous.manufacturer} ${previous.name}`,
                  grams: formatNumber(previous.remaining_weight_g, locale),
                })}
              </label>
            {/if}
          </li>
        {/each}
      </ul>

      {#if error}
        <p class="error">{error}</p>
      {/if}

      <footer class="foot">
        <Button variant="solid" disabled={submitting} onclick={() => void submit()}>
          {t('amsImport.confirm')}
        </Button>
      </footer>
    {/if}

    {#if linkedTrays.length > 0}
      <h2 class="linked__title">{t('amsImport.linkedTitle')}</h2>
      <ul class="linked">
        {#each linkedTrays as tray (key(tray))}
          <li class="linked__row">
            <span
              class="swatch"
              style="background: {tray.color_hex ?? 'var(--pp-ink-muted)'}"
              aria-hidden="true"
            ></span>
            <span>
              {t('amsImport.unit')} {tray.ams_unit + 1} · {t('amsImport.slot')} {tray.slot + 1}
              — {tray.material_raw ?? '—'}
            </span>
            <Button disabled={unlinking !== null} onclick={() => void unlink(tray)}>
              {t('amsImport.unlink')}
            </Button>
          </li>
        {/each}
      </ul>
      {#if unlinkError}
        <p class="error">{unlinkError}</p>
      {/if}
    {/if}
  {/if}
</section>

<style>
  .previous {
    display: flex;
    gap: var(--pp-space-2);
    align-items: baseline;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .screen {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-4);
    max-width: 960px;
  }

  .head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--pp-space-4);
  }

  .back {
    flex: none;
    padding: 8px 14px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    background: var(--pp-card, var(--pp-surface));
    color: var(--pp-ink);
    font-size: 13px;
    text-decoration: none;
  }

  .state {
    color: var(--pp-ink-muted);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--pp-space-3);
    padding: var(--pp-space-5);
    border: var(--pp-card-border);
    border-radius: var(--pp-radius);
    background: var(--pp-card, var(--pp-surface));
  }

  .linked__title {
    font-size: 0.9rem;
    margin: 0;
  }

  .linked {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
  }

  .linked__row {
    padding: var(--pp-space-3) var(--pp-space-4);
    border: var(--pp-card-border);
    border-radius: var(--pp-radius);
    background: var(--pp-card, var(--pp-surface));
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
  }

  .linked__row > span:nth-child(2) {
    flex: 1;
  }

  .notice {
    border: 1px solid var(--pp-line);
    padding: var(--pp-space-2) var(--pp-space-3);
    font-family: var(--pp-label-font);
    font-size: 0.8rem;
    text-transform: var(--pp-label-transform);
  }

  .trays {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .tray {
    border: var(--pp-card-border);
    border-radius: var(--pp-radius);
    box-shadow: var(--pp-shadow);
    background: var(--pp-card, var(--pp-surface));
    padding: var(--pp-space-4);
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
  }

  .tray__head {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    flex-wrap: wrap;
  }

  .swatch {
    width: 14px;
    height: 14px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    flex-shrink: 0;
  }

  .tray__title {
    font-family: var(--pp-label-font);
    font-size: 0.8rem;
    text-transform: var(--pp-label-transform);
  }

  .tray__material {
    font-weight: 600;
  }

  .tray__remain {
    color: var(--pp-ink-muted);
  }

  .tray__actions {
    display: flex;
    gap: var(--pp-space-4);
    flex-wrap: wrap;
  }

  .tray__actions label {
    display: inline-flex;
    align-items: center;
    gap: var(--pp-space-2);
    cursor: pointer;
  }

  .fields {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--pp-space-3);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-1);
  }

  .field span {
    font-family: var(--pp-label-font);
    font-size: 0.75rem;
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
  }

  .field input,
  .field select {
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    padding: var(--pp-space-2) var(--pp-space-3);
    font: inherit;
    background: transparent;
    color: inherit;
  }

  .error {
    color: var(--pp-danger, #d0342c);
  }

  .foot {
    display: flex;
    justify-content: flex-end;
  }
</style>
