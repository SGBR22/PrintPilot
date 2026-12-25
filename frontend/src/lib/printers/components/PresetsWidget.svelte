<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { PrinterCommand, PrinterSnapshot } from '$lib/api/printers';
  import { device } from '$lib/device';
  import { t } from '$lib/i18n';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';

  import { canControl, isPrinting } from '../format';
  import {
    COOLDOWN_COMMANDS,
    effectivePresets,
    heatCommands,
    MATERIAL_PRESETS,
    PRESET_LIMITS,
    presetError,
    presetFor,
    type MaterialPreset,
  } from '../presets';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  const limits = $derived(snapshot.capabilities.limits);
  const enabled = $derived(canControl(snapshot));
  /** Прогрев посреди печати портит деталь; остывание доступно всегда. */
  const heatEnabled = $derived(enabled && !isPrinting(snapshot));
  const presets = $derived(effectivePresets(settingsState.values.heat_presets));
  const customised = $derived(settingsState.values.heat_presets.length > 0);

  const activeMaterial = $derived(
    (snapshot.telemetry.ams?.units ?? []).flatMap((unit) => unit.trays).find((tray) => tray.active)?.material ?? null,
  );
  const amsPreset = $derived(presetFor(activeMaterial, presets));
  /** Пресет активного лотка — первым. */
  const ordered = $derived(
    amsPreset ? [amsPreset, ...presets.filter((preset) => preset !== amsPreset)] : presets,
  );

  /** Какой пресет сейчас включён: цели сопла и стола совпадают с ним. */
  const current = $derived.by(() => {
    const nozzle = snapshot.telemetry.nozzle_target_celsius ?? 0;
    const bed = snapshot.telemetry.bed_target_celsius ?? 0;
    if (nozzle <= 0) return null;
    return (
      presets.find(
        (preset) =>
          Math.min(preset.nozzle, limits.nozzle_max) === Math.round(nozzle) &&
          Math.min(preset.bed, limits.bed_max) === Math.round(bed),
      ) ?? null
    );
  });

  let busy = $state(false);
  let error = $state('');

  // Сколько карточек влезает целиком: остальные прячутся за «и ещё K», без скролла.
  let gridEl = $state<HTMLUListElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  $effect(() => {
    const el = gridEl;
    // На телефоне высоту задаёт содержимое: прятать нечего.
    if (!el || device.phone) return;
    const measure = () => {
      const card = el.querySelector<HTMLElement>('.card');
      if (!card) return;
      const gap = 6;
      const columns = Math.max(1, Math.floor((el.clientWidth + gap) / (96 + gap)));
      const rows = Math.max(1, Math.floor((el.clientHeight + gap) / (card.offsetHeight + gap)));
      fit = columns * rows;
    };
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    measure();
    return () => observer.disconnect();
  });
  const visible = $derived(ordered.length > fit ? ordered.slice(0, Math.max(1, fit - 1)) : ordered);
  const hidden = $derived(ordered.length - visible.length);

  async function run(commands: readonly PrinterCommand[]) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      for (const command of commands) await sendPrinterCommand(snapshot.printer.id, command);
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }

  // ---- Редактор ----
  let dialog = $state<HTMLDialogElement | null>(null);
  let draft = $state<MaterialPreset[]>([]);
  let saving = $state(false);
  let saveError = $state('');

  function openEditor() {
    draft = presets.map((preset) => ({ ...preset }));
    saveError = '';
    dialog?.showModal();
  }

  const draftErrors = $derived(draft.map((row) => presetError(row)));
  const draftValid = $derived(draftErrors.every((entry) => entry === null));

  function addRow() {
    if (draft.length >= PRESET_LIMITS.max) return;
    draft.push({ material: '', nozzle: 220, bed: 60 });
  }

  async function save(list: MaterialPreset[]) {
    saving = true;
    saveError = '';
    const clean = list.map((row) => ({ material: row.material.trim(), nozzle: row.nozzle, bed: row.bed }));
    // Совпадает со стандартными — храним пустой список, чтобы получать их обновления.
    const same =
      clean.length === MATERIAL_PRESETS.length &&
      clean.every(
        (row, index) =>
          row.material === MATERIAL_PRESETS[index]!.material &&
          row.nozzle === MATERIAL_PRESETS[index]!.nozzle &&
          row.bed === MATERIAL_PRESETS[index]!.bed,
      );
    const ok = await updateSetting('heat_presets', same ? [] : clean);
    saving = false;
    if (ok) dialog?.close();
    else saveError = settingsState.error ?? t('printers.presets_save_failed');
  }

  const number = (value: string) => {
    const parsed = Number.parseInt(value.replace(/\D/g, ''), 10);
    return Number.isFinite(parsed) ? parsed : 0;
  };
</script>

<div class="presets">
  <ul class="grid" bind:this={gridEl}>
    {#each visible as preset (preset.material)}
      {@const nozzle = Math.min(preset.nozzle, limits.nozzle_max)}
      {@const bed = Math.min(preset.bed, limits.bed_max)}
      <li>
        <button
          type="button"
          class="card"
          class:is-ams={preset === amsPreset}
          class:is-current={preset === current}
          disabled={busy || !heatEnabled}
          title={t('printers.preset_title', { material: preset.material, nozzle, bed })}
          onclick={() => run(heatCommands(preset, limits))}
        >
          <span class="card__name">
            {preset.material}
            {#if preset === amsPreset}<span class="tag">AMS</span>{/if}
          </span>
          <span class="card__temps">
            <span><i class="dot dot--nozzle"></i>{nozzle}°</span>
            <span><i class="dot dot--bed"></i>{bed}°</span>
          </span>
        </button>
      </li>
    {/each}
    {#if hidden > 0}
      <li>
        <button type="button" class="card card--more" onclick={openEditor}>
          {t('printers.presets_more', { count: hidden })}
        </button>
      </li>
    {/if}
  </ul>

  <div class="bar">
    <button type="button" class="ghost" disabled={busy || !enabled} onclick={() => run(COOLDOWN_COMMANDS)}>
      ❄ {t('printers.preset_cooldown')}
    </button>
    <button type="button" class="ghost" onclick={openEditor}>✎ {t('printers.presets_edit')}</button>
  </div>
  {#if error}<p role="alert" class="error">{error}</p>{/if}
</div>

<dialog bind:this={dialog} class="editor" aria-labelledby="presets-editor-title">
  <form
    method="dialog"
    onsubmit={(event) => {
      event.preventDefault();
      if (draftValid) void save(draft);
    }}
  >
    <header>
      <h2 id="presets-editor-title">{t('printers.presets_title')}</h2>
      <p>{t('printers.presets_hint', { nozzle: limits.nozzle_max, bed: limits.bed_max })}</p>
    </header>

    <div class="rows" role="table">
      <div class="row row--head" role="row">
        <span role="columnheader">{t('printers.presets_material')}</span>
        <span role="columnheader">{t('printers.nozzle')}, °C</span>
        <span role="columnheader">{t('printers.bed')}, °C</span>
        <span></span>
      </div>
      {#each draft as row, index (index)}
        {@const problem = draftErrors[index]}
        <div class="row" role="row">
          <input
            bind:value={row.material}
            maxlength={PRESET_LIMITS.material}
            class:is-invalid={problem === 'material'}
            aria-label={t('printers.presets_material')}
            placeholder="PLA"
          />
          <input
            value={row.nozzle}
            inputmode="numeric"
            maxlength="3"
            class:is-invalid={problem === 'nozzle'}
            aria-label={t('printers.nozzle')}
            oninput={(event) => (row.nozzle = number(event.currentTarget.value))}
          />
          <input
            value={row.bed}
            inputmode="numeric"
            maxlength="3"
            class:is-invalid={problem === 'bed'}
            aria-label={t('printers.bed')}
            oninput={(event) => (row.bed = number(event.currentTarget.value))}
          />
          <button
            type="button"
            class="remove"
            aria-label={t('printers.presets_remove', { material: row.material || '—' })}
            onclick={() => draft.splice(index, 1)}>×</button
          >
        </div>
      {/each}
    </div>

    <div class="editor__tools">
      <button type="button" class="ghost" disabled={draft.length >= PRESET_LIMITS.max} onclick={addRow}>
        + {t('printers.presets_add')}
      </button>
      <button
        type="button"
        class="ghost"
        disabled={!customised && draft.length === MATERIAL_PRESETS.length}
        onclick={() => (draft = MATERIAL_PRESETS.map((preset) => ({ ...preset })))}
      >
        ↺ {t('printers.presets_reset')}
      </button>
    </div>

    {#if !draftValid}<p class="error" role="alert">{t('printers.presets_invalid', PRESET_LIMITS)}</p>{/if}
    {#if saveError}<p class="error" role="alert">{saveError}</p>{/if}

    <footer>
      <button type="button" class="ghost" onclick={() => dialog?.close()}>{t('common.cancel')}</button>
      <button type="submit" class="primary" disabled={!draftValid || saving || draft.length === 0}>
        {t('printers.save')}
      </button>
    </footer>
  </form>
</dialog>

<style>
  .presets {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .grid {
    flex: 1 1 auto;
    min-height: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(96px, 1fr));
    grid-auto-rows: min-content;
    align-content: start;
    gap: 6px;
    overflow: hidden;
  }

  .card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    width: 100%;
    padding: 9px 9px 6px;
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface-2);
    box-shadow: inset 0 0 0 1px var(--pp-line);
    text-align: start;
    transition:
      box-shadow var(--pp-motion-fast) var(--pp-ease),
      background var(--pp-motion-fast) var(--pp-ease);
  }

  .card:hover:not(:disabled) {
    background: color-mix(in srgb, var(--pp-accent) 10%, var(--pp-surface-2));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--pp-accent) 45%, var(--pp-line));
  }

  .card--more {
    height: 100%;
    padding-block: 7px;
    justify-content: center;
    align-items: center;
    font-size: 11px;
    color: var(--pp-ink-muted);
    background: transparent;
    border: 1px dashed var(--pp-line-strong);
  }

  .card.is-ams {
    box-shadow: inset 0 0 0 1px var(--pp-accent);
  }

  .card.is-current {
    background: color-mix(in srgb, var(--pp-accent) 18%, var(--pp-surface-2));
    box-shadow: inset 0 0 0 1.5px var(--pp-accent);
  }

  .card:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .card__name {
    display: flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--pp-font-display);
    font-size: 15px;
    line-height: 1;
    color: var(--pp-ink);
  }

  .tag {
    padding: 1px 5px;
    border-radius: var(--pp-radius-control);
    background: var(--pp-accent);
    color: var(--pp-ink-inverse);
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.04em;
  }

  .card__temps {
    display: flex;
    gap: 8px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--pp-ink-muted);
  }

  .card__temps span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }

  .dot--nozzle {
    background: var(--pp-accent);
  }

  .dot--bed {
    background: var(--pp-data-3);
  }

  .bar {
    flex: none;
    display: flex;
    justify-content: space-between;
    gap: 6px;
  }

  .ghost {
    padding: 4px 10px;
    border-radius: var(--pp-radius-control);
    font-size: 11px;
    color: var(--pp-ink-muted);
    box-shadow: inset 0 0 0 1px var(--pp-line-strong);
    background: transparent;
  }

  .ghost:hover:not(:disabled) {
    color: var(--pp-ink);
  }

  .ghost:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .error {
    margin: 0;
    color: var(--pp-danger);
    font-size: 11px;
  }

  /* Редактор — модальное окно: в самом виджете ничего не прокручивается. */
  .editor {
    width: min(440px, calc(100vw - 32px));
    max-height: calc(100vh - 64px);
    padding: 18px;
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    border: 1px solid var(--pp-line-strong);
    color: var(--pp-ink);
    box-shadow: var(--pp-shadow);
  }

  .editor::backdrop {
    background: rgba(10, 10, 10, 0.5);
  }

  .editor form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .editor h2 {
    margin: 0;
    font-family: var(--pp-font-display);
    font-size: 20px;
  }

  .editor header p {
    margin: 4px 0 0;
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 52vh;
    overflow-y: auto;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(0, 1fr) minmax(0, 1fr) 28px;
    gap: 6px;
    align-items: center;
  }

  .row--head {
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .row input {
    min-width: 0;
    padding: 6px 8px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    font: inherit;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .row input:focus-visible {
    outline: none;
    border-color: var(--pp-accent);
  }

  .row input.is-invalid {
    border-color: var(--pp-danger);
  }

  .remove {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    color: var(--pp-ink-muted);
    background: transparent;
  }

  .remove:hover {
    color: var(--pp-danger);
    background: color-mix(in srgb, var(--pp-danger) 12%, transparent);
  }

  .editor__tools,
  .editor footer {
    display: flex;
    justify-content: space-between;
    gap: 8px;
  }

  .editor footer {
    justify-content: flex-end;
  }

  .primary {
    padding: 6px 16px;
    border-radius: var(--pp-radius-control);
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
    font-size: 13px;
  }

  .primary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
