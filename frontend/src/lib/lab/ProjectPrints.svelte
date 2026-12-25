<script lang="ts">
  /** Печати проекта: что привязано, сколько вышло годных, поиск прошлых. */
  import type { ItemCount, LinkedPrint, PrintPlan, ProjectPrints } from '$lib/api/client';
  import { getProjectPrints, setPrint } from '$lib/api/client';
  import { errorMessage, isApiError } from '$lib/api/errors';
  import type { LocaleCode } from '$lib/api/types';
  import { formatDate } from '$lib/format';
  import Result from '$lib/history/Result.svelte';
  import { t } from '$lib/i18n';
  import { revision } from '$lib/stores/changes.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';

  import GoodCount from './GoodCount.svelte';
  import { errorText } from './model';
  import { countOf, goodItems, plateName } from './plan';

  let {
    projectId,
    plan,
    flush,
    oncounted,
  }: {
    projectId: string;
    plan: PrintPlan;
    /** Записывает правки проекта: ядро должно знать пластину, к которой привязывают. */
    flush: () => Promise<boolean>;
    /** Детали привязанных печатей уже стояли в «напечатано раньше». */
    oncounted: (made: ItemCount[]) => void;
  } = $props();

  const STEP = 20;
  const locale = $derived(settingsState.values.locale as LocaleCode);

  let prints = $state<ProjectPrints | null>(null);
  let shown = $state(STEP);
  let foundShown = $state(STEP);
  let searching = $state(false);
  let editing = $state<string | null>(null);
  /** Отметки живут отдельно от списка: его обновление их не снимает. */
  let marked = $state<Record<string, boolean>>({});
  let chosen = $state<Record<string, string>>({});
  let busy = $state(false);
  let included = $state(true);
  let error = $state<string | null>(null);
  let loadError = $state<string | null>(null);

  const linked = $derived(prints?.linked ?? []);
  const found = $derived(prints?.found ?? []);
  const only = $derived(plan.plates.length === 1 ? plan.plates[0]?.id : undefined);
  const names = $derived(new Map(plan.items.map((item) => [item.id, item.name])));
  const ready = $derived(found.filter((entry) => marked[entry.job.id] && plateOf(entry)));

  function plateOf({ job, plate_id }: ProjectPrints['found'][number]): string {
    return chosen[job.id] ?? plate_id ?? only ?? '';
  }

  const itemName = (item: string) => names.get(item) || t('lab.print.item.unnamed');

  let request = 0;

  async function load(): Promise<void> {
    const mine = ++request;
    try {
      const next = await getProjectPrints(projectId);
      if (mine !== request) return;
      prints = next;
      loadError = null;
    } catch (cause) {
      if (mine === request) loadError = errorText(cause);
    }
  }

  $effect(() => {
    void [revision('lab'), revision('history')];
    void load();
  });

  async function run(work: () => Promise<void>): Promise<void> {
    if (busy) return;
    busy = true;
    error = null;
    try {
      if (await flush()) await work();
      else error = t('lab.unsaved');
    } catch (cause) {
      error = isApiError(cause) && cause.code === 'conflict' ? errorMessage(cause) : errorText(cause);
    }
    await load();
    busy = false;
  }

  const change = ({ job, link }: LinkedPrint, patch: Partial<Parameters<typeof setPrint>[1]>) =>
    run(async () => {
      await setPrint(job.id, { project_id: projectId, plate_id: link.plate_id, good: null, ...patch }, link.updated_at);
      editing = null;
    });

  /** Среди отмеченных есть детали, которые уже посчитаны руками. */
  const twice = $derived(
    ready.some((entry) =>
      plan.plates
        .find((plate) => plate.id === plateOf(entry))
        ?.items.some(({ item }) => (plan.items.find((known) => known.id === item)?.have ?? 0) > 0),
    ),
  );

  /** Что вычли при привязке: отвязали здесь же — вернём. shortcut: до ухода со страницы, дольше — хранить в связи. */
  const taken = new Map<string, ItemCount[]>();

  const unlink = (print: LinkedPrint) =>
    run(async () => {
      await setPrint(print.job.id, { project_id: null, plate_id: null, good: null }, print.link.updated_at);
      oncounted((taken.get(print.job.id) ?? []).map(({ item, qty }) => ({ item, qty: -qty })));
      taken.delete(print.job.id);
    });

  const linkMarked = () =>
    run(async () => {
      const subtract = twice && included;
      for (const entry of ready) {
        await setPrint(
          entry.job.id,
          { project_id: projectId, plate_id: plateOf(entry), good: null },
          entry.updated_at ?? undefined,
        );
        delete marked[entry.job.id];
        const plate = plan.plates.find((known) => known.id === plateOf(entry));
        if (subtract && plate && entry.job.result === 'finished') {
          const made = plate.items.map(({ item, qty }) => ({
            item,
            qty: Math.min(qty, plan.items.find((known) => known.id === item)?.have ?? 0),
          }));
          taken.set(entry.job.id, made);
          oncounted(made);
        }
      }
    });

  function details(print: LinkedPrint): string {
    const { job, link } = print;
    return [
      formatDate(job.started_at, locale),
      job.printer_name,
      job.result !== 'running' &&
        link.contents.length > 0 &&
        t('lab.print.good', { good: countOf(goodItems(print)), total: countOf(link.contents) }),
      link.auto && t('lab.print.auto'),
    ]
      .filter(Boolean)
      .join(' · ');
  }
</script>

<section class="lab-panel" aria-labelledby="lab-prints">
  <div class="lab-panel__head">
    <h2 id="lab-prints">{t('lab.prints')}</h2>
    {#if linked.length > 0}<span class="lab-hint">{linked.length}</span>{/if}
  </div>
  {#if error ?? loadError}<p class="lab-error" role="alert">{error ?? loadError}</p>{/if}
  {#if prints && linked.length === 0}<p class="lab-hint">{t('lab.prints.empty')}</p>{/if}
  <ul>
    {#each linked.slice(0, shown) as print (print.job.id)}
      <li>
        <div class="title"><strong>{print.job.name ?? t('history.unnamed')}</strong><Result job={print.job} /></div>
        <span class="lab-hint">{details(print)}</span>
        {#if editing === print.job.id}
          <GoodCount
            contents={print.link.contents}
            good={goodItems(print)}
            name={itemName}
            {busy}
            onsave={(good) => void change(print, { good })}
            oncancel={() => (editing = null)}
          />
        {:else}
          <div class="lab-row">
            <select
              class="lab-input"
              value={print.link.plate_id ?? ''}
              disabled={busy}
              aria-label={`${t('lab.print.move')}: ${print.job.name ?? ''}`}
              onchange={(event) => {
                const plate_id = event.currentTarget.value;
                // Пока ядро не ответило, пластина прежняя.
                event.currentTarget.value = print.link.plate_id ?? '';
                if (plate_id) void change(print, { plate_id });
              }}
            >
              {#if !plan.plates.some((plate) => plate.id === print.link.plate_id)}
                <option value={print.link.plate_id ?? ''}>{t('lab.print.noPlate')}</option>
              {/if}
              {#each plan.plates as plate (plate.id)}<option value={plate.id}>{plateName(plate)}</option>{/each}
            </select>
            {#if print.job.result !== 'running' && print.link.contents.length > 0}
              <Button disabled={busy} onclick={() => (editing = print.job.id)}>{t('lab.print.correct')}</Button>
            {/if}
            <Button disabled={busy} onclick={() => void unlink(print)}>{t('lab.print.nobody')}</Button>
          </div>
        {/if}
      </li>
    {/each}
  </ul>
  {#if linked.length > shown}
    <Button onclick={() => (shown += STEP)}>{t('lab.more', { count: linked.length - shown })}</Button>
  {/if}

  {#if !searching}
    <Button onclick={() => (searching = true)}>{t('lab.prints.find')}</Button>
  {:else}
    <div class="lab-panel__head found">
      <h3>{t('lab.prints.found')}</h3>
      <button type="button" class="lab-link" onclick={() => (searching = false)}>{t('lab.close')}</button>
    </div>
    {#if plan.plates.length === 0}
      <p class="lab-hint">{t('lab.prints.needPlate')}</p>
    {:else if prints && found.length === 0}
      <p class="lab-hint">{t('lab.prints.none')}</p>
    {:else}
      <p class="lab-hint">{t('lab.prints.found.hint')}</p>
      <ul>
        {#each found.slice(0, foundShown) as entry (entry.job.id)}
          <li>
            <label class="lab-check">
              <input type="checkbox" checked={marked[entry.job.id] ?? false} onchange={(event) => (marked[entry.job.id] = event.currentTarget.checked)} />
              <span>
                {entry.job.name ?? t('history.unnamed')}
                <span class="lab-hint">
                  {formatDate(entry.job.started_at, locale)} · {t(`history.result.${entry.job.result}`)}{entry.plate_id ? ` · ${t('lab.prints.similar')}` : ''}
                </span>
              </span>
            </label>
            {#if marked[entry.job.id]}
              <select
                class="lab-input"
                value={plateOf(entry)}
                aria-label={`${t('lab.print.plate')}: ${entry.job.name ?? ''}`}
                onchange={(event) => (chosen[entry.job.id] = event.currentTarget.value)}
              >
                <option value="">{t('lab.print.pickPlate')}</option>
                {#each plan.plates as plate (plate.id)}<option value={plate.id}>{plateName(plate)}</option>{/each}
              </select>
            {/if}
          </li>
        {/each}
      </ul>
      {#if twice}
        <label class="lab-check twice"><input type="checkbox" bind:checked={included} /><span>{t('lab.prints.counted')}</span></label>
      {/if}
      <div class="lab-row">
        <Button disabled={busy || ready.length === 0} onclick={() => void linkMarked()}>{t('lab.prints.link', { count: ready.length })}</Button>
        {#if found.length > foundShown}
          <Button onclick={() => (foundShown += STEP)}>{t('lab.more', { count: found.length - foundShown })}</Button>
        {/if}
      </div>
    {/if}
  {/if}
</section>

<style>
  ul {
    display: grid;
    margin: 0 0 var(--pp-space-4);
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    gap: 8px;
    padding: var(--pp-space-3) 0;
    border-top: 1px solid var(--pp-line);
  }

  .lab-panel > .lab-hint {
    margin-bottom: var(--pp-space-4);
  }

  .title {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
    font-size: 14px;
  }

  strong {
    min-width: 0;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  /* Рядом с кнопками имя пластины сжималось до двух букв. */
  .lab-row select {
    flex: 1 1 100%;
    min-width: 0;
  }

  .twice {
    margin-bottom: var(--pp-space-3);
  }

  .found {
    margin: var(--pp-space-4) 0 8px;
  }

  h3 {
    font-size: 15px;
    font-weight: 600;
  }

  .lab-check .lab-hint {
    display: block;
  }
</style>
