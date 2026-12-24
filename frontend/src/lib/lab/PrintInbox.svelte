<script lang="ts">
  /** Вопросы по печатям: чья она и всё ли вышло годным. Можно не отвечать. */
  import type { ItemCount, LabProject, LinkedPrint, PrintInbox, PrintJob } from '$lib/api/client';
  import { getPrintInbox, setPrint } from '$lib/api/client';
  import { errorMessage, isApiError } from '$lib/api/errors';
  import type { LocaleCode } from '$lib/api/types';
  import { formatDateTime } from '$lib/format';
  import { t } from '$lib/i18n';
  import { revision } from '$lib/stores/changes.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';

  import GoodCount from './GoodCount.svelte';
  import { errorText } from './model';
  import { goodItems, plateName } from './plan';

  let {
    projects,
    projectId,
  }: {
    /** Проекты, из которых берутся названия деталей. */
    projects: LabProject[];
    /** Только вопросы этого проекта. */
    projectId?: string;
  } = $props();

  const STEP = 3;
  const locale = $derived(settingsState.values.locale as LocaleCode);

  let inbox = $state<PrintInbox | null>(null);
  let shown = $state(STEP);
  let correcting = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const ask = $derived(
    (inbox?.ask ?? []).filter(({ options }) => !projectId || options.some((option) => option.project_id === projectId)),
  );
  const review = $derived((inbox?.review ?? []).filter(({ link }) => !projectId || link.project_id === projectId));
  const total = $derived(ask.length + review.length);

  let request = 0;

  async function load(): Promise<void> {
    const mine = ++request;
    // Без связи о ней скажет сама страница, вопросы подождут.
    const next = await getPrintInbox().catch(() => null);
    if (next && mine === request) inbox = next;
  }

  $effect(() => {
    void [revision('lab'), revision('history')];
    void load();
  });

  async function decide(job: PrintJob, input: Parameters<typeof setPrint>[1], base: string): Promise<void> {
    if (busy) return;
    busy = true;
    error = null;
    try {
      await setPrint(job.id, input, base);
      correcting = null;
    } catch (cause) {
      error = isApiError(cause) && cause.code === 'conflict' ? errorMessage(cause) : errorText(cause);
    }
    await load();
    busy = false;
  }

  const nobody = (job: PrintJob, base: string) => decide(job, { project_id: null, plate_id: null, good: null }, base);

  const answer = ({ job, link }: LinkedPrint, good: ItemCount[]) =>
    decide(job, { project_id: link.project_id, plate_id: link.plate_id, good }, link.updated_at);

  function itemName(project: string | null, item: string): string {
    return projects.find(({ id }) => id === project)?.plan.items.find(({ id }) => id === item)?.name || t('lab.print.item.unnamed');
  }

  const contents = ({ link }: LinkedPrint) =>
    link.contents.map(({ item, qty }) => `${itemName(link.project_id, item)} × ${qty}`).join(', ');
</script>

{#if total > 0}
  <section class="lab-panel" aria-labelledby="lab-inbox">
    <div class="lab-panel__head"><h2 id="lab-inbox">{t('lab.inbox')}</h2><span class="lab-hint">{total}</span></div>
    {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
    <ul>
      {#each ask.slice(0, shown) as { job, options, updated_at } (job.id)}
        <li>
          <h3>{t('lab.inbox.whose')}</h3>
          <p>{job.name ?? t('history.unnamed')} <span class="lab-hint">{formatDateTime(job.started_at, locale)} · {job.printer_name} · {t(`history.result.${job.result}`)}</span></p>
          <div class="lab-row">
            {#each options as option (`${option.project_id}/${option.plate_id}`)}
              <Button
                disabled={busy}
                onclick={() => void decide(job, { project_id: option.project_id, plate_id: option.plate_id, good: null }, updated_at)}
                >{option.project} · {plateName(option)}</Button
              >
            {/each}
            <Button disabled={busy} onclick={() => void nobody(job, updated_at)}>{t('lab.print.nobody')}</Button>
          </div>
        </li>
      {/each}
      {#each review.slice(0, Math.max(0, shown - ask.length)) as print (print.job.id)}
        {@const known = print.job.result === 'finished'}
        <li>
          <h3>{t(known ? 'lab.inbox.allGood' : 'lab.inbox.howMany')}</h3>
          <p>
            {print.project}: {known ? `+ ${contents(print)}` : (print.job.name ?? t('history.unnamed'))}
            <span class="lab-hint">{formatDateTime(print.job.started_at, locale)} · {print.job.printer_name}</span>
          </p>
          {#if !known || correcting === print.job.id}
            <GoodCount
              contents={print.link.contents}
              good={goodItems(print)}
              name={(item) => itemName(print.link.project_id, item)}
              {busy}
              onsave={(good) => void answer(print, good)}
              oncancel={known ? () => (correcting = null) : undefined}
            />
          {/if}
          <div class="lab-row">
            {#if known && correcting !== print.job.id}
              <Button disabled={busy} onclick={() => void answer(print, print.link.contents)}>{t('lab.inbox.yes')}</Button>
              <Button disabled={busy} onclick={() => (correcting = print.job.id)}>{t('lab.inbox.correct')}</Button>
            {/if}
            <Button disabled={busy} onclick={() => void nobody(print.job, print.link.updated_at)}>{t('lab.print.unlink')}</Button>
          </div>
        </li>
      {/each}
    </ul>
    {#if total > shown}<Button onclick={() => (shown += 10)}>{t('lab.more', { count: total - shown })}</Button>{/if}
  </section>
{/if}

<style>
  ul {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    gap: 8px;
    padding: var(--pp-space-3) 0;
    border-top: 1px solid var(--pp-line);
  }

  /* В кнопке имя проекта и файла: длинное переносится, а не распирает экран. */
  li :global(button) {
    min-width: 0;
    max-width: 100%;
    overflow-wrap: anywhere;
    text-align: left;
  }

  h3 {
    font-size: 15px;
    font-weight: 600;
  }

  p {
    font-size: 14px;
    overflow-wrap: anywhere;
  }
</style>
