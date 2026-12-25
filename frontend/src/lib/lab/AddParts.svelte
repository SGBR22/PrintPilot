<script lang="ts">
  /** «Добавить детали»: файлы папки проекта с картинками и галочками. */
  import type { FoundPlate, HiddenFile, PrintPlan } from '$lib/api/client';
  import { pickFiles } from '$lib/api/endpoint';
  import type { LocaleCode } from '$lib/i18n';
  import { t } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import { isDesktopShell } from '$lib/updater/client';

  import FolderField from './FolderField.svelte';
  import Icon from './Icon.svelte';
  import LabImage from './LabImage.svelte';
  import Modal from './Modal.svelte';
  import { errorText } from './model';
  import { newModels, newPlates, plateName, shortName, timeText, weightText } from './plan';

  let {
    projectId,
    folder,
    plan,
    found,
    files,
    hidden,
    onfolder,
    onadd,
    onblank,
    onrestore,
    onclose,
  }: {
    projectId: string;
    folder: string;
    plan: PrintPlan;
    found: FoundPlate[];
    files: string[];
    hidden: HiddenFile[];
    /** Нет на телефоне: папка лежит на компьютере. */
    onfolder?: (folder: string) => void;
    onadd: (plates: FoundPlate[], models: string[]) => void;
    onblank: () => void;
    onrestore: (file: HiddenFile) => void;
    onclose: () => void;
  } = $props();

  interface Row {
    key: string;
    title: string;
    hint: string;
    path: string;
    plate?: number | null;
    found?: FoundPlate;
  }

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const plates = $derived(newPlates(plan, found, hidden));
  const models = $derived(newModels(plan, files, found, hidden));

  function plateRow(plate: FoundPlate): Row {
    const grams = plate.filaments.reduce((sum, filament) => sum + filament.grams, 0);
    return {
      key: `${plate.file}\n${plate.plate ?? 1}`,
      title: plate.name || plateName(plate),
      hint: [plate.name && plateName(plate), plate.sliced && weightText(grams, locale), plate.seconds && timeText(plate.seconds)].filter(Boolean).join(' · '),
      path: plate.file,
      plate: plate.plate,
      found: plate,
    };
  }

  const modelRow = ({ file }: { file: string }): Row => ({ key: file, title: shortName(file), hint: '', path: file });

  const isGcode = (plate: FoundPlate) => plate.sliced || /\.gcode(\.3mf)?$/i.test(plate.file);
  const groups = $derived([
    { id: 'sliced' as const, rows: plates.filter(isGcode).map(plateRow) },
    { id: 'project' as const, rows: plates.filter((plate) => !isGcode(plate)).map(plateRow) },
    { id: 'model' as const, rows: models.filter((model) => !model.printable).map(modelRow) },
    { id: 'covered' as const, rows: models.filter((model) => model.printable).map(modelRow) },
  ]);
  const rows = $derived(groups.flatMap((group) => group.rows));

  let marked = $state<Record<string, boolean>>({});
  let error = $state<string | null>(null);
  const chosen = $derived(rows.filter((row) => marked[row.key]));

  function add(picked: Row[]): void {
    onadd(
      picked.flatMap((row) => row.found ?? []),
      picked.filter((row) => !row.found).map((row) => row.path),
    );
  }

  function toggle(group: Row[]): void {
    const all = group.every((row) => marked[row.key]);
    for (const row of group) marked[row.key] = !all;
  }

  async function browse(): Promise<void> {
    error = null;
    try {
      const picked = await pickFiles(folder);
      if (picked.length === 0) return;
      const inside = picked.filter((file) => file !== null);
      if (inside.length < picked.length) {
        error = t('lab.pick.outside');
        return;
      }
      const printable = inside.filter((file) => !/\.stl$/i.test(file));
      onadd(
        printable.flatMap((file) => {
          const known = found.filter((plate) => plate.file === file);
          return known.length > 0 ? known : [{ file, plate: null, sliced: false, seconds: null, filaments: [] }];
        }),
        inside.filter((file) => /\.stl$/i.test(file)),
      );
    } catch (cause) {
      error = errorText(cause);
    }
  }
</script>

<Modal title={t('lab.add.parts')} wide {onclose}>
  {#if error}<p class="lab-error" role="alert">{error}</p>{/if}
  {#if !folder}
    <p>{t(onfolder ? 'lab.pick.folder' : 'lab.pick.folder.phone')}</p>
    {#if onfolder}<FolderField value="" onchange={onfolder} />{/if}
  {:else if rows.length === 0}
    <p class="lab-hint">{t('lab.pick.empty')}</p>
  {/if}

  {#each groups as { id, rows: group } (id)}
    {#if group.length > 0}
      <section>
        <div class="head">
          <h3>{t(`lab.kind.${id}`)}</h3>
          <button type="button" class="lab-link" onclick={() => toggle(group)}>
            {t(group.every((row) => marked[row.key]) ? 'lab.pick.none' : 'lab.pick.all')}
          </button>
        </div>
        <p class="lab-hint">{t(`lab.kind.${id}.hint`)}</p>
        <div class="grid">
          {#each group as row (row.key)}
            <label class="tile">
              <input type="checkbox" bind:checked={marked[row.key]} />
              <span class="picture"><LabImage {projectId} path={/\.gcode$/i.test(row.path) ? '' : row.path} plate={row.plate} seed={row.path} fit="contain" /></span>
              <strong>{row.title}</strong>
              {#if row.hint}<span class="lab-hint">{row.hint}</span>{/if}
            </label>
          {/each}
        </div>
      </section>
    {/if}
  {/each}

  {#if hidden.length > 0}
    <details>
      <summary>{t('lab.pick.hidden', { count: hidden.length })}</summary>
      <p class="lab-hint">{t('lab.pick.hidden.hint')}</p>
      <ul>
        {#each hidden as file (`${file.file}\n${file.plate}`)}
          <li><span>{plateName(file)}</span><Button onclick={() => onrestore(file)}>{t('lab.pick.restore')}</Button></li>
        {/each}
      </ul>
    </details>
  {/if}

  {#snippet footer()}
    <Button variant="solid" disabled={chosen.length === 0} onclick={() => add(chosen)}>{t('lab.pick.add', { count: chosen.length })}</Button>
    {#if folder && isDesktopShell()}<Button onclick={() => void browse()}><Icon name="folder" />{t('lab.pick.browse')}</Button>{/if}
    <Button onclick={onblank}>{t('lab.pick.blank')}</Button>
  {/snippet}
</Modal>

<style>
  section {
    display: grid;
    gap: 6px;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  h3 {
    font-size: 16px;
    font-weight: 600;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: var(--pp-space-3);
    margin-top: 6px;
  }

  .tile {
    position: relative;
    display: grid;
    align-content: start;
    gap: 2px;
    min-width: 0;
    padding: 0 10px 10px;
    overflow: hidden;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    font-size: 14px;
    overflow-wrap: anywhere;
    cursor: pointer;
    transition: border-color 160ms var(--pp-ease);
  }

  .tile:hover {
    border-color: var(--pp-line-strong);
  }

  .tile:has(:checked) {
    border-color: var(--pp-accent);
    box-shadow: inset 0 0 0 1px var(--pp-accent);
  }

  .tile:has(:focus-visible) {
    outline: 2px solid var(--pp-accent);
    outline-offset: 2px;
  }

  .tile input {
    position: absolute;
    top: 10px;
    left: 10px;
    z-index: 1;
    width: 20px;
    height: 20px;
    accent-color: var(--pp-accent);
  }

  .picture {
    height: 112px;
    margin: 0 -10px 6px;
    background: radial-gradient(70% 80% at 50% 45%, var(--pp-surface-opaque, var(--pp-surface)), var(--pp-surface-2));
  }

  summary {
    padding: 6px 0;
    color: var(--pp-ink-soft);
    cursor: pointer;
  }

  ul {
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 0;
    border-top: 1px solid var(--pp-line);
    font-size: 14px;
    overflow-wrap: anywhere;
  }
</style>
