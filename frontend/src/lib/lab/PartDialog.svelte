<script lang="ts">
  /** Деталь целиком: сколько нужно, из каких файлов печатается, вес и катушка. */
  import type { FoundPlate, LabProject, PlanItem, PlanPlate, PrintPlan } from '$lib/api/client';
  import type { LocaleCode, Spool } from '$lib/api/types';
  import { MATERIAL_TYPES } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import { settingsState } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';

  import Icon from './Icon.svelte';
  import LabImage from './LabImage.svelte';
  import { spoolName } from './labels';
  import Modal from './Modal.svelte';
  import { addPlates, itemFile, itemImage, MAX_QTY, plateName, platesOf, timeText, weightText } from './plan';

  let {
    projectId,
    id,
    plan = $bindable(),
    progress,
    spools,
    found,
    files,
    onremove,
    onclose,
  }: {
    projectId: string;
    id: string;
    plan: PrintPlan;
    progress: LabProject['progress'];
    spools: Spool[];
    /** Файлы печати, которых в проекте ещё нет. */
    found: FoundPlate[];
    files: string[];
    onremove: () => void;
    onclose: () => void;
  } = $props();

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const item = $derived(plan.items.find((candidate) => candidate.id === id));
  const plates = $derived(platesOf(plan, id));
  const others = $derived(plan.plates.filter((plate) => !plates.includes(plate)));
  const image = $derived(item ? itemImage(plan, item) : { path: '' });
  const plateProgress = $derived(new Map(progress.plates.map((plate) => [plate.id, plate])));
  const models = $derived(
    [...new Set([...(item?.model ? [item.model] : []), ...files.filter((file) => /\.(stl|3mf)$/i.test(file) && !/\.gcode\.3mf$/i.test(file))])],
  );

  const nameOf = (other: PlanItem) => other.name || t('lab.print.item.unnamed');

  /** Деталь ложится на пластину проекта или на новую, найденную в папке. */
  function attach(value: string): void {
    const known = plan.plates.find((plate) => plate.id === value);
    if (known) {
      known.items.push({ item: id, qty: 1 });
      return;
    }
    const plate = found[Number(value)];
    if (!plate) return;
    const made = addPlates({ ...plan, items: [] }, [plate]).plates.at(-1);
    if (made) plan.plates.push({ ...made, items: [{ item: id, qty: Math.max(1, plate.copies ?? 1) }] });
  }

  function detach(plate: PlanPlate): void {
    plate.items = plate.items.filter((entry) => entry.item !== id);
    if (plate.items.length === 0) plan.plates = plan.plates.filter((other) => other.id !== plate.id);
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

  function setSpool(plate: PlanPlate, spool: string): void {
    plate.spool_id = spool || null;
    const [filament] = plate.filaments;
    if (filament && plate.filaments.length === 1) filament.material ??= spools.find((known) => known.id === spool)?.material ?? null;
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

{#if item}
  <Modal title={nameOf(item)} {onclose}>
    <div class="top">
      <div class="picture"><LabImage {projectId} path={image.path} plate={image.plate} seed={item.name} fit="contain" /></div>
      <div class="fields">
        <label class="lab-field">{t('lab.print.item.name')}<input class="lab-input" bind:value={item.name} maxlength="200" /></label>
        <div class="pair">
          <label class="lab-field"
            >{t(plan.sets > 1 ? 'lab.part.need.set' : 'lab.part.need')}<input
              class="lab-input"
              type="number"
              min="1"
              max={MAX_QTY}
              inputmode="numeric"
              bind:value={item.qty}
            /></label
          >
          <label class="lab-field"
            >{t('lab.part.before')}<input class="lab-input" type="number" min="0" max={MAX_QTY} inputmode="numeric" bind:value={item.have} /></label
          >
        </div>
        <p class="lab-hint">{t('lab.part.before.hint')}</p>
      </div>
    </div>

    <section>
      <h3>{t('lab.part.files')}</h3>
      {#if plates.length === 0}
        <p class="lab-hint">{t(itemFile(plan, item) === 'model' ? 'lab.kind.model.hint' : 'lab.part.files.empty')}</p>
      {/if}
      {#each plates as plate (plate.id)}
        {@const entry = plate.items.find((candidate) => candidate.item === id)}
        {@const state = plateProgress.get(plate.id)}
        {@const [filament] = plate.filaments}
        {@const minutes = Math.round((plate.seconds ?? 0) / 60)}
        {@const free = plan.items.filter((other) => !plate.items.some((candidate) => candidate.item === other.id))}
        <article>
          <div class="line">
            <strong>{plateName(plate)}</strong>
            {#if entry}
              <label class="lab-count"
                >{t('lab.print.perPrint')}<input class="lab-input" type="number" min="1" max={MAX_QTY} inputmode="numeric" bind:value={entry.qty} /></label
              >
            {/if}
            <button type="button" class="lab-icon" aria-label={`${t('lab.part.detach')}: ${plateName(plate)}`} title={t('lab.part.detach')} onclick={() => detach(plate)}
              ><Icon name="close" size={15} /></button
            >
          </div>
          <p class="lab-hint">{t('lab.print.counts', { made: state?.made ?? 0, left: state?.left ?? 0 })}</p>
          {#if plate.items.length > 1}
            <ul>
              {#each plate.items.filter((other) => other.item !== id) as other (other.item)}
                {@const known = plan.items.find((candidate) => candidate.id === other.item)}
                <li>
                  <span>{t('lab.part.together', { name: known ? nameOf(known) : '' })}</span>
                  <label class="lab-count"
                    >×<input
                      class="lab-input"
                      type="number"
                      min="1"
                      max={MAX_QTY}
                      inputmode="numeric"
                      bind:value={other.qty}
                      aria-label={`${t('lab.print.perPrint')}: ${known?.name ?? ''}`}
                    /></label
                  >
                </li>
              {/each}
            </ul>
          {/if}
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
                  ><input class="lab-input" type="number" min="0" inputmode="numeric" value={plate.seconds ? minutes % 60 : ''} />{t('unit.minute')}</label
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
              {#if free.length > 0}
                <select
                  class="lab-input"
                  aria-label={t('lab.print.putOn')}
                  onchange={(event) => {
                    if (event.currentTarget.value) plate.items.push({ item: event.currentTarget.value, qty: 1 });
                    event.currentTarget.value = '';
                  }}
                >
                  <option value="">{t('lab.print.putOn')}</option>
                  {#each free as other (other.id)}<option value={other.id}>{nameOf(other)}</option>{/each}
                </select>
              {/if}
            </div>
          </details>
        </article>
      {/each}
      {#if others.length + found.length > 0}
        <select
          class="lab-input"
          aria-label={t('lab.part.attach')}
          onchange={(event) => {
            attach(event.currentTarget.value);
            event.currentTarget.value = '';
          }}
        >
          <option value="">{t('lab.part.attach')}</option>
          {#if found.length > 0}
            <optgroup label={t('lab.part.attach.folder')}>
              {#each found as plate, index (`${plate.file}\n${plate.plate}`)}<option value={String(index)}>{plate.name ? `${plate.name} (${plateName(plate)})` : plateName(plate)}</option>{/each}
            </optgroup>
          {/if}
          {#if others.length > 0}
            <optgroup label={t('lab.part.attach.project')}>
              {#each others as plate (plate.id)}<option value={plate.id}>{plateName(plate)}</option>{/each}
            </optgroup>
          {/if}
        </select>
      {/if}
    </section>

    <label class="lab-field"
      >{t('lab.part.model')}
      <select class="lab-input" value={item.model ?? ''} onchange={(event) => (item.model = event.currentTarget.value)}>
        <option value="">{t('lab.part.model.auto')}</option>
        {#each models as file (file)}<option value={file}>{file}</option>{/each}
      </select>
    </label>

    {#snippet footer()}
      <Button variant="solid" onclick={onclose}>{t('lab.part.ready')}</Button>
      <span class="gap"></span>
      <Button variant="danger" onclick={onremove}>{t('lab.part.remove')}</Button>
    {/snippet}
  </Modal>
{/if}

<style>
  .top {
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    gap: var(--pp-space-5);
  }

  .picture {
    height: 190px;
    overflow: hidden;
    border-radius: var(--pp-radius);
    background: radial-gradient(70% 80% at 50% 45%, var(--pp-surface-opaque, var(--pp-surface)), var(--pp-surface-2));
  }

  .fields,
  section {
    display: grid;
    align-content: start;
    gap: var(--pp-space-3);
  }

  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--pp-space-3);
    align-items: end;
  }

  h3 {
    font-size: 16px;
    font-weight: 600;
  }

  article {
    display: grid;
    gap: 6px;
    padding: var(--pp-space-3) var(--pp-space-4);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
  }

  .line,
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    font-size: 14px;
  }

  .line strong,
  li span {
    flex: 1 1 160px;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  ul {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  summary {
    padding: 4px 0;
    color: var(--pp-ink-soft);
    font-size: 13px;
    cursor: pointer;
  }

  .facts {
    display: grid;
    gap: var(--pp-space-3);
    padding: 8px 0 4px;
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

  .gap {
    flex: 1;
  }

  @media (max-width: 620px) {
    .top {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
