<script lang="ts">
  /** Проект лаборатории. Правится на месте и сохраняется сам. */
  import { onDestroy, onMount, untrack } from 'svelte';

  import { labHref } from '$app/router';
  import type { FolderView, FoundPlate, ItemCount, LabNote, LabProject, NoteInput, ProjectFile, ProjectInput, ProjectStatus, Usage } from '$lib/api/client';
  import { copyProject, findPlates, getNotes, getProjectFiles, getProjects, getSpools, openProject, removeProject, saveProject } from '$lib/api/client';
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
  import PrintInbox from '$lib/lab/PrintInbox.svelte';
  import Model3D from '$lib/lab/Model3D.svelte';
  import Parts from '$lib/lab/Parts.svelte';
  import ProjectPrints from '$lib/lab/ProjectPrints.svelte';
  import Scheme from '$lib/lab/Scheme.svelte';
  import ShopLink from '$lib/lab/ShopLink.svelte';
  import { spoolName } from '$lib/lab/labels';
  import { blankNote, errorText, fileName, guessRoles, isImage, savesDone, toInput, trackSave } from '$lib/lab/model';
  import {
    allPrinted,
    itemImage,
    lacking,
    MAX_OWNED,
    needed,
    owned,
    planSummary,
    printed,
    refreshPlates,
    shopUrl,
    timeText,
    uncount,
    weightText,
    whole,
  } from '$lib/lab/plan';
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
  const TABS = ['parts', 'model', 'assembly', 'buy', 'prints', 'files'] as const;
  const locale = $derived(settingsState.values.locale as LocaleCode);

  let tab = $state<(typeof TABS)[number]>('parts');
  let adding = $state(false);
  let found = $state.raw<FoundPlate[]>([]);
  /** Пустую электрику показываем, только когда её попросили. */
  let wiring = $state(false);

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
  /** Папка, которую ядро уже прочитало. */
  let folder = $state('');
  let copying = $state(false);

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
  const sets = $derived(whole(project?.plan.sets, 1));
  const total = $derived(project ? printed(project.progress) : { done: 0, need: 0 });
  const hasWiring = $derived(wiring || (project !== null && (project.details.wires.length > 0 || project.details.wiring_file !== '')));
  const before = $derived(project?.plan.items.some((item) => item.have > 0) ?? false);
  const cover = $derived.by((): { path: string; plate?: number | null } => {
    if (!project || project.details.cover) return { path: project?.details.cover ?? '' };
    return project.plan.items.map((item) => itemImage(project!.plan, item)).find(({ path }) => path !== '') ?? { path: '' };
  });
  const badges = $derived<Partial<Record<(typeof TABS)[number], string>>>({
    parts: total.need > 0 ? `${total.done}/${total.need}` : '',
    assembly: steps.length > 0 ? `${steps.filter((step) => step.done).length}/${steps.length}` : '',
    buy: parts.length > 0 ? `${parts.filter((part) => lacking(part, sets) === 0).length}/${parts.length}` : '',
    prints: project && project.totals.prints > 0 ? String(project.totals.prints) : '',
  });
  const text = $derived(project ? JSON.stringify(toInput(project)) : '');
  const printing = $derived(project?.progress.plates.some((plate) => plate.running !== null) ?? false);
  const finished = $derived(
    project !== null &&
      (project.status === 'active' || project.status === 'idea') &&
      allPrinted(project.progress) &&
      steps.every((step) => step.done),
  );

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
      if (sent === stored) {
        saveError = null;
        return;
      }
      saving = true;
      try {
        const saved = await saveProject(JSON.parse(sent) as ProjectInput, id, base);
        base = saved.updated_at;
        stored = sent;
        saveError = null;
        updateComputed(saved);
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

  /** Готовность и итоги считает ядро; набранное на экране при этом не меняется. */
  function updateComputed({ totals, progress, materials, missing }: LabProject): void {
    if (project) Object.assign(project, { totals, progress, materials, missing });
  }

  /** `true` — ядро знает всё, что набрано на экране. */
  async function settled(): Promise<boolean> {
    keepName();
    await flush();
    return saveError === null;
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

  let asked = 0;

  /**
   * Правка с другого устройства видна сразу, если здесь нечего терять.
   * Привязка печати время правки не меняет, поэтому расчёты берутся всегда.
   */
  async function refresh(): Promise<void> {
    if (!project || saving) return;
    const [mine, before] = [++asked, base];
    const all = await getProjects().catch(() => null);
    const found = all?.find((item) => item.id === id);
    // Пока ждали, проект записали: этот ответ старше экрана.
    if (!found || mine !== asked || saving || base !== before) return;
    if (found.updated_at !== base && text === stored) show(found);
    else updateComputed(found);
  }

  $effect(() => {
    if (revision('lab') + revision('history') > 0) untrack(() => void refresh());
  });

  $effect(() => {
    if (revision('lab') > 0) untrack(() => void loadNotes());
  });

  // Проценты идущей печати отдельным изменением не приходят.
  $effect(() => {
    if (!printing) return;
    const timer = setInterval(() => void refresh(), 30_000);
    return () => clearInterval(timer);
  });

  const loadFiles = () =>
    run(async () => {
      const path = project?.details.folder ?? '';
      const [next, plates] = await Promise.all([getProjectFiles(id), path ? findPlates(id).catch(() => []) : []]);
      view = next;
      found = plates;
      folder = path;
      // Файл нарезали заново: вес и время пластин берутся из него.
      if (project) project.plan = refreshPlates(project.plan, plates);
    });

  /** Старую печать привязали, а её детали уже отмечены руками. */
  function counted(made: ItemCount[]): void {
    if (project) project.plan = uncount(project.plan, made);
  }

  function moneyText(money: Usage['spent']): string {
    return money.map(({ amount_minor, currency }) => formatMoney(amount_minor, currency, locale)).join(' + ');
  }

  async function copy(): Promise<void> {
    if (copying) return;
    copying = true;
    await run(async () => {
      if (!(await settled()) || !project) return;
      const { id: next } = await copyProject(id, t('lab.copy.name', { name: project.name }).slice(0, 120));
      window.location.hash = labHref(next);
    });
    copying = false;
  }

  function usage({ used_g, seconds, spent }: Usage, partial: boolean): string {
    return [
      used_g > 0 || !partial ? weightText(used_g, locale) : t('lab.print.weight.unknown'),
      timeText(seconds),
      spent.length > 0
        ? moneyText(spent)
        : partial && t('lab.results.noPrice'),
    ]
      .filter(Boolean)
      .join(' · ');
  }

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
    else parts.push({ name: '', qty: 1, note: '', have: false, have_qty: 0, url: '' });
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

{#snippet actions()}
  <div class="actions">
    <Button variant="accent" disabled={copying} title={t('lab.copy.hint')} onclick={() => void copy()}>{t('lab.copy')}</Button>
    <Button variant="danger" onclick={() => (removing = true)}>{t('lab.remove')}</Button>
  </div>
{/snippet}

<div class="pp-page" onfocusout={() => project?.name.trim() && void flush()}>
  <div class="top">
    <a class="back" href="#/lab"><Icon name="back" /><span class="back__text">{t('lab.back')}</span></a>
    {#if project}
      <span class="where">{project.name}</span>
      <span class="state" class:quiet={!saveError && !saving && text === stored} role="status">
        {#if saveError}
          <span class="lab-error">{t('lab.unsaved')}: {saveError}</span>
          <Button onclick={() => void (conflict ? reload() : flush())}>{t(conflict ? 'lab.reload' : 'lab.retry')}</Button>
        {:else}
          {saving || text !== stored ? t('lab.saving') : t('lab.saved')}
        {/if}
      </span>
      {@render actions()}
    {/if}
  </div>

  {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
  {#if missing}<p class="lab-hint">{t('lab.notFound')}</p>{/if}

  {#if project}
    <header class="lab-panel hero">
      <div class="hero__cover">
        <LabImage projectId={id} path={cover.path} plate={cover.plate} seed={project.name} fit={project.details.cover ? 'cover' : 'contain'} />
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
            <button type="button" class="path__text" title={`${project.details.folder}\n${t('lab.folder.pick')}`} onclick={() => (changingFolder = true)}>{project.details.folder}</button>
          {:else}
            <FolderField value={project.details.folder} onchange={(folder) => void changeFolder(folder)} />
          {/if}
        </div>
        {#if project.details.folder && view?.exists === false}<p class="lab-error" role="alert">{t('lab.folder.missing')}</p>{/if}
      </div>
      {#if total.need > 0}
        <dl class="stats">
          <div class="stats__main">
            <dt>{t('lab.stat.ready')}</dt>
            <dd>{Math.floor((total.done / total.need) * 100)}%</dd>
            <span class="lab-bar" aria-hidden="true"><i style:--share={total.done / total.need}></i></span>
          </div>
          <div><dt>{t('lab.stat.parts')}</dt><dd>{total.done} <small>{t('lab.of', { total: total.need })}</small></dd></div>
          <div>
            <dt>{t('lab.stat.time')}</dt>
            <dd title={planSummary(project.progress)}>{project.progress.prints_left === 0 || project.progress.seconds_left === null ? '—' : timeText(project.progress.seconds_left)}</dd>
          </div>
          <div>
            <dt>{t('lab.stat.plastic')}</dt>
            <dd>{project.materials.length > 0 ? weightText(project.materials.reduce((sum, check) => sum + check.need_g, 0), locale) : '—'}</dd>
          </div>
          <div><dt>{t('lab.stat.spent')}</dt><dd>{moneyText(project.totals.spent) || '—'}</dd></div>
        </dl>
      {/if}
    </header>

    {#if finished}
      <div class="lab-panel lab-row" role="status">
        <span class="grow">{t(steps.length > 0 ? 'lab.finished' : 'lab.finished.noSteps')}</span>
        <Button onclick={() => project && (project.status = 'done')}>{t('lab.finished.accept')}</Button>
      </div>
    {/if}

    <PrintInbox projects={[project]} projectId={id} />

    <div class="lab-tabs sections" role="tablist" aria-label={t('lab.sections')}>
      {#each TABS as name (name)}
        <button type="button" role="tab" id={`lab-tab-${name}`} aria-selected={tab === name} aria-controls="lab-section" onclick={() => (tab = name)}
          >{t(`lab.tab.${name}`)}{#if badges[name]}<small>{badges[name]}</small>{/if}</button
        >
      {/each}
    </div>

    <div class="section" id="lab-section" role="tabpanel" aria-labelledby={`lab-tab-${tab}`}>
    {#if tab === 'parts'}
      <Parts
        projectId={id}
        {folder}
        bind:plan={project.plan}
        bind:hidden={() => project?.details.hidden ?? [], (hidden) => project && (project.details.hidden = hidden)}
        bind:adding
        computed={project}
        {spools}
        {found}
        files={files.map((file) => file.path)}
        onfolder={device.phone ? undefined : (path) => void changeFolder(path)}
      />
    {:else if tab === 'model'}
      <Model3D
        projectId={id}
        plan={project.plan}
        progress={project.progress}
        bind:scene={() => project?.details.scene ?? [], (scene) => project && (project.details.scene = scene)}
        onadd={() => {
          tab = 'parts';
          adding = true;
        }}
      />
    {:else if tab === 'assembly'}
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

      {#if !hasWiring}
        <div class="lab-row"><Button onclick={() => (wiring = true)}>{t('lab.wiring.show')}</Button></div>
      {:else}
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

      {/if}
    {:else if tab === 'buy'}
        <section class="lab-panel" aria-labelledby="lab-parts">
          <div class="lab-panel__head">
            <h2 id="lab-parts">{t('lab.parts')}</h2>
            {#if parts.length > 0}
              <span class="lab-hint">{t('lab.done', { done: parts.filter((part) => lacking(part, sets) === 0).length, total: parts.length })}</span>
            {/if}
          </div>
          {#if parts.length === 0}<p class="lab-hint">{t('lab.parts.empty')}</p>{/if}
          <div class="rows">
            {#each project.details.parts as part, index (index)}
              {@const complete = lacking(part, sets) === 0}
              <div class="part" class:done={complete}>
                <label class="lab-check" title={t('lab.parts.have')}>
                  <input
                    type="checkbox"
                    checked={complete}
                    aria-label={`${t('lab.parts.have')}: ${part.name}`}
                    onchange={(event) => (part.have_qty = event.currentTarget.checked ? needed(part, sets) : 0)}
                  />
                </label>
                <input class="lab-input lab-input--quiet" data-first bind:value={part.name} maxlength="200" placeholder={t('lab.parts.name')} aria-label={t('lab.parts.name')} />
                <button type="button" class="lab-icon" aria-label={`${t('lab.remove')}: ${part.name}`} onclick={() => project?.details.parts.splice(index, 1)}><Icon name="close" size={15} /></button>
                <div class="part__more">
                  <label class="lab-count"
                    >{t('lab.parts.owned')}<input
                      class="lab-input"
                      type="number"
                      min="0"
                      inputmode="numeric"
                      value={owned(part, sets)}
                      onchange={(event) => {
                        part.have_qty = whole(event.currentTarget.value, 0, MAX_OWNED);
                        event.currentTarget.value = String(part.have_qty);
                      }}
                    /></label
                  >
                  <label class="lab-count"
                    >{t('lab.parts.of')}<input class="lab-input" type="number" min="1" max="9999" inputmode="numeric" bind:value={part.qty} aria-label={t('lab.parts.qty')} />{sets > 1
                      ? `× ${sets} = ${needed(part, sets)}`
                      : ''}</label
                  >
                  <input class="lab-input lab-input--quiet soft" bind:value={part.note} maxlength="300" placeholder={t('lab.parts.note')} aria-label={t('lab.parts.note')} />
                  <input
                    class="lab-input lab-input--quiet soft"
                    type="url"
                    value={part.url}
                    maxlength="490"
                    placeholder={t('lab.parts.url')}
                    aria-label={t('lab.parts.url')}
                    onchange={(event) => {
                      part.url = shopUrl(event.currentTarget.value);
                      event.currentTarget.value = part.url;
                    }}
                  />
                  {#if part.url}<ShopLink url={part.url} />{/if}
                </div>
              </div>
            {/each}
          </div>
          <Button onclick={(event) => add('parts', event)}>{t('lab.parts.add')}</Button>
        </section>
    {:else if tab === 'prints'}
      <div class="two">
        <ProjectPrints projectId={id} plan={project.plan} flush={settled} oncounted={counted} />
        <div class="column">
        <section class="lab-panel" aria-labelledby="lab-results">
          <div class="lab-panel__head"><h2 id="lab-results">{t('lab.results')}</h2></div>
          {#if project.totals.prints === 0}
            <p class="lab-hint">{t('lab.results.empty')}</p>
          {:else}
            <dl>
              <div><dt>{t('lab.results.prints')}</dt><dd>{formatNumber(project.totals.prints, locale)}</dd></div>
              <div><dt>{t('lab.results.total')}</dt><dd>{project.totals.estimated ? '≈ ' : ''}{usage(project.totals, project.totals.partial)}</dd></div>
              {#if project.totals.waste.used_g > 0 || project.totals.waste.seconds > 0}
                <div><dt>{t('lab.results.waste')}</dt><dd>{project.totals.estimated ? '≈ ' : ''}{usage(project.totals.waste, project.totals.partial)}</dd></div>
              {/if}
            </dl>
            {#if before}<p class="lab-hint">{t('lab.results.before')}</p>{/if}
            {#if project.totals.partial}<p class="lab-hint">{t('lab.results.partial')}</p>{/if}
            {#if project.totals.estimated}<p class="lab-hint">{t('lab.results.estimated')}</p>{/if}
          {/if}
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
            <p class="lab-hint">{t('lab.materials.left', { weight: weightText(project.totals.remaining_g, locale) })}</p>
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
        </div>
      </div>
    {:else}
      <div class="two">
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
                    {#if /\.(stl|3mf|png|jpe?g|webp)$/i.test(file.path)}
                      <span class="thumb"><LabImage projectId={id} path={file.path} plate={/3mf$/i.test(file.path) ? 1 : undefined} seed={file.path} fit="contain" /></span>
                    {:else}
                      <span class="thumb"><Icon name={file.kind} size={22} /></span>
                    {/if}
                    <span class="file__name">{fileName(file.path)}</span><small>{size(file.size)}</small>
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
      </div>
    {/if}
    </div>

    <footer>{@render actions()}</footer>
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
  /* Цельная полоса от края до края: страница уходит под неё, а не под кнопки. */
  .top {
    position: sticky;
    top: 0;
    z-index: 20;
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    min-height: 56px;
    margin: calc(var(--pp-space-6) * -1) calc(var(--pp-space-6) * -1) 0;
    padding: 8px var(--pp-space-6);
    border-bottom: 1px solid var(--pp-line);
    background: var(--pp-surface-opaque, var(--pp-surface));
  }

  .where {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    font-size: 14px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    min-width: 0;
    color: var(--pp-ink-soft);
    font-size: 13px;
    transition: opacity 400ms var(--pp-ease);
  }

  /* Записано — подпись тихая, глаз за неё не цепляется. */
  .state.quiet {
    opacity: 0.6;
  }

  .actions {
    display: flex;
    flex: none;
    gap: var(--pp-space-3);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    padding-top: var(--pp-space-4);
    border-top: 1px solid var(--pp-line);
  }

  .sections {
    justify-self: start;
    align-self: flex-start;
    max-width: 100%;
    overflow-x: auto;
    flex-wrap: nowrap;
    scrollbar-width: none;
  }

  .sections button {
    display: inline-flex;
    flex: none;
    align-items: baseline;
    gap: 7px;
    padding: 9px 16px;
    font-size: 14px;
    white-space: nowrap;
  }

  .sections small {
    opacity: 0.65;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  .section {
    display: grid;
    gap: var(--pp-space-5);
    min-width: 0;
  }

  .stats {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: minmax(200px, 1.5fr) repeat(4, minmax(0, 1fr));
    gap: 0;
    margin: 0;
    border-top: 1px solid var(--pp-line);
  }

  .stats > div {
    display: grid;
    align-content: start;
    gap: 4px;
    min-width: 0;
    padding: var(--pp-space-4) var(--pp-space-5);
  }

  .stats > div + div {
    border-left: 1px solid var(--pp-line);
  }

  .stats dd {
    font-size: 20px;
    font-variant-numeric: tabular-nums;
    font-weight: 600;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }

  .stats__main dd {
    font-size: 34px;
    line-height: 1;
  }

  .stats small {
    color: var(--pp-ink-muted);
    font-size: 14px;
    font-weight: 400;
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
    background: radial-gradient(65% 75% at 50% 46%, var(--pp-surface-opaque, var(--pp-surface)), var(--pp-surface-2));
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
    overflow: hidden;
    color: var(--pp-ink-soft);
    font-size: 13px;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .path__text:hover {
    color: var(--pp-ink);
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .column,
  .two {
    display: grid;
    gap: var(--pp-space-5);
    align-items: start;
    min-width: 0;
  }

  @media (min-width: 1180px) {
    .two {
      grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr);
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

  /* Крестик — по центру всей записи, а не первой строки. */
  .wire > .lab-icon {
    grid-row: 1 / 3;
    grid-column: 4;
  }

  .wire :not(.soft).lab-input,
  .part > .lab-input {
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
    grid-template-columns: auto minmax(0, 1fr) auto;
  }

  .part > .lab-check {
    justify-content: center;
    min-width: 30px;
  }

  .part__more {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    grid-column: 2 / 4;
    gap: 4px 12px;
    padding-left: 10px;
  }

  .part__more .soft {
    flex: 1 1 140px;
    width: auto;
    padding: 3px 0;
    font-size: 13px;
  }

  .grow {
    flex: 1 1 220px;
    font-size: 15px;
  }

  dl {
    display: grid;
    gap: 10px;
    margin: 0 0 var(--pp-space-3);
    font-size: 14px;
  }

  dt {
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  dd {
    margin: 0;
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
    margin: 0 -8px;
    padding: 0 8px;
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

  .thumb.thumb {
    display: grid;
    flex: none;
    place-items: center;
    width: 52px;
    height: 40px;
    overflow: hidden;
    border-radius: 6px;
    background: var(--pp-surface-2);
  }

  .file:hover {
    background: var(--pp-surface-2);
  }

  .file__name {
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
      grid-template-columns: minmax(0, 1fr);
    }

    .stats {
      grid-template-columns: 1fr 1fr;
    }

    .stats > div + div {
      border-left: 0;
    }

    .stats__main {
      grid-column: 1 / -1;
    }

    .stats > div:not(.stats__main) {
      padding-top: 0;
    }

    .where {
      display: none;
    }
  }

  /* Телефон: одна строка. Второй она становится, только когда запись не удалась. */
  @media (max-width: 620px) {
    .top {
      gap: var(--pp-space-3);
    }

    .top:has(.lab-error) {
      flex-wrap: wrap;
    }

    .state:not(:has(.lab-error)) {
      overflow: hidden;
      flex-wrap: nowrap;
      white-space: nowrap;
    }

    .back__text {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }

    .top .state.quiet {
      visibility: hidden;
    }
  }
</style>
