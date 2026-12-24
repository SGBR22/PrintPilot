<script lang="ts">
  /** Проект лаборатории. Правится на месте и сохраняется сам. */
  import { onDestroy, onMount, untrack } from 'svelte';

  import type { FolderView, LabNote, LabProject, NoteInput, ProjectFile, ProjectInput, ProjectStatus } from '$lib/api/client';
  import { getNotes, getProjectFiles, getProjects, getSpools, openProject, removeProject, saveProject } from '$lib/api/client';
  import { errorMessage, isApiError } from '$lib/api/errors';
  import type { Spool } from '$lib/api/types';
  import { formatMoney, formatNumber } from '$lib/format';
  import type { LocaleCode } from '$lib/i18n';
  import { device } from '$lib/device';
  import { t } from '$lib/i18n';
  import FolderField from '$lib/lab/FolderField.svelte';
  import Icon from '$lib/lab/Icon.svelte';
  import LabImage from '$lib/lab/LabImage.svelte';
  import NoteCard from '$lib/lab/NoteCard.svelte';
  import NoteDialog from '$lib/lab/NoteDialog.svelte';
  import Scheme from '$lib/lab/Scheme.svelte';
  import { spoolName } from '$lib/lab/labels';
  import { blankNote, errorText, fileName, guessRoles, isImage, savesDone, toInput, trackSave } from '$lib/lab/model';
  import { list } from '$lib/lab/text';
  import { startPrinterStream } from '$lib/printers/store.svelte';
  import { revision } from '$lib/stores/changes.svelte';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  let { id: opened }: { id: string } = $props();
  // При уходе свойство уже пустое, и последняя запись создала бы второй проект.
  const id = untrack(() => opened);

  const STATUSES: ProjectStatus[] = ['idea', 'active', 'done', 'archived'];
  const GROUPS: ProjectFile['kind'][] = ['model', 'scheme', 'document', 'image', 'other'];
  const locale = $derived(settingsState.values.locale as LocaleCode);

  let project = $state<LabProject | null>(null);
  let projects = $state<LabProject[]>([]);
  let view = $state<FolderView | null>(null);
  let notes = $state<LabNote[]>([]);
  let spools = $state<Spool[]>([]);
  let missing = $state(false);
  let error = $state<string | null>(null);
  let editing = $state<NoteInput | LabNote | null>(null);
  let removing = $state(false);
  let removed = false;
  let changingFolder = $state(false);

  let stored = $state('');
  /** Версия, от которой идёт правка: сдвигается с каждой своей записью. */
  let base = '';
  let conflict = $state(false);
  let saving = $state(false);
  let saveError = $state<string | null>(null);

  const files = $derived(view?.files ?? []);
  const images = $derived(files.filter((file) => file.kind === 'image'));
  const steps = $derived(project?.details.steps ?? []);
  const parts = $derived(project?.details.parts ?? []);
  const text = $derived(project ? JSON.stringify(toInput(project)) : '');

  async function run(work: () => Promise<unknown>): Promise<void> {
    error = null;
    try {
      await work();
    } catch (cause) {
      error = errorText(cause);
    }
  }

  let writing: Promise<void> | null = null;

  /**
   * Записи идут по одной: поздний ответ на старую правку не перекроет новую.
   * Обещание выполняется, когда записано всё, что набрано к этому моменту.
   */
  function flush(): Promise<void> {
    writing ??= write().finally(() => (writing = null));
    return writing;
  }

  async function write(): Promise<void> {
    while (project && !removed && !conflict) {
      const sent = JSON.stringify(toInput(project));
      if (sent === stored) return;
      saving = true;
      try {
        const saved = await saveProject(JSON.parse(sent) as ProjectInput, id, base);
        base = saved.updated_at;
        stored = sent;
        saveError = null;
        project.totals = saved.totals;
      } catch (cause) {
        // Повтор — по кнопке или со следующей правкой, а не бесконечно.
        conflict = isApiError(cause) && cause.code === 'conflict';
        saveError = conflict ? errorMessage(cause) : errorText(cause);
        return;
      } finally {
        saving = false;
      }
    }
  }

  /** Без названия проект не записать, и вместе с ним застряли бы остальные правки. */
  function keepName(): void {
    if (project && project.name.trim() === '') project.name = (JSON.parse(stored) as ProjectInput).name;
  }

  $effect(() => {
    if (text === '' || text === stored || !project?.name.trim()) return;
    const timer = setTimeout(() => void flush(), 600);
    return () => clearTimeout(timer);
  });

  onDestroy(() => {
    keepName();
    trackSave(flush());
  });

  /** Берёт проект с диска ядра вместо того, что на экране. */
  const reload = () =>
    run(async () => {
      projects = await getProjects();
      const found = projects.find((item) => item.id === id);
      missing = !found;
      if (found) show(found);
    });

  function show(found: LabProject): void {
    stored = JSON.stringify(toInput(found));
    base = found.updated_at;
    conflict = false;
    saveError = null;
    project = found;
  }

  // Правка с другого устройства видна сразу, если здесь нечего терять.
  $effect(() => {
    if (revision('lab') === 0) return;
    untrack(() => {
      void loadNotes();
      if (!project || saving) return;
      void getProjects().then((all) => {
        const found = all.find((item) => item.id === id);
        if (found && found.updated_at !== base && !saving && text === stored) show(found);
      }, () => {});
    });
  });

  const loadFiles = () =>
    run(async () => {
      view = await getProjectFiles(id);
    });

  const loadNotes = () =>
    run(async () => {
      notes = await getNotes({ projectId: id });
    });

  async function changeFolder(folder: string): Promise<void> {
    if (!project || folder === project.details.folder) return;
    project.details.folder = folder;
    changingFolder = false;
    await flush();
    await loadFiles();
    if (project && view?.exists) project.details = guessRoles(project.details, view.files);
  }

  function move(index: number, by: number): void {
    if (!project) return;
    const [step] = project.details.steps.splice(index, 1);
    if (step) project.details.steps.splice(index + by, 0, step);
  }

  /** Новая строка сразу готова к вводу. */
  function add(section: 'steps' | 'wires' | 'parts', event: Event): void {
    if (!project) return;
    const { steps, wires, parts } = project.details;
    if (section === 'steps') steps.push({ text: '', done: false, image: '' });
    else if (section === 'wires') wires.push({ from: '', to: '', color: '#d92d20', note: '' });
    else parts.push({ name: '', qty: 1, note: '', have: false });
    const panel = (event.currentTarget as HTMLElement).closest('.lab-panel');
    requestAnimationFrame(() => panel?.querySelector<HTMLElement>('.rows > :last-child [data-first]')?.focus());
  }

  function size(bytes: number): string {
    return bytes < 1_048_576
      ? `${formatNumber(Math.max(1, Math.round(bytes / 1024)), locale)} ${t('lab.unit.kb')}`
      : `${formatNumber(Math.round(bytes / 104_857.6) / 10, locale)} ${t('lab.unit.mb')}`;
  }

  async function remove(): Promise<void> {
    removing = false;
    await run(async () => {
      await removeProject(id);
      removed = true;
      window.location.hash = '#/lab';
    });
  }

  onMount(() => {
    const stop = startPrinterStream();
    void run(async () => {
      await savesDone();
      const [all, page] = await Promise.all([getProjects(), getSpools()]);
      projects = all;
      spools = page.items;
      const found = all.find((item) => item.id === id);
      if (!found) {
        missing = true;
        return;
      }
      show(found);
      await Promise.all([loadFiles(), loadNotes()]);
    });
    // Файлы меняют в проводнике и слайсере: вернулись в окно — список свежий.
    const onFocus = () => project && void loadFiles();
    window.addEventListener('focus', onFocus);
    return () => {
      stop();
      window.removeEventListener('focus', onFocus);
    };
  });
</script>

<div class="pp-page" onfocusout={() => project?.name.trim() && void flush()}>
  <div class="top">
    <a class="back" href="#/lab"><Icon name="back" />{t('lab.back')}</a>
    {#if project}
      <span class="lab-hint" role="status">
        {#if saveError}
          <span class="lab-error">{t('lab.unsaved')}: {saveError}</span>
          <Button onclick={() => void (conflict ? reload() : flush())}>{t(conflict ? 'lab.reload' : 'lab.retry')}</Button>
        {:else}
          {saving || text !== stored ? t('lab.saving') : t('lab.saved')}
        {/if}
      </span>
    {/if}
  </div>

  {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
  {#if missing}<p class="lab-hint">{t('lab.notFound')}</p>{/if}

  {#if project}
    <header class="lab-panel hero">
      <div class="hero__cover">
        <LabImage projectId={id} path={project.details.cover} seed={project.name} />
        {#if images.length > 0}
          <select class="lab-input" bind:value={project.details.cover} aria-label={t('lab.cover')}>
            <option value="">{t('lab.cover.none')}</option>
            {#each images as image (image.path)}<option value={image.path}>{image.path}</option>{/each}
          </select>
        {/if}
      </div>
      <div class="hero__body">
        <h1 class="lab-sr">{project.name}</h1>
        <input class="lab-input lab-input--quiet name" bind:value={project.name} maxlength="200" onblur={keepName} aria-label={t('lab.field.name')} />
        <textarea
          class="lab-input lab-input--quiet about"
          rows="2"
          maxlength="4000"
          bind:value={project.description}
          placeholder={t('lab.description.placeholder')}
          aria-label={t('lab.field.description')}
        ></textarea>
        <div class="lab-row meta">
          <div class="lab-tabs" role="radiogroup" aria-label={t('lab.field.status')}>
            {#each STATUSES as status (status)}
              <button type="button" role="radio" aria-checked={project.status === status} onclick={() => project && (project.status = status)}
                >{t(`lab.status.${status}`)}</button
              >
            {/each}
          </div>
          <label class="due">{t('lab.field.due')}<input class="lab-input" type="date" bind:value={project.due_date} /></label>
          <input
            class="lab-input lab-input--quiet"
            value={project.tags.join(', ')}
            placeholder={t('lab.tags.placeholder')}
            aria-label={t('lab.field.tags')}
            onchange={(event) => project && (project.tags = list(event.currentTarget.value, /,/))}
          />
        </div>
        <div class="path">
          {#if device.phone}
            <!-- Папка лежит на компьютере: с телефона её видно, но не открыть. -->
            {#if project.details.folder}<span class="path__text">{project.details.folder}</span>{/if}
          {:else if project.details.folder && !changingFolder}
            <Button variant="solid" disabled={view?.exists === false} onclick={() => run(() => openProject(id))}>
              <Icon name="folder" />{t('lab.folder.open')}
            </Button>
            <button type="button" class="path__text" title={t('lab.folder.pick')} onclick={() => (changingFolder = true)}>{project.details.folder}</button>
          {:else}
            <FolderField value={project.details.folder} onchange={(folder) => void changeFolder(folder)} />
          {/if}
        </div>
        {#if project.details.folder && view?.exists === false}<p class="lab-error" role="alert">{t('lab.folder.missing')}</p>{/if}
      </div>
    </header>

    <div class="layout">
      <div class="main">
      <section class="lab-panel" aria-labelledby="lab-assembly">
        <div class="lab-panel__head">
          <h2 id="lab-assembly">{t('lab.assembly')}</h2>
          {#if steps.length > 0}
            <span class="lab-hint">{t('lab.done', { done: steps.filter((step) => step.done).length, total: steps.length })}</span>
          {/if}
        </div>
        <Scheme
          projectId={id}
          label={t('lab.assembly.scheme')}
          path={project.details.assembly_file}
          {files}
          onchange={(path) => project && (project.details.assembly_file = path)}
          onopen={device.phone ? undefined : (path) => run(() => openProject(id, path))}
        />
        {#if steps.length === 0}<p class="lab-hint">{t('lab.assembly.empty')}</p>{/if}
        <ol class="rows">
          {#each project.details.steps as step, index (index)}
            <li class="step" class:done={step.done}>
              <label class="number"><input type="checkbox" bind:checked={step.done} aria-label={`${index + 1}`} /><span>{index + 1}</span></label>
              <div class="step__body">
                <textarea
                  class="lab-input lab-input--quiet"
                  data-first
                  rows="1"
                  maxlength="1000"
                  bind:value={step.text}
                  placeholder={t('lab.assembly.placeholder')}
                  aria-label={`${t('lab.assembly')} ${index + 1}`}
                ></textarea>
                {#if step.image && isImage(step.image)}
                  <div class="step__image"><LabImage projectId={id} path={step.image} alt={step.text} fit="contain" /></div>
                {/if}
              </div>
              <div class="tools">
                {#if images.length > 0}
                  <span class="lab-icon pickimage" title={t('lab.step.image')}>
                    <Icon name="image" />
                    <select bind:value={step.image} aria-label={t('lab.step.image')}>
                      <option value="">{t('lab.scheme.none')}</option>
                      {#each images as image (image.path)}<option value={image.path}>{image.path}</option>{/each}
                    </select>
                  </span>
                {/if}
                <button type="button" class="lab-icon" disabled={index === 0} aria-label={t('lab.step.up')} onclick={() => move(index, -1)}><Icon name="up" /></button>
                <button type="button" class="lab-icon" disabled={index === steps.length - 1} aria-label={t('lab.step.down')} onclick={() => move(index, 1)}><Icon name="down" /></button>
                <button type="button" class="lab-icon" aria-label={t('lab.remove')} onclick={() => project?.details.steps.splice(index, 1)}><Icon name="close" size={15} /></button>
              </div>
            </li>
          {/each}
        </ol>
        <Button onclick={(event) => add('steps', event)}>{t('lab.assembly.add')}</Button>
      </section>

      <div class="column">
        <section class="lab-panel" aria-labelledby="lab-wiring">
          <div class="lab-panel__head"><h2 id="lab-wiring">{t('lab.wiring')}</h2></div>
          <Scheme
            projectId={id}
            label={t('lab.wiring.scheme')}
            path={project.details.wiring_file}
            {files}
            onchange={(path) => project && (project.details.wiring_file = path)}
            onopen={device.phone ? undefined : (path) => run(() => openProject(id, path))}
          />
          {#if project.details.wires.length === 0}<p class="lab-hint">{t('lab.wiring.empty')}</p>{/if}
          <div class="rows">
            {#each project.details.wires as wire, index (index)}
              <div class="wire">
                <input class="lab-input lab-input--quiet" data-first bind:value={wire.from} maxlength="120" placeholder={t('lab.wiring.from')} aria-label={t('lab.wiring.from')} />
                <label class="cable" style:--wire={wire.color || 'var(--pp-ink-muted)'} title={t('lab.wiring.color')}>
                  <input
                    type="color"
                    value={wire.color || '#808080'}
                    aria-label={t('lab.wiring.color')}
                    oninput={(event) => (wire.color = event.currentTarget.value)}
                  />
                </label>
                <input class="lab-input lab-input--quiet" bind:value={wire.to} maxlength="120" placeholder={t('lab.wiring.to')} aria-label={t('lab.wiring.to')} />
                <input class="lab-input lab-input--quiet soft" bind:value={wire.note} maxlength="200" placeholder={t('lab.wiring.note')} aria-label={t('lab.wiring.note')} />
                <button type="button" class="lab-icon" aria-label={t('lab.remove')} onclick={() => project?.details.wires.splice(index, 1)}><Icon name="close" size={15} /></button>
              </div>
            {/each}
          </div>
          <Button onclick={(event) => add('wires', event)}>{t('lab.wiring.add')}</Button>
        </section>

        <section class="lab-panel" aria-labelledby="lab-parts">
          <div class="lab-panel__head">
            <h2 id="lab-parts">{t('lab.parts')}</h2>
            {#if parts.length > 0}
              <span class="lab-hint">{t('lab.done', { done: parts.filter((part) => part.have).length, total: parts.length })}</span>
            {/if}
          </div>
          {#if parts.length === 0}<p class="lab-hint">{t('lab.parts.empty')}</p>{/if}
          <div class="rows">
            {#each project.details.parts as part, index (index)}
              <div class="part" class:done={part.have}>
                <input type="checkbox" bind:checked={part.have} title={t('lab.parts.have')} aria-label={`${t('lab.parts.have')}: ${part.name}`} />
                <input class="lab-input lab-input--quiet" data-first bind:value={part.name} maxlength="200" placeholder={t('lab.parts.name')} aria-label={t('lab.parts.name')} />
                <input class="lab-input lab-input--quiet qty" type="number" min="1" max="9999" bind:value={part.qty} aria-label={t('lab.parts.qty')} />
                <input class="lab-input lab-input--quiet soft" bind:value={part.note} maxlength="300" placeholder={t('lab.parts.note')} aria-label={t('lab.parts.note')} />
                <button type="button" class="lab-icon" aria-label={t('lab.remove')} onclick={() => project?.details.parts.splice(index, 1)}><Icon name="close" size={15} /></button>
              </div>
            {/each}
          </div>
          <Button onclick={(event) => add('parts', event)}>{t('lab.parts.add')}</Button>
        </section>
      </div>
      </div>

      <aside class="column side">
        <section class="lab-panel" aria-labelledby="lab-files">
          <div class="lab-panel__head">
            <h2 id="lab-files">{t('lab.files')}</h2>
            <button type="button" class="lab-icon" title={t('lab.folder.refresh')} aria-label={t('lab.folder.refresh')} onclick={() => void loadFiles()}><Icon name="refresh" /></button>
          </div>
          {#if !project.details.folder}
            <p class="lab-hint">{t('lab.folder.none')}</p>
          {:else if view?.exists && files.length === 0}
            <p class="lab-hint">{t('lab.folder.empty')}</p>
          {/if}
          <div class="files">
            {#each GROUPS as group (group)}
              {@const items = files.filter((file) => file.kind === group)}
              {#if items.length > 0}
                <h3>{t(`lab.files.${group}`)}</h3>
                {#each items as file (file.path)}
                  <button type="button" class="file" disabled={device.phone} title={file.path} onclick={() => run(() => openProject(id, file.path))}>
                    <Icon name={file.kind} /><span>{fileName(file.path)}</span><small>{size(file.size)}</small>
                  </button>
                {/each}
              {/if}
            {/each}
          </div>
          {#if view?.truncated}<p class="lab-hint">{t('lab.folder.truncated', { count: files.length })}</p>{/if}
          {#if project.files.length > 0}
            <h3>{t('lab.files.old')}</h3>
            {#each project.files as path (path)}<p class="lab-hint old">{path}</p>{/each}
          {/if}
        </section>

        <section class="lab-panel" aria-labelledby="lab-records">
          <div class="lab-panel__head"><h2 id="lab-records">{t('lab.records')}</h2></div>
          {#if notes.length === 0}<p class="lab-hint">{t('lab.records.empty')}</p>{/if}
          <div class="records">
            {#each notes as note (note.id)}<NoteCard {note} onopen={() => (editing = note)} />{/each}
          </div>
          <div class="lab-row">
            <Button onclick={() => (editing = blankNote('note', id))}>{t('lab.add.note')}</Button>
            <Button onclick={() => (editing = blankNote('experiment', id))}>{t('lab.add.experiment')}</Button>
          </div>
        </section>

        <section class="lab-panel" aria-labelledby="lab-materials">
          <div class="lab-panel__head"><h2 id="lab-materials">{t('lab.materials')}</h2></div>
          {#each project.spool_ids as spoolId, index (spoolId)}
            {@const spool = spools.find((item) => item.id === spoolId)}
            <div class="spool">
              <span class="lab-swatch" style:background={spool?.color_hex}></span>
              <span>{spool ? spoolName(spool) : t('common.unknown')}</span>
              <button type="button" class="lab-icon" aria-label={t('lab.remove')} onclick={() => project?.spool_ids.splice(index, 1)}><Icon name="close" size={15} /></button>
            </div>
          {/each}
          {#if project.spool_ids.length > 0}
            <p class="lab-hint" title={t('lab.totals.hint')}>
              {t('lab.totals', { used: formatNumber(project.totals.used_g, locale), remaining: formatNumber(project.totals.remaining_g, locale) })}{#each project.totals.spent as money (money.currency)}{` · ${formatMoney(money.amount_minor, money.currency, locale)}`}{/each}
            </p>
          {:else}
            <p class="lab-hint">{t('lab.materials.empty')}</p>
          {/if}
          <select
            class="lab-input"
            aria-label={t('lab.materials.add')}
            onchange={(event) => {
              if (event.currentTarget.value) project?.spool_ids.push(event.currentTarget.value);
              event.currentTarget.value = '';
            }}
          >
            <option value="">{t('lab.materials.add')}</option>
            {#each spools.filter((spool) => !project?.spool_ids.includes(spool.id)) as spool (spool.id)}
              <option value={spool.id}>{spoolName(spool)}</option>
            {/each}
          </select>
        </section>

        <div><Button onclick={() => (removing = true)}>{t('lab.remove')}</Button></div>
      </aside>
    </div>
  {/if}
</div>

{#if editing}
  <NoteDialog note={editing} {projects} {spools} onclose={() => (editing = null)} onsaved={() => void loadNotes()} />
{/if}

{#if removing && project}
  <ConfirmDialog
    title={t('lab.removeTitle', { name: project.name })}
    message={t('lab.removeProjectHint')}
    confirmLabel={t('lab.remove')}
    onconfirm={() => void remove()}
    oncancel={() => (removing = false)}
  />
{/if}

<style>
  /* Состояние записи видно и внизу длинной страницы. */
  .top {
    position: sticky;
    top: var(--pp-space-3);
    z-index: 20;
    pointer-events: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-4);
    min-height: 32px;
  }

  .top > * {
    padding: 5px 12px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-control);
    background: var(--pp-surface-opaque, var(--pp-surface));
    pointer-events: auto;
  }

  .top > [role='status'] {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .back {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--pp-ink-soft);
    font-size: 14px;
  }

  .back:hover {
    color: var(--pp-ink);
  }

  .hero {
    display: grid;
    grid-template-columns: minmax(240px, 30%) minmax(0, 1fr);
    padding: 0;
    overflow: hidden;
  }

  .hero__cover {
    position: relative;
    min-height: 270px;
  }

  .hero__cover > :global(img),
  .hero__cover > :global(svg) {
    position: absolute;
    inset: 0;
  }

  .hero__cover select {
    position: absolute;
    left: 12px;
    bottom: 12px;
    width: auto;
    max-width: calc(100% - 24px);
    opacity: 0;
    transition: opacity 160ms var(--pp-ease);
  }

  .hero__cover:is(:hover, :focus-within) select {
    opacity: 1;
  }

  .hero__body {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    padding: var(--pp-space-5) var(--pp-space-6);
  }

  .hero__body > * {
    flex: none;
  }

  .name {
    padding: 2px 10px;
    font-size: clamp(24px, 2.2vw, 34px);
    font-weight: 600;
    letter-spacing: var(--pp-tracking-tight);
  }

  .about {
    max-width: 90ch;
    font-size: 15px;
  }

  .meta {
    padding-left: 10px;
  }

  .meta > .lab-input {
    flex: 1 1 200px;
  }

  .path > :global(button) {
    flex: none;
    white-space: nowrap;
  }

  .due {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--pp-ink-soft);
    font-size: 13px;
  }

  .path {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    margin-top: auto;
    padding: var(--pp-space-3) 0 0 10px;
  }

  .path > :global(.lab-row) {
    flex: 1;
  }

  .path__text.path__text {
    flex: 0 1 auto;
    min-width: 0;
    white-space: normal;
    color: var(--pp-ink-soft);
    font-size: 13px;
    text-align: left;
    overflow-wrap: anywhere;
  }

  .path__text:hover {
    color: var(--pp-ink);
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .layout,
  .main {
    display: grid;
    gap: var(--pp-space-5);
    align-items: start;
  }

  .column {
    display: grid;
    gap: var(--pp-space-5);
    min-width: 0;
  }

  @media (min-width: 1180px) {
    .layout {
      grid-template-columns: minmax(0, 1fr) 360px;
    }
  }

  @media (min-width: 1750px) {
    .main {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
  }

  .rows {
    display: grid;
    margin-bottom: var(--pp-space-4);
    list-style: none;
  }

  .rows > * {
    border-top: 1px solid var(--pp-line);
  }

  .lab-panel > .lab-hint {
    margin-bottom: var(--pp-space-4);
  }

  .step {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: start;
    gap: 10px;
    padding: 10px 0;
  }

  .number {
    position: relative;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    margin-top: 3px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }

  .number input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }

  .number:has(:focus-visible) {
    outline: 2px solid var(--pp-accent);
    outline-offset: 2px;
  }

  .step.done .number {
    border-color: var(--pp-accent);
    background: var(--pp-accent);
    color: var(--pp-accent-ink);
  }

  .done :is(textarea, .lab-input[data-first]) {
    color: var(--pp-ink-muted);
  }

  .step__image {
    height: 180px;
    margin: 8px 10px 4px;
    overflow: hidden;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: #fff;
  }

  .tools {
    display: flex;
    margin-top: 4px;
    opacity: 0.45;
    transition: opacity 140ms var(--pp-ease);
  }

  .step:is(:hover, :focus-within) .tools {
    opacity: 1;
  }

  .pickimage {
    position: relative;
  }

  .pickimage select {
    position: absolute;
    inset: 0;
    width: 100%;
    opacity: 0;
    cursor: pointer;
  }

  .pickimage:focus-within {
    outline: 2px solid var(--pp-accent);
  }

  .wire,
  .part {
    display: grid;
    align-items: center;
    gap: 0 6px;
    padding: 5px 0 7px;
  }

  /* Крестик, галочка и количество — по центру всей записи, а не первой строки. */
  .wire > .lab-icon,
  .part > :is(.lab-icon, [type='checkbox'], .qty) {
    grid-row: 1 / 3;
  }

  .wire > .lab-icon,
  .part > .lab-icon {
    grid-column: 4;
  }

  .wire :not(.soft).lab-input,
  .part :not(.soft).lab-input {
    padding-block: 4px;
  }

  .wire {
    grid-template-columns: minmax(0, 1fr) 56px minmax(0, 1fr) auto;
  }

  .wire .soft {
    grid-row: 2;
    grid-column: 1 / 4;
    padding-block: 3px;
    font-size: 13px;
  }

  .part {
    grid-template-columns: auto minmax(0, 1fr) 68px auto;
  }

  .part .soft {
    grid-row: 2;
    grid-column: 2;
    padding-block: 3px;
    font-size: 13px;
  }

  .qty {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .soft {
    color: var(--pp-ink-soft);
  }

  /* Провод: линия своего цвета с клеммами; нажатие меняет цвет. */
  .cable {
    position: relative;
    display: block;
    height: 28px;
    cursor: pointer;
  }

  .cable::before,
  .cable::after {
    content: '';
    position: absolute;
    top: 50%;
    translate: 0 -50%;
  }

  .cable::before {
    left: 0;
    right: 0;
    height: 12px;
    background:
      radial-gradient(circle at 6px 50%, var(--wire) 5px, transparent 5.5px),
      radial-gradient(circle at calc(100% - 6px) 50%, var(--wire) 5px, transparent 5.5px);
  }

  .cable::after {
    left: 6px;
    right: 6px;
    height: 4px;
    border-radius: 2px;
    background: var(--wire);
  }

  /* Светлый контур: чёрный провод виден и на тёмной карточке. */
  .cable::before {
    filter: drop-shadow(0 0 0.5px var(--pp-ink-muted)) drop-shadow(0 0 0.5px var(--pp-ink-muted));
  }

  .cable::after {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--pp-ink-muted) 60%, transparent);
  }

  .cable input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    cursor: pointer;
  }

  .cable:focus-within {
    outline: 2px solid var(--pp-accent);
    border-radius: 4px;
  }

  h3 {
    margin: var(--pp-space-4) 0 4px;
    color: var(--pp-ink-muted);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0;
  }

  .files {
    max-height: 520px;
    margin: 0 -8px;
    padding: 0 8px;
    overflow-y: auto;
  }

  .files > h3:first-child {
    margin-top: 0;
  }

  .file {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 8px;
    border-radius: var(--pp-radius-control);
    font-size: 14px;
    text-align: left;
  }

  .file:hover {
    background: var(--pp-surface-2);
  }

  .file span {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .file small {
    color: var(--pp-ink-muted);
    white-space: nowrap;
  }

  .old {
    overflow-wrap: anywhere;
  }

  .records {
    display: grid;
    gap: var(--pp-space-3);
    margin-bottom: var(--pp-space-4);
  }

  .records:empty {
    display: none;
  }

  .spool {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    font-size: 14px;
  }

  .spool span:nth-child(2) {
    flex: 1;
    min-width: 0;
  }

  @media (max-width: 900px) {
    .hero {
      grid-template-columns: 1fr;
    }
  }
</style>
