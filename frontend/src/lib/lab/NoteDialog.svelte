<script lang="ts">
  /** Правка заметки или эксперимента. Закрытие с изменениями сначала спрашивает. */
  import { onMount, untrack } from 'svelte';

  import type { LabNote, LabProject, NoteInput } from '$lib/api/client';
  import { removeNote, saveNote } from '$lib/api/client';
  import { errorMessage, isApiError } from '$lib/api/errors';
  import type { Spool } from '$lib/api/types';
  import type { TranslationKey } from '$lib/i18n';
  import { t } from '$lib/i18n';
  import { printersState } from '$lib/printers/store.svelte';
  import { spoolName } from '$lib/lab/labels';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  import Icon from './Icon.svelte';
  import Rating from './Rating.svelte';
  import { errorText } from './model';
  import { list } from './text';

  let {
    note,
    projects,
    spools,
    onclose,
    onsaved,
  }: {
    note: NoteInput | LabNote;
    projects: Pick<LabProject, 'id' | 'name'>[];
    spools: Spool[];
    onclose: () => void;
    onsaved: () => void;
  } = $props();

  const SUGGESTED: TranslationKey[] = [
    'lab.param.nozzle',
    'lab.param.bed',
    'lab.param.layer',
    'lab.param.speed',
    'lab.param.flow',
    'lab.param.pa',
    'lab.param.retract',
    'lab.param.fan',
  ];

  const original = untrack(() => note);
  const id = 'id' in original ? original.id : undefined;
  // Берётся при открытии: чужая правка даст ошибку, а повтор не создаст вторую запись.
  const version = 'id' in original ? original.updated_at : crypto.randomUUID();
  const experiment = original.kind === 'experiment';

  const blankRow = { key: '', value: '' };
  let form = $state({
    title: original.title,
    body: original.body,
    tags: original.tags.join(', '),
    project: original.project_id ?? '',
    printer: original.printer_id ?? '',
    spool: original.spool_id ?? '',
    result: original.result,
    rating: original.rating,
    params: Object.entries(original.params).map(([key, value]) => ({ key, value })),
  });
  if (experiment && form.params.length === 0) form.params.push({ ...blankRow }, { ...blankRow }, { ...blankRow });
  const before = JSON.stringify(form);

  let dialog: HTMLDialogElement;
  let busy = $state(false);
  let asking = $state(false);
  let removing = $state(false);
  let error = $state<string | null>(null);

  onMount(() => dialog.showModal());

  function close(): void {
    if (asking || JSON.stringify(form) === before) onclose();
    else asking = true;
  }

  async function run(work: () => Promise<unknown>): Promise<void> {
    busy = true;
    error = null;
    try {
      await work();
      onsaved();
      onclose();
    } catch (cause) {
      error = isApiError(cause) && cause.code === 'conflict' ? errorMessage(cause) : errorText(cause);
      busy = false;
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const params = Object.fromEntries(
      form.params
        .map(({ key, value }) => [key.trim(), value.trim()] as const)
        .filter(([key, value]) => key !== '' && value !== ''),
    );
    void run(() =>
      saveNote(
        {
          kind: original.kind,
          title: form.title,
          body: form.body,
          tags: list(form.tags, /,/),
          project_id: form.project || null,
          printer_id: form.printer || null,
          spool_id: form.spool || null,
          params,
          result: form.result,
          rating: form.rating,
        },
        id,
        version,
      ),
    );
  }
</script>

<dialog
  bind:this={dialog}
  class="lab-dialog"
  aria-labelledby="note-dialog-title"
  oncancel={(event) => {
    event.preventDefault();
    close();
  }}
>
  <form onsubmit={submit}>
    <h2 id="note-dialog-title">
      {id ? t('lab.edit') : experiment ? t('lab.new.experiment') : t('lab.new.note')}
    </h2>

    <label class="lab-field"
      >{t('lab.field.title')}
      <!-- svelte-ignore a11y_autofocus -->
      <input class="lab-input" bind:value={form.title} maxlength="200" required autofocus />
    </label>

    {#if experiment}
      <fieldset>
        <legend>{t('lab.params')}</legend>
        <datalist id="lab-params">
          {#each SUGGESTED as key (key)}<option value={t(key)}></option>{/each}
        </datalist>
        {#each form.params as row, index (index)}
          <div class="param">
            <input
              class="lab-input"
              list="lab-params"
              bind:value={row.key}
              maxlength="40"
              placeholder={t('lab.params.key')}
              aria-label={t('lab.params.key')}
            />
            <input
              class="lab-input"
              bind:value={row.value}
              maxlength="100"
              placeholder={t('lab.params.value')}
              aria-label={t('lab.params.value')}
            />
            <button type="button" class="lab-icon" aria-label={t('lab.remove')} onclick={() => form.params.splice(index, 1)}
              ><Icon name="close" size={15} /></button
            >
          </div>
        {/each}
        {#if form.params.length < 20}
          <Button onclick={() => form.params.push({ ...blankRow })}>{t('lab.params.add')}</Button>
        {/if}
      </fieldset>

      <div class="lab-cols">
        <label class="lab-field"
          >{t('lab.field.printer')}
          <select class="lab-input" bind:value={form.printer}>
            <option value="">{t('lab.none')}</option>
            {#each printersState.snapshots as { printer } (printer.id)}<option value={printer.id}>{printer.name}</option>{/each}
          </select>
        </label>
        <label class="lab-field"
          >{t('lab.field.spool')}
          <select class="lab-input" bind:value={form.spool}>
            <option value="">{t('lab.none')}</option>
            {#each spools as spool (spool.id)}<option value={spool.id}>{spoolName(spool)}</option>{/each}
          </select>
        </label>
      </div>
      <label class="lab-field"
        >{t('lab.field.result')}<textarea class="lab-input" rows="2" maxlength="2000" bind:value={form.result}></textarea></label
      >
      <div class="lab-field">{t('lab.field.rating')}<Rating value={form.rating} onchange={(value) => (form.rating = value)} /></div>
    {/if}

    <label class="lab-field"
      >{t('lab.field.body')}<textarea class="lab-input" rows={experiment ? 2 : 6} maxlength="20000" bind:value={form.body}
      ></textarea></label
    >

    <div class="lab-cols">
      <label class="lab-field"
        >{t('lab.field.project')}
        <select class="lab-input" bind:value={form.project}>
          <option value="">{t('lab.none')}</option>
          {#each projects as project (project.id)}<option value={project.id}>{project.name}</option>{/each}
        </select>
      </label>
      <label class="lab-field">{t('lab.field.tags')}<input class="lab-input" bind:value={form.tags} /></label>
    </div>

    {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
    {#if asking}<p class="lab-hint" role="alert">{t('lab.dirty')}</p>{/if}

    <div class="lab-row foot">
      {#if id}<Button disabled={busy} onclick={() => (removing = true)}>{t('lab.remove')}</Button>{/if}
      <span></span>
      <Button disabled={busy} onclick={close}>{asking ? t('lab.discard') : t('lab.cancel')}</Button>
      <Button variant="solid" type="submit" disabled={busy}>{t('lab.save')}</Button>
    </div>
  </form>
</dialog>

{#if removing && id}
  <ConfirmDialog
    title={t('lab.removeTitle', { name: original.title })}
    message={t('lab.removeNoteHint')}
    confirmLabel={t('lab.remove')}
    onconfirm={() => {
      removing = false;
      void run(() => removeNote(id));
    }}
    oncancel={() => (removing = false)}
  />
{/if}

<style>
  fieldset {
    display: grid;
    justify-items: start;
    gap: 8px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: 6px;
    padding: 0;
    color: var(--pp-ink-soft);
    font-size: 13px;
  }

  .param {
    display: grid;
    grid-template-columns: minmax(0, 3fr) minmax(0, 2fr) auto;
    align-items: center;
    gap: 8px;
    width: 100%;
  }

  .foot > span {
    flex: 1;
  }
</style>
