<script lang="ts">
  /** «Печать»: какие детали нужны, на каких они пластинах и что осталось. */
  import { untrack } from 'svelte';

  import type { FoundPlate, LabProject, PlanItem, PlanPlate, PrintPlan } from '$lib/api/client';
  import { findPlates } from '$lib/api/client';
  import type { LocaleCode, Spool } from '$lib/api/types';
  import { MATERIAL_TYPES } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  import Icon from './Icon.svelte';
  import LabImage from './LabImage.svelte';
  import { spoolName } from './labels';
  import { errorText } from './model';
  import {
    addPlates,
    materialVerdicts,
    MAX_QTY,
    needed,
    newPlates,
    plateName,
    planSummary,
    printed,
    refreshPlates,
    timeText,
    toBuy,
    weightText,
  } from './plan';

  let {
    projectId,
    folder,
    plan = $bindable(),
    computed,
    spools,
    flush,
  }: {
    projectId: string;
    /** Папка, которую ядро уже знает. */
    folder: string;
    plan: PrintPlan;
    computed: Pick<LabProject, 'progress' | 'materials' | 'missing'>;
    spools: Spool[];
    flush: () => Promise<boolean>;
  } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const progress = $derived(computed.progress);
  const total = $derived(printed(progress));
  const verdicts = $derived(materialVerdicts(computed.materials, progress, locale));
  const itemProgress = $derived(new Map(progress.items.map((item) => [item.id, item])));
  const plateProgress = $derived(new Map(progress.plates.map((plate) => [plate.id, plate])));
  const onPlates = $derived(new Set(plan.plates.flatMap((plate) => plate.items.map((entry) => entry.item))));
  const buyList = $derived(
    computed.missing
      .slice(0, 3)
      .map(toBuy)
      .concat(computed.missing.length > 3 ? t('lab.missing.more', { count: computed.missing.length - 3 }) : [])
      .join(', '),
  );

  let found = $state<FoundPlate[]>([]);
  let searching = $state(false);
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);
  let manual = $state<string | null>(null);
  let confirming = $state<{ name: string; hint: 'lab.print.removeItem' | 'lab.print.removePlate'; remove: () => void } | null>(null);

  // Папку только что указали, пластин ещё нет: предлагаем найденное сами.
  $effect(() => {
    const path = folder;
    untrack(() => {
      found = [];
      if (!path || plan.plates.length > 0) return;
      findPlates(projectId).then(
        (all) => {
          if (path === folder && !searching) found = newPlates(plan, all);
        },
        () => {},
      );
    });
  });

  async function search(): Promise<void> {
    searching = true;
    error = notice = null;
    try {
      if (!(await flush())) throw new Error(t('lab.unsaved'));
      const all = await findPlates(projectId);
      plan = refreshPlates(plan, all);
      found = newPlates(plan, all);
      if (found.length === 0) notice = t(all.length > 0 ? 'lab.print.search.nothingNew' : 'lab.print.search.none');
    } catch (cause) {
      error = errorText(cause);
    } finally {
      searching = false;
    }
  }

  function accept(plates: FoundPlate[]): void {
    plan = addPlates(plan, plates);
    found = [];
  }

  function addManual(event: SubmitEvent): void {
    event.preventDefault();
    const file = manual?.trim();
    if (!file) return;
    const plate: FoundPlate = { file, plate: null, sliced: false, seconds: null, filaments: [] };
    notice = newPlates(plan, [plate]).length === 0 ? t('lab.print.duplicate') : null;
    if (notice) return;
    accept([plate]);
    manual = null;
  }

  function addItem(event: MouseEvent): void {
    plan.items.push({ id: crypto.randomUUID(), name: '', qty: 1, have: 0 });
    const panel = (event.currentTarget as HTMLElement).closest('.lab-panel');
    requestAnimationFrame(() => panel?.querySelector<HTMLElement>('.items > :last-child [data-first]')?.focus());
  }

  function move(index: number, by: number): void {
    const [plate] = plan.plates.splice(index, 1);
    if (plate) plan.plates.splice(index + by, 0, plate);
  }

  function dropItem({ id }: PlanItem): void {
    plan.items = plan.items.filter((item) => item.id !== id);
    for (const plate of plan.plates) plate.items = plate.items.filter((entry) => entry.item !== id);
  }

  function dropPlate({ id }: PlanPlate): void {
    plan.plates = plan.plates.filter((plate) => plate.id !== id);
  }

  /** Учтённые печати жалко потерять от промаха, пустая строка уходит сразу. */
  function removeItem(item: PlanItem): void {
    const remove = () => dropItem(item);
    if ((itemProgress.get(item.id)?.done ?? 0) === 0) remove();
    else confirming = { name: item.name || t('lab.print.item.unnamed'), hint: 'lab.print.removeItem', remove };
  }

  function removePlate(plate: PlanPlate): void {
    const remove = () => dropPlate(plate);
    const { made = 0, running = null } = plateProgress.get(plate.id) ?? {};
    if (made === 0 && running === null) remove();
    else confirming = { name: plateName(plate), hint: 'lab.print.removePlate', remove };
  }

  function rename(plate: PlanPlate, input: HTMLInputElement): void {
    plate.file = input.value.trim() || plate.file;
    input.value = plate.file;
  }

  function setTime(plate: PlanPlate, field: HTMLElement): void {
    const [hours = 0, minutes = 0] = [...field.querySelectorAll('input')].map((input) => Math.max(0, Number(input.value) || 0));
    plate.seconds = Math.round(hours * 3600 + minutes * 60) || null;
  }

  function setGrams(plate: PlanPlate, value: number): void {
    const [before] = plate.filaments;
    const material = before?.material ?? spools.find((spool) => spool.id === plate.spool_id)?.material ?? null;
    plate.filaments = value > 0 ? [{ material, color_hex: before?.color_hex ?? null, grams: value }] : [];
  }

  function setSpool(plate: PlanPlate, id: string): void {
    plate.spool_id = id || null;
    const [filament] = plate.filaments;
    if (filament && plate.filaments.length === 1) filament.material ??= spools.find((spool) => spool.id === id)?.material ?? null;
  }

  function weight(plate: PlanPlate): string {
    if (plate.filaments.length === 0) {
      const mean = plateProgress.get(plate.id)?.grams ?? null;
      return mean === null ? t('lab.print.weight.unknown') : t('lab.print.mean', { value: weightText(mean, locale) });
    }
    return plate.filaments
      .map((filament) => [weightText(filament.grams, locale), filament.material?.toUpperCase()].filter(Boolean).join(' '))
      .join(' + ');
  }

  function time(plate: PlanPlate): string {
    if (plate.seconds) return timeText(plate.seconds);
    const mean = plateProgress.get(plate.id)?.seconds ?? null;
    return mean === null ? t('lab.print.time.unknown') : t('lab.print.mean', { value: timeText(mean) });
  }
</script>

<section class="lab-panel" aria-labelledby="lab-print">
  <div class="lab-panel__head">
    <h2 id="lab-print">{t('lab.print')}</h2>
    <label class="lab-count" title={t('lab.print.sets.hint')}
      >{t('lab.print.sets')}<input class="lab-input" type="number" min="1" max={MAX_QTY} inputmode="numeric" bind:value={plan.sets} /></label
    >
  </div>

  {#if total.need > 0}
    <div class="summary">
      <p><strong>{planSummary(progress)}</strong></p>
      <span
        class="lab-bar"
        role="progressbar"
        aria-label={t('lab.print.progress')}
        aria-valuemin="0"
        aria-valuemax={total.need}
        aria-valuenow={total.done}><i style:--share={total.done / total.need}></i></span
      >
      {#if progress.prints_left > 0}
        {#each verdicts as verdict (verdict.text)}<p class:lab-warn={verdict.warn}>{verdict.text}</p>{/each}
      {/if}
      {#if buyList}<p>{t('lab.missing', { list: buyList })}</p>{/if}
    </div>
  {:else if buyList}
    <p class="lab-hint">{t('lab.missing', { list: buyList })}</p>
  {/if}

  {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
  <p class="lab-hint" role="status">{notice ?? ''}</p>

  {#if found.length > 0}
    <div class="offer">
      <p>{t('lab.print.found', { count: found.length })}</p>
      <p class="lab-hint">{found.slice(0, 5).map(plateName).join(', ')}{found.length > 5 ? '…' : ''}</p>
      <div class="lab-row">
        <Button onclick={() => accept(found)}>{t('lab.print.accept', { count: found.length })}</Button>
        <Button onclick={() => (found = [])}>{t('lab.print.later')}</Button>
      </div>
    </div>
  {:else if plan.items.length === 0 && plan.plates.length === 0}
    <p class="lab-hint">{t(folder ? 'lab.print.empty' : 'lab.print.empty.folder')}</p>
  {/if}

  {#if plan.items.length > 0}
    <h3>{t('lab.print.items')}</h3>
    <div class="items">
      {#each plan.items as item (item.id)}
        {@const state = itemProgress.get(item.id)}
        {@const need = needed(item, plan.sets)}
        {@const done = state?.done ?? 0}
        <div class="item">
          <input
            class="lab-input lab-input--quiet"
            data-first
            bind:value={item.name}
            maxlength="200"
            placeholder={t('lab.print.item.name')}
            aria-label={t('lab.print.item.name')}
          />
          <div class="item__numbers">
            <label class="lab-count"
              >{t(plan.sets > 1 ? 'lab.print.item.perSet' : 'lab.print.item.need')}<input
                class="lab-input"
                type="number"
                min="1"
                max={MAX_QTY}
                inputmode="numeric"
                bind:value={item.qty}
              /></label
            >
            <label class="lab-count" title={t('lab.print.item.have.hint')}
              >{t('lab.print.item.have')}<input class="lab-input" type="number" min="0" max={MAX_QTY} inputmode="numeric" bind:value={item.have} /></label
            >
            <span class="ready" class:done={done >= need}>
              <i aria-hidden="true">✓</i>{t('lab.print.item.done', { done, total: need })}
            </span>
          </div>
          <button type="button" class="lab-icon" aria-label={`${t('lab.remove')}: ${item.name}`} onclick={() => removeItem(item)}
            ><Icon name="close" size={15} /></button
          >
          {#if done < need && !onPlates.has(item.id)}<p class="lab-hint lab-warn">{t('lab.print.item.noPlate')}</p>{/if}
        </div>
      {/each}
    </div>
  {/if}

  {#if plan.plates.length > 0}
    <h3>{t('lab.print.plates')}</h3>
    <div class="plates">
      {#each plan.plates as plate, index (plate.id)}
        {@const state = plateProgress.get(plate.id)}
        {@const [filament] = plate.filaments}
        {@const minutes = Math.round((plate.seconds ?? 0) / 60)}
        {@const free = plan.items.filter((item) => !plate.items.some((entry) => entry.item === item.id))}
        <article class="plate">
          <div class="plate__image">
            <LabImage {projectId} path={folder ? plate.file : ''} plate={plate.plate} seed={plate.file} fit="contain" />
            {#if state && state.running !== null}
              <div class="running">
                {t('lab.print.running', { percent: state.running })}
                <span class="lab-bar" aria-hidden="true"><i style:--share={state.running / 100}></i></span>
              </div>
            {/if}
          </div>
          <div class="plate__name">
            <input
              class="lab-input lab-input--quiet"
              value={plate.file}
              title={plate.file}
              maxlength="500"
              aria-label={t('lab.print.file')}
              onchange={(event) => rename(plate, event.currentTarget)}
            />
            <label class="lab-count"
              >{t('lab.print.plate')}<input class="lab-input" type="number" min="1" max={MAX_QTY} inputmode="numeric" bind:value={plate.plate} /></label
            >
          </div>
          <div class="contents">
            {#each plan.items as item (item.id)}
              {@const entry = plate.items.find((candidate) => candidate.item === item.id)}
              {#if entry}
                <div class="content">
                  <span>{item.name || t('lab.print.item.unnamed')}</span>
                  <label class="lab-count"
                    >×<input
                      class="lab-input"
                      type="number"
                      min="1"
                      max={MAX_QTY}
                      inputmode="numeric"
                      bind:value={entry.qty}
                      aria-label={`${t('lab.print.perPrint')}: ${item.name}`}
                    /></label
                  >
                  <button
                    type="button"
                    class="lab-icon"
                    aria-label={`${t('lab.print.takeOff')}: ${item.name}`}
                    onclick={() => (plate.items = plate.items.filter((other) => other.item !== item.id))}><Icon name="close" size={15} /></button
                  >
                </div>
              {/if}
            {/each}
            {#if plate.items.length === 0}<p class="lab-hint lab-warn">{t('lab.print.contents.empty')}</p>{/if}
            {#if free.length > 0}
              <select
                class="lab-input lab-input--quiet"
                aria-label={t('lab.print.putOn')}
                onchange={(event) => {
                  if (event.currentTarget.value) plate.items.push({ item: event.currentTarget.value, qty: 1 });
                  event.currentTarget.value = '';
                }}
              >
                <option value="">{t('lab.print.putOn')}</option>
                {#each free as item (item.id)}<option value={item.id}>{item.name || t('lab.print.item.unnamed')}</option>{/each}
              </select>
            {/if}
          </div>
          <p class="counts">{t('lab.print.counts', { made: state?.made ?? 0, left: state?.left ?? 0 })}</p>
          <details>
            <summary>{weight(plate)} · {time(plate)}</summary>
            <div class="facts">
              <fieldset onchange={(event) => setTime(plate, event.currentTarget)}>
                <legend>{t('lab.print.time')}</legend>
                <label class="lab-count"
                  ><input class="lab-input" type="number" min="0" inputmode="numeric" value={plate.seconds ? Math.floor(minutes / 60) : ''} />{t(
                    'unit.hour',
                  )}</label
                >
                <label class="lab-count"
                  ><input
                    class="lab-input"
                    type="number"
                    min="0"
                    inputmode="numeric"
                    value={plate.seconds ? minutes % 60 : ''}
                  />{t('unit.minute')}</label
                >
              </fieldset>
              {#if plate.filaments.length < 2}
                <fieldset>
                  <legend>{t('lab.print.weight')}</legend>
                  <label class="lab-count"
                    ><input
                      class="lab-input"
                      type="number"
                      min="0"
                      step="any"
                      inputmode="decimal"
                      value={filament?.grams ?? ''}
                      onchange={(event) => setGrams(plate, event.currentTarget.valueAsNumber)}
                    />{t('unit.grams')}</label
                  >
                  {#if filament}
                    {@const known = MATERIAL_TYPES.find((material) => material === filament.material?.toLowerCase())}
                    <select
                      class="lab-input"
                      value={known ?? filament.material ?? ''}
                      aria-label={t('lab.print.material')}
                      onchange={(event) => (filament.material = event.currentTarget.value || null)}
                    >
                      <option value="">{t('lab.print.material')}</option>
                      {#if filament.material && !known}<option value={filament.material}>{filament.material}</option>{/if}
                      {#each MATERIAL_TYPES as material (material)}<option value={material}>{materialLabel(material)}</option>{/each}
                    </select>
                  {/if}
                </fieldset>
              {/if}
              <label class="lab-field"
                >{t('lab.print.spool')}
                <select class="lab-input" value={plate.spool_id ?? ''} onchange={(event) => setSpool(plate, event.currentTarget.value)}>
                  <option value="">{t('lab.print.spool.auto')}</option>
                  {#each spools as spool (spool.id)}<option value={spool.id}>{spoolName(spool)}</option>{/each}
                </select>
                <span class="lab-hint">{t('lab.print.spool.hint')}</span>
              </label>
            </div>
          </details>
          <div class="plate__tools">
            <button type="button" class="lab-icon" disabled={index === 0} aria-label={`${t('lab.step.up')}: ${plateName(plate)}`} onclick={() => move(index, -1)}
              ><Icon name="up" /></button
            >
            <button
              type="button"
              class="lab-icon"
              disabled={index === plan.plates.length - 1}
              aria-label={`${t('lab.step.down')}: ${plateName(plate)}`}
              onclick={() => move(index, 1)}><Icon name="down" /></button
            >
            <button type="button" class="lab-icon" aria-label={`${t('lab.remove')}: ${plateName(plate)}`} onclick={() => removePlate(plate)}
              ><Icon name="close" size={15} /></button
            >
          </div>
        </article>
      {/each}
    </div>
  {/if}

  {#if manual !== null}
    <form class="lab-row manual" onsubmit={addManual}>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="lab-input"
        bind:value={manual}
        maxlength="500"
        required
        autofocus
        placeholder={t('lab.print.manual.placeholder')}
        aria-label={t('lab.print.file')}
      />
      <Button type="submit">{t('lab.print.manual.add')}</Button>
      <Button onclick={() => (manual = null)}>{t('lab.cancel')}</Button>
    </form>
  {/if}
  <div class="lab-row">
    <Button disabled={!folder || searching} title={folder ? undefined : t('lab.print.empty.folder')} onclick={() => void search()}>
      {t(searching ? 'lab.print.searching' : 'lab.print.search')}
    </Button>
    {#if manual === null}<Button onclick={() => (manual = '')}>{t('lab.print.manual')}</Button>{/if}
    <Button onclick={addItem}>{t('lab.print.item.add')}</Button>
  </div>
</section>

{#if confirming}
  <ConfirmDialog
    title={t('lab.removeTitle', { name: confirming.name })}
    message={t(confirming.hint)}
    confirmLabel={t('lab.remove')}
    onconfirm={() => {
      confirming?.remove();
      confirming = null;
    }}
    oncancel={() => (confirming = null)}
  />
{/if}

<style>
  .summary {
    display: grid;
    gap: 8px;
    margin-bottom: var(--pp-space-4);
    font-size: 14px;
  }

  .summary strong {
    font-size: 16px;
    font-weight: 600;
    text-wrap: pretty;
  }

  .lab-panel > .lab-hint:not(:empty) {
    margin-bottom: var(--pp-space-4);
  }

  .offer {
    display: grid;
    gap: 8px;
    margin-bottom: var(--pp-space-4);
    padding: var(--pp-space-4);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius);
    font-size: 15px;
    overflow-wrap: anywhere;
  }

  h3 {
    margin: var(--pp-space-4) 0 6px;
    color: var(--pp-ink-muted);
    font-size: 13px;
    font-weight: 500;
  }

  .items {
    display: grid;
  }

  .item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 4px 12px;
    padding: 6px 0;
    border-top: 1px solid var(--pp-line);
  }

  .item > .lab-hint {
    grid-column: 1 / -1;
    padding-left: 10px;
  }

  .item__numbers {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
  }

  .ready {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 104px;
    font-size: 14px;
    font-variant-numeric: tabular-nums;
  }

  /* Готовая деталь отмечается коротким движением в характере темы. */
  .ready i {
    color: var(--pp-success);
    font-style: normal;
    font-weight: 700;
    opacity: 0;
    transform: scale(0.4);
    transition:
      opacity 320ms var(--pp-ease),
      transform 320ms var(--pp-ease);
  }

  .ready.done i {
    opacity: 1;
    transform: none;
  }

  .plates {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 290px), 1fr));
    gap: var(--pp-space-4);
    margin-bottom: var(--pp-space-4);
  }

  .plate {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    padding-bottom: 8px;
    overflow: hidden;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    /* Далёкие карточки не рисуются, пока до них не докрутили. */
    content-visibility: auto;
    contain-intrinsic-size: auto 420px;
  }

  .plate > :not(.plate__image) {
    margin-inline: 10px;
  }

  .plate__image {
    position: relative;
    height: 160px;
    border-bottom: 1px solid var(--pp-line);
    background: var(--pp-surface-2);
  }

  .running {
    position: absolute;
    inset: auto 0 0;
    display: grid;
    gap: 6px;
    padding: 8px 12px 10px;
    background: var(--pp-surface-opaque, var(--pp-surface));
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .plate__name {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px;
  }

  .plate__name > .lab-input {
    padding-inline: 4px;
    font-weight: 600;
    text-overflow: ellipsis;
  }

  .plate__name .lab-count .lab-input {
    width: 56px;
  }

  .contents {
    display: grid;
    gap: 4px;
  }

  .content {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 6px;
    font-size: 14px;
  }

  .content > span {
    padding-left: 4px;
    overflow-wrap: anywhere;
  }

  .contents select {
    padding-inline: 0;
    color: var(--pp-ink-soft);
  }

  .contents > .lab-hint,
  .counts {
    padding-left: 4px;
  }

  .counts {
    margin-top: auto;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  summary {
    display: flex;
    align-items: center;
    padding: 4px;
    color: var(--pp-ink-soft);
    font-size: 13px;
    text-decoration: underline dotted;
    text-underline-offset: 4px;
    cursor: pointer;
  }

  summary:hover {
    color: var(--pp-ink);
  }

  .facts {
    display: grid;
    gap: var(--pp-space-3);
    padding: 8px 4px;
  }

  fieldset {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0 0 6px;
    color: var(--pp-ink-soft);
    font-size: 13px;
  }

  fieldset select {
    flex: 1 1 110px;
    width: auto;
  }

  .plate__tools {
    display: flex;
    justify-content: flex-end;
  }

  .manual {
    margin-bottom: var(--pp-space-3);
  }

  .manual > .lab-input {
    flex-basis: 220px;
  }

  @media (max-width: 760px) {
    .item {
      grid-template-columns: minmax(0, 1fr) auto;
    }

    .item__numbers {
      grid-row: 2;
      grid-column: 1 / -1;
      padding-left: 10px;
    }
  }
</style>
