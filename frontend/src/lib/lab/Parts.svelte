<script lang="ts">
  /** Детали проекта карточками: что напечатано, что осталось и из какого файла. */
  import { onDestroy } from 'svelte';

  import type { FoundPlate, HiddenFile, LabProject, PlanItem, PrintPlan } from '$lib/api/client';
  import type { LocaleCode, Spool } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  import AddParts from './AddParts.svelte';
  import Icon from './Icon.svelte';
  import LabImage from './LabImage.svelte';
  import PartDialog from './PartDialog.svelte';
  import {
    addModels,
    addPlates,
    dropItem,
    isHidden,
    itemFile,
    itemImage,
    materialVerdicts,
    MAX_QTY,
    needed,
    newModels,
    newPlates,
    platesOf,
  } from './plan';

  let {
    projectId,
    folder,
    plan = $bindable(),
    hidden = $bindable(),
    adding = $bindable(),
    computed,
    spools,
    found,
    files,
    onfolder,
  }: {
    projectId: string;
    folder: string;
    plan: PrintPlan;
    hidden: HiddenFile[];
    /** Открыто окно «Добавить детали». */
    adding: boolean;
    computed: Pick<LabProject, 'progress' | 'materials'>;
    spools: Spool[];
    found: FoundPlate[];
    files: string[];
    onfolder?: (folder: string) => void;
  } = $props();

  type Filter = 'all' | 'left' | 'sliced' | 'project' | 'model';

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const progress = $derived(computed.progress);
  const itemProgress = $derived(new Map(progress.items.map((item) => [item.id, item])));
  const running = $derived(new Map(progress.plates.filter((plate) => plate.running !== null).map((plate) => [plate.id, plate.running ?? 0])));
  const warnings = $derived(progress.prints_left > 0 ? materialVerdicts(computed.materials, progress, locale) : []);
  const fresh = $derived(newPlates(plan, found, hidden));
  const freshCount = $derived(fresh.length + newModels(plan, files, found, hidden).filter((model) => !model.printable).length);

  const doneOf = (item: PlanItem) => itemProgress.get(item.id)?.done ?? item.have;
  const isLeft = (item: PlanItem) => doneOf(item) < needed(item, plan.sets);
  const fits = (item: PlanItem, by: Filter) => by === 'all' || (by === 'left' ? isLeft(item) : itemFile(plan, item) === by);

  let filter = $state<Filter>('all');
  const filters = $derived(
    (['all', 'left', 'sliced', 'project', 'model'] as const)
      .map((id) => ({ id, count: plan.items.filter((item) => fits(item, id)).length }))
      .filter(({ id, count }) => id === 'all' || (count > 0 && count < plan.items.length)),
  );
  const active = $derived(filters.some(({ id }) => id === filter) ? filter : 'all');
  const shown = $derived(plan.items.filter((item) => fits(item, active)));
  /** Проект начали до программы: ни одной печати из истории и ничего не отмечено. */
  const untouched = $derived(plan.items.length > 0 && plan.items.every((item) => doneOf(item) === 0 && item.have === 0));

  let editing = $state<string | null>(null);
  let removing = $state<PlanItem | null>(null);
  let dropped = $state.raw<{ name: string; plan: PrintPlan; hidden: HiddenFile[] } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(timer));

  const nameOf = (item: PlanItem) => item.name || t('lab.print.item.unnamed');

  /** «+» отмечает деталь напечатанной вне истории. */
  function count(item: PlanItem, by: number): void {
    item.have = Math.min(MAX_QTY, Math.max(0, item.have + by));
  }

  /** Недостающее считается напечатанным раньше; печати из истории остаются. */
  function finish(items: PlanItem[]): void {
    for (const item of items) {
      const made = doneOf(item) - item.have;
      item.have = Math.min(MAX_QTY, Math.max(item.have, needed(item, plan.sets) - Math.max(0, made)));
    }
  }

  function add(plates: FoundPlate[], models: string[]): void {
    const picked = [...plates, ...models.map((file) => ({ file, plate: null }))];
    hidden = hidden.filter((entry) => !isHidden(picked, entry));
    plan = addPlates(addModels(plan, models), plates);
    adding = false;
  }

  function blank(): void {
    const id = crypto.randomUUID();
    plan.items.push({ id, name: '', qty: 1, have: 0 });
    adding = false;
    editing = id;
  }

  function ask(item: PlanItem): void {
    // Печати из истории жалко отвязать промахом, остальное вернёт «Вернуть».
    if (doneOf(item) > item.have) removing = item;
    else remove(item);
  }

  function remove(item: PlanItem): void {
    const before = { name: nameOf(item), plan: $state.snapshot(plan), hidden: $state.snapshot(hidden) };
    const next = dropItem(plan, item.id);
    plan = next.plan;
    hidden = [...hidden, ...next.hidden.filter((file) => !isHidden(hidden, file))];
    removing = null;
    editing = null;
    dropped = before;
    clearTimeout(timer);
    timer = setTimeout(() => (dropped = null), 12_000);
  }

  function undo(): void {
    if (!dropped) return;
    // За эти секунды могли поправить другую деталь: возвращаем только убранную.
    const { plan: old, hidden: oldHidden } = dropped;
    const items = old.items.filter((item) => !plan.items.some((kept) => kept.id === item.id));
    const gone = new Set(items.map((item) => item.id));
    const plates = plan.plates.map((plate) => {
      const lost = old.plates.find((other) => other.id === plate.id)?.items.filter((entry) => gone.has(entry.item)) ?? [];
      return { ...plate, items: [...plate.items, ...lost] };
    });
    plan = {
      ...plan,
      items: [...plan.items, ...items],
      plates: [
        ...plates,
        ...old.plates.filter((plate) => !plates.some((kept) => kept.id === plate.id) && plate.items.some((entry) => gone.has(entry.item))),
      ],
    };
    hidden = hidden.filter((file) => isHidden(oldHidden, file));
    dropped = null;
  }
</script>

<section class="parts" aria-label={t('lab.tab.parts')}>
  {#if plan.items.length > 0}
  <div class="bar">
    {#if filters.length > 1}
      <div class="lab-tabs filters" role="radiogroup" aria-label={t('lab.filter')}>
        {#each filters as { id, count: size } (id)}
          <button type="button" role="radio" aria-checked={active === id} onclick={() => (filter = id)}>{t(`lab.filter.${id}`)} <small>{size}</small></button>
        {/each}
      </div>
    {/if}
    <span class="gap"></span>
      <label class="lab-count" title={t('lab.print.sets.hint')}
        >{t('lab.print.sets')}<input class="lab-input" type="number" min="1" max={MAX_QTY} inputmode="numeric" bind:value={plan.sets} /></label
      >
      <Button variant="solid" onclick={() => (adding = true)}>{t('lab.add.parts')}{freshCount > 0 ? ` · ${freshCount}` : ''}</Button>
  </div>
  {/if}

  {#if warnings.length > 0}
    <ul class="warnings">
      {#each warnings as warning (warning.text)}<li class:lab-warn={warning.warn}>{warning.text}</li>{/each}
    </ul>
  {/if}

  {#if untouched}
    <div class="note">
      <p><strong>{t('lab.before')}</strong> {t('lab.before.hint')}</p>
      <Button onclick={() => finish(plan.items)}>{t('lab.before.all')}</Button>
    </div>
  {/if}

  {#if plan.items.length === 0}
    <div class="lab-panel empty">
      <Icon name="model" size={44} />
      <h2>{t('lab.parts.start')}</h2>
      <p>{t(freshCount > 0 ? 'lab.parts.start.found' : 'lab.parts.start.hint', { count: freshCount })}</p>
      <Button variant="solid" onclick={() => (adding = true)}>{t('lab.add.parts')}</Button>
    </div>
  {/if}

  <div class="cards">
    {#each shown as item (item.id)}
      {@const need = needed(item, plan.sets)}
      {@const done = doneOf(item)}
      {@const kind = itemFile(plan, item)}
      {@const image = itemImage(plan, item)}
      {@const percent = platesOf(plan, item.id).map((plate) => running.get(plate.id)).find((value) => value !== undefined)}
      <article class="card" class:done={done >= need}>
        <button type="button" class="open" aria-label={`${t('lab.part.open')}: ${nameOf(item)}`} onclick={() => (editing = item.id)}>
          <LabImage {projectId} path={folder ? image.path : ''} plate={image.plate} seed={item.name || item.id} fit="contain" />
          <span class="kind" data-kind={kind}>{t(`lab.kind.${kind}`)}</span>
          {#if done >= need}<span class="tick" aria-hidden="true">✓</span>{/if}
          {#if percent !== undefined}<span class="running">{t('lab.print.running', { percent })}</span>{/if}
        </button>
        <div class="text">
          <h3>{nameOf(item)}</h3>
          <button type="button" class="lab-icon" aria-label={`${t('lab.part.remove')}: ${nameOf(item)}`} title={t('lab.part.remove')} onclick={() => ask(item)}
            ><Icon name="close" size={15} /></button
          >
        </div>
        <div class="count">
          <p><strong>{done}</strong> {t('lab.of', { total: need })}</p>
          <div class="stepper">
            <button type="button" disabled={item.have === 0} aria-label={`${t('lab.part.less')}: ${nameOf(item)}`} onclick={() => count(item, -1)}>−</button>
            <button type="button" aria-label={`${t('lab.part.more')}: ${nameOf(item)}`} title={t('lab.part.more')} onclick={() => count(item, 1)}>+</button>
          </div>
        </div>
        <span class="lab-bar" role="progressbar" aria-label={nameOf(item)} aria-valuemin="0" aria-valuemax={need} aria-valuenow={Math.min(done, need)}
          ><i style:--share={Math.min(1, done / need)}></i></span
        >
        <div class="foot">
          <span class="lab-hint">{item.have > 0 ? t('lab.part.before.count', { count: item.have }) : t('lab.part.left', { count: Math.max(0, need - done) })}</span>
          {#if done < need}<button type="button" class="lab-link" onclick={() => finish([item])}>{t('lab.part.all')}</button>{/if}
        </div>
      </article>
    {/each}
  </div>
</section>

{#if dropped}
  <div class="toast" role="status">
    <span>{t('lab.part.dropped', { name: dropped.name })}</span>
    <Button onclick={undo}>{t('lab.pick.restore')}</Button>
  </div>
{/if}

{#if adding}
  <AddParts
    {projectId}
    {folder}
    {plan}
    {found}
    {files}
    {hidden}
    {onfolder}
    onadd={add}
    onblank={blank}
    onrestore={(file) => (hidden = hidden.filter((entry) => !isHidden([file], entry)))}
    onclose={() => (adding = false)}
  />
{/if}

{#if editing}
  {@const item = plan.items.find((candidate) => candidate.id === editing)}
  <PartDialog
    {projectId}
    id={editing}
    bind:plan
    {progress}
    {spools}
    found={fresh}
    {files}
    onremove={() => item && ask(item)}
    onclose={() => (editing = null)}
  />
{/if}

{#if removing}
  {@const item = removing}
  <ConfirmDialog
    title={t('lab.removeTitle', { name: nameOf(item) })}
    message={t('lab.print.removeItem')}
    confirmLabel={t('lab.remove')}
    onconfirm={() => remove(item)}
    oncancel={() => (removing = null)}
  />
{/if}

<style>
  .parts {
    display: grid;
    gap: var(--pp-space-4);
  }

  .bar {
    padding: 10px 14px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--pp-space-3) var(--pp-space-4);
  }

  .bar small {
    opacity: 0.65;
    font-variant-numeric: tabular-nums;
  }

  /* Отборы на узком экране листаются, а не растягивают страницу. */
  .filters {
    flex-wrap: nowrap;
    max-width: 100%;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .filters button {
    flex: none;
    white-space: nowrap;
  }

  .gap {
    flex: 1;
  }

  .warnings {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 12px 18px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface);
    color: var(--pp-ink-soft);
    font-size: 14px;
    list-style: none;
  }

  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--pp-space-3) var(--pp-space-5);
    padding: var(--pp-space-4) var(--pp-space-5);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-accent-soft);
    font-size: 14px;
  }

  .note p {
    flex: 1 1 320px;
    text-wrap: pretty;
  }

  .empty {
    display: grid;
    justify-items: center;
    gap: var(--pp-space-3);
    padding-block: clamp(40px, 8vh, 90px);
    text-align: center;
  }

  .empty p {
    max-width: 52ch;
    margin-bottom: var(--pp-space-2);
    color: var(--pp-ink-soft);
    text-wrap: balance;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 250px), 1fr));
    gap: var(--pp-space-4);
  }

  .card {
    display: grid;
    grid-template-rows: auto 1fr;
    gap: 10px;
    min-width: 0;
    padding: 0 16px 14px;
    overflow: hidden;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface);
    transition:
      border-color 200ms var(--pp-ease),
      box-shadow 200ms var(--pp-ease);
    /* Далёкие карточки не рисуются, пока до них не докрутили. */
    content-visibility: auto;
    contain-intrinsic-size: auto 340px;
  }

  .card:hover {
    border-color: var(--pp-line-strong);
    box-shadow: var(--pp-shadow-hover);
  }

  .open {
    position: relative;
    display: block;
    height: 190px;
    margin: 0 -16px;
    overflow: hidden;
    background: radial-gradient(65% 75% at 50% 46%, var(--pp-surface-opaque, var(--pp-surface)), var(--pp-surface-2));
  }

  .open > :global(img) {
    padding: 14px;
    transition: transform 420ms var(--pp-ease);
  }

  .open:hover > :global(img) {
    transform: scale(1.045);
  }

  .open:focus-visible {
    outline: 2px solid var(--pp-accent);
    outline-offset: -3px;
  }

  .kind,
  .running {
    position: absolute;
    padding: 3px 9px;
    border-radius: 99px;
    background: var(--pp-surface-opaque, var(--pp-surface));
    font-size: 12px;
  }

  .kind {
    top: 12px;
    left: 12px;
    border: 1px solid var(--pp-line);
    color: var(--pp-ink-soft);
  }

  .kind[data-kind='sliced'] {
    border-color: var(--pp-accent);
    color: var(--pp-ink);
  }

  .running {
    bottom: 12px;
    left: 12px;
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .tick {
    position: absolute;
    top: 12px;
    right: 12px;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
    font-size: 14px;
    animation: tick 320ms var(--pp-ease);
  }

  @keyframes tick {
    from {
      opacity: 0;
      transform: scale(0.4);
    }
  }

  .text {
    display: flex;
    align-items: flex-start;
    gap: 6px;
  }

  h3 {
    flex: 1;
    min-width: 0;
    padding-top: 4px;
    font-size: 16px;
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  .count,
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .count p {
    color: var(--pp-ink-soft);
    font-size: 14px;
    font-variant-numeric: tabular-nums;
  }

  .count strong {
    color: var(--pp-ink);
    font-size: 28px;
    font-weight: 600;
    line-height: 1;
  }

  .foot {
    min-height: 24px;
  }

  .stepper {
    display: flex;
    overflow: hidden;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
  }

  .stepper button {
    width: 40px;
    height: 36px;
    font-size: 18px;
    transition: background-color 140ms var(--pp-ease);
  }

  .stepper button + button {
    border-left: 1px solid var(--pp-line-strong);
  }

  .stepper button:hover:not(:disabled) {
    background: var(--pp-surface-2);
  }

  .stepper button:disabled {
    opacity: 0.35;
  }

  .toast {
    position: sticky;
    bottom: var(--pp-space-4);
    z-index: 15;
    display: flex;
    align-items: center;
    justify-self: center;
    align-self: center;
    gap: var(--pp-space-4);
    max-width: 100%;
    padding: 10px 12px 10px 18px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface-opaque, var(--pp-surface));
    box-shadow: var(--pp-shadow-hover);
    font-size: 14px;
    overflow-wrap: anywhere;
  }
</style>
