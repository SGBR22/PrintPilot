<script lang="ts">
  /** Лаборатория: галерея проектов, заметки и эксперименты со сравнением. */
  import { onMount } from 'svelte';

  import { labHref } from '$app/router';
  import type { LabNote, LabProject, NoteInput, ProjectStatus } from '$lib/api/client';
  import { getNotes, getProjectFiles, getProjects, getSpools, openProject, saveNote, saveProject } from '$lib/api/client';
  import type { Spool } from '$lib/api/types';
  import { formatDate } from '$lib/format';
  import type { LocaleCode } from '$lib/i18n';
  import { device } from '$lib/device';
  import { t } from '$lib/i18n';
  import FolderField from '$lib/lab/FolderField.svelte';
  import Icon from '$lib/lab/Icon.svelte';
  import LabImage from '$lib/lab/LabImage.svelte';
  import NoteCard from '$lib/lab/NoteCard.svelte';
  import NoteDialog from '$lib/lab/NoteDialog.svelte';
  import { spoolName } from '$lib/lab/labels';
  import PrintInbox from '$lib/lab/PrintInbox.svelte';
  import Shopping from '$lib/lab/Shopping.svelte';
  import { mainProblem, printed } from '$lib/lab/plan';
  import { blankNote, compare, emptyDetails, errorText, guessRoles, quickNote, savesDone, toInput } from '$lib/lab/model';
  import { printersState, startPrinterStream } from '$lib/printers/store.svelte';
  import { revision } from '$lib/stores/changes.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';

  const TABS = ['projects', 'shopping', 'notes', 'experiments'] as const;
  const STATUSES: ProjectStatus[] = ['idea', 'active', 'done', 'archived'];

  const locale = $derived(settingsState.values.locale as LocaleCode);

  let tab = $state<(typeof TABS)[number]>('projects');
  let query = $state('');
  let status = $state<ProjectStatus | 'all'>('all');
  let projects = $state<LabProject[]>([]);
  let notes = $state<LabNote[]>([]);
  let spools = $state<Spool[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let editing = $state<NoteInput | LabNote | null>(null);
  let quick = $state('');
  let picked = $state<string[]>([]);
  let creating = $state<{ name: string; folder: string } | null>(null);
  let busy = $state(false);

  const needle = $derived(query.trim().toLowerCase());
  const shownProjects = $derived(
    projects.filter(
      (project) =>
        (status === 'all' ? project.status !== 'archived' || needle !== '' : project.status === status) &&
        matches(
          project.name,
          project.description,
          ...project.tags,
          ...project.details.parts.map((part) => part.name),
          ...project.plan.items.map((item) => item.name),
          ...project.details.steps.map((step) => step.text),
        ),
    ),
  );
  const shownNotes = $derived(
    notes.filter(
      (note) =>
        note.kind === (tab === 'experiments' ? 'experiment' : 'note') &&
        matches(note.title, note.body, note.result, ...note.tags, ...Object.entries(note.params).flat(), context(note)),
    ),
  );
  const compared = $derived(picked.flatMap((id) => notes.find((note) => note.id === id) ?? []));

  function matches(...fields: string[]): boolean {
    return needle === '' || fields.join('\n').toLowerCase().includes(needle);
  }

  function context(note: LabNote): string {
    const spool = spools.find((item) => item.id === note.spool_id);
    return [
      projects.find((project) => project.id === note.project_id)?.name,
      printersState.snapshots.find(({ printer }) => printer.id === note.printer_id)?.printer.name,
      spool && spoolName(spool),
    ]
      .filter(Boolean)
      .join(' · ');
  }

  async function run(work: () => Promise<unknown>): Promise<boolean> {
    error = null;
    try {
      await work();
      return true;
    } catch (cause) {
      error = errorText(cause);
      return false;
    }
  }

  const loadNotes = () =>
    run(async () => {
      notes = await getNotes();
    });

  async function create(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const form = creating;
    if (!form || busy) return;
    busy = true;
    let id = '';
    await run(async () => {
      const project = await saveProject({
        name: form.name,
        status: 'active',
        description: '',
        due_date: null,
        tags: [],
        files: [],
        spool_ids: [],
        details: emptyDetails(form.folder),
      });
      id = project.id;
      const { files } = await getProjectFiles(id);
      const details = guessRoles(project.details, files);
      if (details.cover || details.assembly_file || details.wiring_file) await saveProject(toInput({ ...project, details }), id, project.updated_at);
    });
    busy = false;
    // Проект уже создан: даже если папка не прочиталась, показываем его.
    if (id) window.location.hash = labHref(id);
  }

  async function saveQuick(): Promise<void> {
    const parsed = quickNote(quick);
    if (!parsed || busy) return;
    busy = true;
    if (await run(() => saveNote({ ...blankNote('note'), ...parsed }))) {
      quick = '';
      await loadNotes();
    }
    busy = false;
  }

  function togglePick(id: string): void {
    picked = picked.includes(id) ? picked.filter((item) => item !== id) : [...picked, id];
  }

  function progress(project: LabProject): string {
    const { steps, parts } = project.details;
    return [
      steps.length > 0 &&
        `${t('lab.assembly')}: ${t('lab.done', { done: steps.filter((step) => step.done).length, total: steps.length })}`,
      parts.length > 0 &&
        `${t('lab.parts')}: ${t('lab.done', { done: parts.filter((part) => part.have).length, total: parts.length })}`,
    ]
      .filter(Boolean)
      .join(' · ');
  }

  onMount(startPrinterStream);

  $effect(() => {
    void [revision('lab'), revision('spools'), revision('history')];
    void run(async () => {
      await savesDone();
      [projects, notes, spools] = await Promise.all([getProjects(), getNotes(), getSpools().then((page) => page.items)]);
      loaded = true;
    });
  });
</script>

<div class="pp-page lab">
  <header class="pp-page__header">
    <span class="pp-label">{t('lab.kicker')}</span>
    <h1 class="pp-page__title">{t('lab.title')}</h1>
    <p class="pp-page__subtitle">{t('lab.subtitle')}</p>
  </header>

  <div class="bar">
    <div class="lab-tabs" role="tablist">
      {#each TABS as item (item)}
        <button type="button" role="tab" aria-selected={tab === item} onclick={() => (tab = item)}>{t(`lab.tab.${item}`)}</button>
      {/each}
    </div>
    {#if tab !== 'shopping'}
      <input class="lab-input search" type="search" bind:value={query} placeholder={t('lab.search')} aria-label={t('lab.search')} />
    {/if}
    {#if tab === 'projects'}
      <select class="lab-input status" bind:value={status} aria-label={t('lab.field.status')}>
        <option value="all">{t('lab.status.all')}</option>
        {#each STATUSES as item (item)}<option value={item}>{t(`lab.status.${item}`)}</option>{/each}
      </select>
      <Button variant="solid" onclick={() => (creating = { name: '', folder: '' })}>{t('lab.new.project')}</Button>
    {:else if tab === 'experiments'}
      <Button variant="solid" onclick={() => (editing = blankNote('experiment'))}>{t('lab.new.experiment')}</Button>
    {/if}
  </div>

  {#if error}<p class="lab-error" role="alert">{error}</p>{/if}

  {#if loaded && tab === 'projects'}<PrintInbox {projects} />{/if}

  {#if tab === 'shopping'}
    <Shopping />
  {:else if tab === 'projects'}
    {#if shownProjects.length > 0}
      <div class="gallery">
        {#each shownProjects as project (project.id)}
          {@const { done, need } = printed(project.progress)}
          {@const problem = mainProblem(project, locale)}
          <article class="project">
            <div class="cover"><LabImage projectId={project.id} path={project.details.cover} seed={project.name} /></div>
            <div class="body">
              <span class="lab-status" data-status={project.status}>{t(`lab.status.${project.status}`)}</span>
              <h2><a href={labHref(project.id)}>{project.name}</a></h2>
              {#if project.description}<p class="about">{project.description}</p>{/if}
              {#if need > 0}
                <div class="printed">
                  <span class="lab-hint">{t('lab.print.done', { done, total: need })}</span>
                  <span class="lab-bar" aria-hidden="true"><i style:--share={done / need}></i></span>
                </div>
              {/if}
              {#if problem}<p class="lab-warn problem">{problem}</p>{/if}
              <footer>
                <span class="lab-hint">{progress(project) || t('lab.updated', { date: formatDate(project.updated_at, locale) })}</span>
                {#if project.details.folder && !device.phone}
                  <button
                    type="button"
                    class="lab-icon folder"
                    title={t('lab.folder.open')}
                    aria-label={`${t('lab.folder.open')}: ${project.name}`}
                    onclick={() => run(() => openProject(project.id))}><Icon name="folder" size={20} /></button
                  >
                {/if}
              </footer>
            </div>
          </article>
        {/each}
      </div>
    {:else if loaded && projects.length > 0}
      <p class="lab-hint">{t('lab.empty.filtered')}</p>
    {:else if loaded}
      <div class="lab-panel empty">
        <div class="empty__art"><LabImage projectId="" path="" seed="PrintPilot" /></div>
        <div>
          <h2>{t('lab.empty.projects')}</h2>
          <p class="lab-hint">{t('lab.empty.projects.hint')}</p>
          <Button variant="solid" onclick={() => (creating = { name: '', folder: '' })}>{t('lab.new.project')}</Button>
        </div>
      </div>
    {/if}
  {:else}
    {#if tab === 'notes'}
      <form
        class="lab-panel quick"
        onsubmit={(event) => {
          event.preventDefault();
          void saveQuick();
        }}
      >
        <textarea
          class="lab-input lab-input--quiet"
          rows="2"
          maxlength="20000"
          bind:value={quick}
          placeholder={t('lab.quick.placeholder')}
          aria-label={t('lab.quick.placeholder')}
          onkeydown={(event) => {
            if (event.key === 'Enter' && event.ctrlKey) void saveQuick();
          }}
        ></textarea>
        <Button variant="solid" type="submit" disabled={busy || quick.trim() === ''}>{t('lab.quick.save')}</Button>
      </form>
    {:else if compared.length > 0}
      <section class="lab-panel" aria-label={t('lab.compare')}>
        <div class="lab-panel__head">
          <h2>{t('lab.compare')}</h2>
          <Button onclick={() => (picked = [])}>{t('lab.compare.clear')}</Button>
        </div>
        {#if compared.length < 2}
          <p class="lab-hint">{t('lab.compare.hint')}</p>
        {:else}
          <div class="scroll">
            <table>
              <thead>
                <tr><td></td>{#each compared as note (note.id)}<th scope="col">{note.title}</th>{/each}</tr>
              </thead>
              <tbody>
                {#each compare(compared) as row (row.key)}
                  <tr class:differs={row.differs}>
                    <th scope="row">{row.key}</th>
                    {#each row.values as value, index (index)}<td>{value || t('lab.none')}</td>{/each}
                  </tr>
                {/each}
                <tr>
                  <th scope="row">{t('lab.field.result')}</th>
                  {#each compared as note (note.id)}<td class="result">{note.result || t('lab.none')}</td>{/each}
                </tr>
                <tr>
                  <th scope="row">{t('lab.field.rating')}</th>
                  {#each compared as note (note.id)}<td>{note.rating ? `${note.rating} / 5` : t('lab.none')}</td>{/each}
                </tr>
              </tbody>
            </table>
          </div>
        {/if}
      </section>
    {/if}

    {#if shownNotes.length > 0}
      <div class="notes">
        {#each shownNotes as note (note.id)}
          <NoteCard {note} context={context(note)} onopen={() => (editing = note)}>
            {#if note.kind === 'experiment'}
              <label class="pick" title={picked.length >= 3 && !picked.includes(note.id) ? t('lab.compare.full') : undefined}>
                <input
                  type="checkbox"
                  checked={picked.includes(note.id)}
                  disabled={picked.length >= 3 && !picked.includes(note.id)}
                  onchange={() => togglePick(note.id)}
                />{t('lab.compare.pick')}</label
              >
            {/if}
          </NoteCard>
        {/each}
      </div>
    {:else if loaded && needle !== ''}
      <p class="lab-hint">{t('lab.empty.filtered')}</p>
    {:else if loaded && tab === 'notes'}
      <p class="lab-hint">{t('lab.empty.notes')}</p>
    {:else if loaded}
      <div class="lab-panel empty">
        <div class="empty__art"><LabImage projectId="" path="" seed="Pressure advance" /></div>
        <div>
          <h2>{t('lab.empty.experiments')}</h2>
          <p class="lab-hint">{t('lab.empty.experiments.hint')}</p>
          <Button variant="solid" onclick={() => (editing = blankNote('experiment'))}>{t('lab.new.experiment')}</Button>
        </div>
      </div>
    {/if}
  {/if}
</div>

{#if editing}
  <NoteDialog note={editing} {projects} {spools} onclose={() => (editing = null)} onsaved={() => void loadNotes()} />
{/if}

{#if creating}
  <dialog class="lab-dialog" aria-labelledby="create-title" {@attach (node) => node.showModal()} onclose={() => (creating = null)}>
    <form onsubmit={create}>
      <h2 id="create-title">{t('lab.new.project')}</h2>
      <label class="lab-field"
        >{t('lab.field.name')}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="lab-input" bind:value={creating.name} maxlength="200" required autofocus placeholder={t('lab.create.name')} />
      </label>
      {#if !device.phone}
        <div class="lab-field">
          {t('lab.folder')}
          <FolderField value={creating.folder} onchange={(value) => creating && (creating.folder = value)} />
          <span class="lab-hint">{t('lab.create.hint')}</span>
        </div>
      {/if}
      {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
      <div class="lab-row end">
        <Button onclick={() => (creating = null)}>{t('lab.cancel')}</Button>
        <Button variant="solid" type="submit" disabled={busy}>{t('lab.create')}</Button>
      </div>
    </form>
  </dialog>
{/if}

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--pp-space-3);
  }

  .search {
    flex: 1 1 220px;
  }

  .status {
    width: auto;
  }

  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: var(--pp-space-5);
  }

  .project {
    position: relative;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface);
    transition: border-color 180ms var(--pp-ease);
  }

  .project:hover {
    border-color: var(--pp-line-strong);
  }

  .cover {
    aspect-ratio: 16 / 10;
    overflow: hidden;
    border-bottom: 1px solid var(--pp-line);
  }

  .cover > :global(*) {
    transition: transform 500ms var(--pp-ease);
  }

  .project:hover .cover > :global(*) {
    transform: scale(1.03);
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 8px;
    padding: var(--pp-space-4) var(--pp-space-5);
  }

  h2 {
    font-size: 19px;
    overflow-wrap: anywhere;
  }

  .project a::after {
    content: '';
    position: absolute;
    inset: 0;
  }

  .about {
    display: -webkit-box;
    overflow: hidden;
    color: var(--pp-ink-soft);
    font-size: 14px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .printed {
    display: grid;
    gap: 6px;
  }

  .problem {
    font-size: 13px;
    overflow-wrap: anywhere;
  }

  .project footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 36px;
    margin-top: auto;
  }

  .folder {
    position: relative;
    z-index: 1;
    width: 36px;
    height: 36px;
    border: 1px solid var(--pp-line-strong);
    color: var(--pp-ink);
  }

  .empty {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    align-items: center;
    gap: var(--pp-space-7);
    padding: 0;
    overflow: hidden;
  }

  .empty__art {
    height: 320px;
  }

  .empty > :last-child {
    display: grid;
    justify-items: start;
    gap: var(--pp-space-3);
    padding: var(--pp-space-5);
  }

  .quick {
    display: flex;
    align-items: flex-end;
    gap: var(--pp-space-3);
    padding: var(--pp-space-3);
  }

  .notes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
    gap: var(--pp-space-4);
  }

  .pick {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
  }

  .end {
    justify-content: flex-end;
  }

  .scroll {
    overflow-x: auto;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 14px;
  }

  table :is(th, td) {
    padding: 9px 12px;
    border-bottom: 1px solid var(--pp-line);
    text-align: left;
    vertical-align: top;
    font-variant-numeric: tabular-nums;
  }

  tbody th {
    width: 220px;
    color: var(--pp-ink-soft);
    font-weight: 400;
  }

  .differs td {
    background: var(--pp-accent-soft);
    font-weight: 600;
  }

  .result {
    white-space: pre-wrap;
  }

  @media (max-width: 760px) {
    .empty {
      grid-template-columns: 1fr;
    }

    .empty__art {
      height: 180px;
    }
  }
</style>
