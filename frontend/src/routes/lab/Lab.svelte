<script lang="ts">
  /** Лаборатория: проекты, заметки и журнал экспериментов. */
  import { onMount } from 'svelte';

  import type {
    LabNote,
    LabProject,
    NoteInput,
    NoteKind,
    ProjectInput,
    ProjectStatus,
  } from '$lib/api/client';
  import {
    getNotes,
    getProjects,
    getSpools,
    removeNote,
    removeProject,
    saveNote,
    saveProject,
  } from '$lib/api/client';
  import type { Spool } from '$lib/api/types';
  import { formatDate, formatMoney, formatNumber } from '$lib/format';
  import { list, parseParams } from '$lib/lab/text';
  import type { LocaleCode } from '$lib/i18n';
  import { t } from '$lib/i18n';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  type Tab = 'projects' | 'notes' | 'experiments';
  const STATUSES: ProjectStatus[] = ['idea', 'active', 'done', 'archived'];

  const locale = $derived(settingsState.values.locale as LocaleCode);

  let tab = $state<Tab>('projects');
  let query = $state('');
  let statusFilter = $state<ProjectStatus | 'all'>('all');
  let projects = $state<LabProject[]>([]);
  let notes = $state<LabNote[]>([]);
  let spools = $state<Spool[]>([]);
  let error = $state<string | null>(null);
  let pendingRemove = $state<{ kind: 'project' | 'note'; id: string; name: string } | null>(null);

  /** Форма проекта: списки хранятся строками, как их видит пользователь. */
  let projectForm = $state<{
    id?: string;
    name: string;
    status: ProjectStatus;
    description: string;
    due: string;
    tags: string;
    files: string;
    spoolIds: string[];
  } | null>(null);

  let noteForm = $state<{
    id?: string;
    kind: NoteKind;
    title: string;
    body: string;
    tags: string;
    projectId: string;
    printerId: string;
    spoolId: string;
    params: string;
    result: string;
    rating: string;
  } | null>(null);

  const printers = $derived(printersState.snapshots.map((snapshot) => snapshot.printer));
  const kind = $derived<NoteKind>(tab === 'experiments' ? 'experiment' : 'note');

  const shownProjects = $derived(
    projects.filter((project) => {
      if (statusFilter !== 'all' && project.status !== statusFilter) return false;
      const needle = query.trim().toLowerCase();
      if (needle === '') return true;
      return `${project.name} ${project.description} ${project.tags.join(' ')}`
        .toLowerCase()
        .includes(needle);
    }),
  );

  function spoolLabel(id: string | null): string {
    const spool = spools.find((item) => item.id === id);
    if (!spool) return t('lab.none');
    const color = spool.color_name ?? spool.color_hex;
    return `${spool.manufacturer} ${materialLabel(spool.material)} ${color}`;
  }

  function printerLabel(id: string | null): string {
    return printers.find((printer) => printer.id === id)?.name ?? t('lab.none');
  }

  function projectLabel(id: string | null): string {
    return projects.find((project) => project.id === id)?.name ?? t('lab.none');
  }

  async function run(work: () => Promise<unknown>): Promise<boolean> {
    error = null;
    try {
      await work();
      return true;
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
      return false;
    }
  }

  async function loadProjects(): Promise<void> {
    await run(async () => {
      projects = await getProjects();
    });
  }

  async function loadNotes(): Promise<void> {
    if (tab === 'projects') return;
    const wanted = kind;
    const q = query.trim();
    await run(async () => {
      const found = await getNotes({ kind: wanted, q: q === '' ? undefined : q });
      if (wanted === kind) notes = found;
    });
  }

  function editProject(project?: LabProject): void {
    noteForm = null;
    projectForm = {
      id: project?.id,
      name: project?.name ?? '',
      status: project?.status ?? 'idea',
      description: project?.description ?? '',
      due: project?.due_date ?? '',
      tags: project?.tags.join(', ') ?? '',
      files: project?.files.join('\n') ?? '',
      spoolIds: [...(project?.spool_ids ?? [])],
    };
  }

  function editNote(note?: LabNote): void {
    projectForm = null;
    noteForm = {
      id: note?.id,
      kind: note?.kind ?? kind,
      title: note?.title ?? '',
      body: note?.body ?? '',
      tags: note?.tags.join(', ') ?? '',
      projectId: note?.project_id ?? '',
      printerId: note?.printer_id ?? '',
      spoolId: note?.spool_id ?? '',
      params: Object.entries(note?.params ?? {})
        .map(([key, value]) => `${key} = ${value}`)
        .join('\n'),
      result: note?.result ?? '',
      rating: note?.rating ? String(note.rating) : '',
    };
  }

  async function submitProject(): Promise<void> {
    const form = projectForm;
    if (!form) return;
    const input: ProjectInput = {
      name: form.name,
      status: form.status,
      description: form.description,
      due_date: form.due === '' ? null : form.due,
      tags: list(form.tags, /,/),
      files: list(form.files, /\n/),
      spool_ids: form.spoolIds,
    };
    if (await run(() => saveProject(input, form.id))) {
      projectForm = null;
      await loadProjects();
    }
  }

  async function submitNote(): Promise<void> {
    const form = noteForm;
    if (!form) return;
    const experiment = form.kind === 'experiment';
    const input: NoteInput = {
      kind: form.kind,
      title: form.title,
      body: form.body,
      tags: list(form.tags, /,/),
      project_id: form.projectId || null,
      printer_id: experiment ? form.printerId || null : null,
      spool_id: experiment ? form.spoolId || null : null,
      params: experiment ? parseParams(form.params) : {},
      result: experiment ? form.result : '',
      rating: experiment && form.rating !== '' ? Number(form.rating) : null,
    };
    if (await run(() => saveNote(input, form.id))) {
      noteForm = null;
      await loadNotes();
    }
  }

  async function confirmRemove(): Promise<void> {
    const target = pendingRemove;
    pendingRemove = null;
    if (!target) return;
    if (target.kind === 'project') {
      await run(() => removeProject(target.id));
      await loadProjects();
    } else {
      await run(() => removeNote(target.id));
      await loadNotes();
    }
  }

  function switchTab(next: Tab): void {
    tab = next;
    query = '';
    projectForm = null;
    noteForm = null;
    notes = [];
    void loadNotes();
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  function onSearch(): void {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void loadNotes(), 250);
  }

  onMount(() => {
    const stop = startPrinterStream();
    void loadProjects();
    void run(async () => {
      spools = (await getSpools()).items;
    });
    return () => {
      stop();
      clearTimeout(searchTimer);
    };
  });
</script>

<div class="pp-page lab">
  <header class="pp-page__header">
    <span class="pp-label">{t('lab.kicker')}</span>
    <h1 class="pp-page__title">{t('lab.title')}</h1>
    <p class="pp-page__subtitle">{t('lab.subtitle')}</p>
  </header>

  <div class="lab__bar">
    <div class="lab__tabs" role="tablist">
      {#each ['projects', 'notes', 'experiments'] as const as item (item)}
        <button
          type="button"
          role="tab"
          class="lab__tab"
          aria-selected={tab === item}
          onclick={() => switchTab(item)}>{t(`lab.tab.${item}`)}</button
        >
      {/each}
    </div>
    <input
      class="lab__search"
      type="search"
      bind:value={query}
      oninput={onSearch}
      placeholder={t('lab.search')}
      aria-label={t('lab.search')}
    />
    {#if tab === 'projects'}
      <Button variant="solid" onclick={() => editProject()}>{t('lab.new.project')}</Button>
    {:else}
      <Button variant="solid" onclick={() => editNote()}>
        {t(tab === 'notes' ? 'lab.new.note' : 'lab.new.experiment')}
      </Button>
    {/if}
  </div>

  {#if error}<p class="lab__error" role="alert">{error}</p>{/if}

  {#if projectForm}
    <form
      class="lab__form"
      onsubmit={(event) => {
        event.preventDefault();
        void submitProject();
      }}
    >
      <label class="wide">{t('lab.field.name')}<input bind:value={projectForm.name} maxlength="120" required /></label>
      <label
        >{t('lab.field.status')}
        <select bind:value={projectForm.status}>
          {#each STATUSES as status (status)}<option value={status}>{t(`lab.status.${status}`)}</option>{/each}
        </select>
      </label>
      <label>{t('lab.field.due')}<input type="date" bind:value={projectForm.due} /></label>
      <label class="wide"
        >{t('lab.field.description')}<textarea bind:value={projectForm.description} rows="3" maxlength="4000"
        ></textarea></label
      >
      <label class="wide">{t('lab.field.tags')}<input bind:value={projectForm.tags} /></label>
      <label class="wide">{t('lab.field.files')}<textarea bind:value={projectForm.files} rows="2"></textarea></label>
      <fieldset class="wide">
        <legend>{t('lab.field.spools')}</legend>
        <div class="lab__spools">
          {#each spools as spool (spool.id)}
            <label class="lab__check">
              <input type="checkbox" value={spool.id} bind:group={projectForm.spoolIds} />
              <span class="lab__swatch" style:background={spool.color_hex}></span>
              {spoolLabel(spool.id)} · {formatNumber(spool.remaining_weight_g, locale)}
              {t('unit.grams')}
            </label>
          {/each}
        </div>
      </fieldset>
      <div class="wide lab__actions">
        <Button variant="solid" type="submit">{t('lab.save')}</Button>
        <Button onclick={() => (projectForm = null)}>{t('lab.cancel')}</Button>
      </div>
    </form>
  {/if}

  {#if noteForm}
    <form
      class="lab__form"
      onsubmit={(event) => {
        event.preventDefault();
        void submitNote();
      }}
    >
      <label class="wide">{t('lab.field.title')}<input bind:value={noteForm.title} maxlength="200" required /></label>
      <label
        >{t('lab.field.project')}
        <select bind:value={noteForm.projectId}>
          <option value="">{t('lab.none')}</option>
          {#each projects as project (project.id)}<option value={project.id}>{project.name}</option>{/each}
        </select>
      </label>
      <label>{t('lab.field.tags')}<input bind:value={noteForm.tags} /></label>
      {#if noteForm.kind === 'experiment'}
        <label
          >{t('lab.field.printer')}
          <select bind:value={noteForm.printerId}>
            <option value="">{t('lab.none')}</option>
            {#each printers as printer (printer.id)}<option value={printer.id}>{printer.name}</option>{/each}
          </select>
        </label>
        <label
          >{t('lab.field.spool')}
          <select bind:value={noteForm.spoolId}>
            <option value="">{t('lab.none')}</option>
            {#each spools as spool (spool.id)}<option value={spool.id}>{spoolLabel(spool.id)}</option>{/each}
          </select>
        </label>
        <label class="wide"
          >{t('lab.field.params')}<textarea
            bind:value={noteForm.params}
            rows="3"
            placeholder="сопло = 240&#10;скорость = 80%"
          ></textarea></label
        >
        <label class="wide">{t('lab.field.result')}<input bind:value={noteForm.result} maxlength="2000" /></label>
        <label
          >{t('lab.field.rating')}
          <select bind:value={noteForm.rating}>
            <option value="">{t('lab.none')}</option>
            {#each [1, 2, 3, 4, 5] as value (value)}<option value={String(value)}>{'★'.repeat(value)}</option>{/each}
          </select>
        </label>
      {/if}
      <label class="wide">{t('lab.field.body')}<textarea bind:value={noteForm.body} rows="5" maxlength="20000"></textarea></label>
      <div class="wide lab__actions">
        <Button variant="solid" type="submit">{t('lab.save')}</Button>
        <Button onclick={() => (noteForm = null)}>{t('lab.cancel')}</Button>
      </div>
    </form>
  {/if}

  {#if tab === 'projects'}
    <div class="lab__chips">
      {#each ['all', ...STATUSES] as const as status (status)}
        <button
          type="button"
          class="pp-chip lab__chip"
          aria-pressed={statusFilter === status}
          onclick={() => (statusFilter = status)}>{t(`lab.status.${status}`)}</button
        >
      {/each}
    </div>
    {#if shownProjects.length === 0}
      <p class="pp-muted lab__empty">{t('lab.empty.projects')}</p>
    {:else}
      <div class="lab__grid">
        {#each shownProjects as project (project.id)}
          <article class="lab__card">
            <header class="lab__card-head">
              <h2>{project.name}</h2>
              <span class="pp-chip" data-tone={project.status === 'done' ? 'success' : undefined}>
                {t(`lab.status.${project.status}`)}
              </span>
            </header>
            {#if project.due_date}<p class="pp-muted">{t('lab.field.due')}: {formatDate(project.due_date, locale)}</p>{/if}
            {#if project.description}<p class="lab__text">{project.description}</p>{/if}
            {#if project.tags.length}<p class="pp-muted">#{project.tags.join(' #')}</p>{/if}
            {#if project.spool_ids.length}
              <p class="lab__totals" title={t('lab.totals.hint')}>
                {t('lab.totals', {
                  used: formatNumber(project.totals.used_g, locale),
                  remaining: formatNumber(project.totals.remaining_g, locale),
                })}
                {#each project.totals.spent as money (money.currency)}
                  · {formatMoney(money.amount_minor, money.currency, locale)}
                {/each}
              </p>
              <ul class="lab__list">
                {#each project.spool_ids as id (id)}<li>{spoolLabel(id)}</li>{/each}
              </ul>
            {/if}
            {#if project.files.length}
              <ul class="lab__list pp-mono">
                {#each project.files as file (file)}<li>{file}</li>{/each}
              </ul>
            {/if}
            <div class="lab__actions">
              <Button onclick={() => editProject(project)}>{t('lab.edit')}</Button>
              <Button onclick={() => (pendingRemove = { kind: 'project', id: project.id, name: project.name })}>
                {t('lab.remove')}
              </Button>
            </div>
          </article>
        {/each}
      </div>
    {/if}
  {:else if notes.length === 0}
    <p class="pp-muted lab__empty">{t(tab === 'notes' ? 'lab.empty.notes' : 'lab.empty.experiments')}</p>
  {:else if tab === 'notes'}
    <div class="lab__grid">
      {#each notes as note (note.id)}
        <article class="lab__card">
          <header class="lab__card-head">
            <h2>{note.title}</h2>
            <span class="pp-muted">{formatDate(note.updated_at, locale)}</span>
          </header>
          {#if note.project_id}<p class="pp-muted">{t('lab.field.project')}: {projectLabel(note.project_id)}</p>{/if}
          <!-- Текст показывается как есть: заметки может писать помощник, HTML не исполняется. -->
          {#if note.body}<p class="lab__text">{note.body}</p>{/if}
          {#if note.tags.length}<p class="pp-muted">#{note.tags.join(' #')}</p>{/if}
          <div class="lab__actions">
            <Button onclick={() => editNote(note)}>{t('lab.edit')}</Button>
            <Button onclick={() => (pendingRemove = { kind: 'note', id: note.id, name: note.title })}>
              {t('lab.remove')}
            </Button>
          </div>
        </article>
      {/each}
    </div>
  {:else}
    <div class="lab__table-wrap">
      <table class="lab__table">
        <thead>
          <tr>
            <th>{t('lab.col.date')}</th>
            <th>{t('lab.col.what')}</th>
            <th>{t('lab.col.where')}</th>
            <th>{t('lab.col.params')}</th>
            <th>{t('lab.col.result')}</th>
            <th>{t('lab.col.rating')}</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each notes as note (note.id)}
            <tr>
              <td class="pp-mono">{formatDate(note.created_at, locale)}</td>
              <td>
                <strong>{note.title}</strong>
                {#if note.project_id}<br /><span class="pp-muted">{projectLabel(note.project_id)}</span>{/if}
              </td>
              <td>{printerLabel(note.printer_id)}<br /><span class="pp-muted">{spoolLabel(note.spool_id)}</span></td>
              <td class="pp-mono">
                {#each Object.entries(note.params) as [key, value] (key)}<div>{key} = {value}</div>{/each}
              </td>
              <td class="lab__text">{note.result}</td>
              <td aria-label={note.rating ? `${note.rating}/5` : undefined}>{note.rating ? '★'.repeat(note.rating) : '—'}</td>
              <td class="lab__row-actions">
                <Button onclick={() => editNote(note)}>{t('lab.edit')}</Button>
                <Button onclick={() => (pendingRemove = { kind: 'note', id: note.id, name: note.title })}>
                  {t('lab.remove')}
                </Button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</div>

{#if pendingRemove}
  <ConfirmDialog
    title={t('lab.removeTitle', { name: pendingRemove.name })}
    message={t(pendingRemove.kind === 'project' ? 'lab.removeProjectHint' : 'lab.removeNoteHint')}
    confirmLabel={t('lab.remove')}
    onconfirm={() => void confirmRemove()}
    oncancel={() => (pendingRemove = null)}
  />
{/if}

<style>
  .lab {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-4, 16px);
  }

  .lab__bar,
  .lab__chips,
  .lab__actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }

  .lab__tabs {
    display: flex;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    overflow: hidden;
  }

  .lab__tab {
    padding: 8px 14px;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }

  .lab__tab[aria-selected='true'] {
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .lab__chip {
    cursor: pointer;
  }

  .lab__chip[aria-pressed='true'] {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .lab__search,
  .lab__form input:not([type='checkbox']),
  .lab__form select,
  .lab__form textarea {
    padding: 8px 10px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: var(--pp-surface-2);
    color: inherit;
    font: inherit;
  }

  .lab__search {
    flex: 1;
    min-width: 160px;
  }

  .lab__form,
  .lab__empty {
    padding: var(--pp-space-6);
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius);
    text-align: center;
  }

  .lab__card,
  .lab__empty {
    animation: pp-enter var(--pp-motion-enter) var(--pp-ease-enter) both;
  }

  .lab__card {
    background: var(--pp-surface);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    padding: 16px;
  }

  .lab__form {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 12px;
  }

  .lab__form label,
  .lab__form fieldset {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
  }

  .lab__form fieldset {
    margin: 0;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
  }

  .lab__form .wide {
    grid-column: 1 / -1;
  }

  .lab__spools {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 6px;
    max-height: 200px;
    overflow: auto;
  }

  .lab__form .lab__check {
    flex-direction: row;
    align-items: center;
    gap: 8px;
  }

  .lab__swatch {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1px solid var(--pp-line);
    flex: none;
  }

  .lab__grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 12px;
  }

  .lab__card {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .lab__card p {
    margin: 0;
  }

  .lab__card-head {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    align-items: baseline;
  }

  .lab__card-head h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .lab__text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .lab__totals {
    font-weight: 600;
  }

  .lab__list {
    margin: 0;
    padding-left: 18px;
    font-size: 13px;
    overflow-wrap: anywhere;
  }

  .lab__table-wrap {
    overflow-x: auto;
    background: var(--pp-surface);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
  }

  .lab__table {
    width: 100%;
    border-collapse: collapse;
    font-size: 14px;
  }

  .lab__table th,
  .lab__table td {
    padding: 10px 12px;
    border-bottom: 1px solid var(--pp-line);
    text-align: left;
    vertical-align: top;
  }

  .lab__row-actions {
    white-space: nowrap;
  }

  .lab__error {
    margin: 0;
    color: var(--pp-danger);
  }
</style>
