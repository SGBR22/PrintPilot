<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { device } from '$lib/device';
  import { t, type TranslationKey } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';

  import { canControl } from '../format';
  import { builtinMacros, MacroCancelled, MacroTimeout, runMacro, type BuiltinMacro } from '../macros';
  import { effectivePresets } from '../presets';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  let busy = $state<string | null>(null);
  let error = $state('');
  const firmware = $derived(snapshot.capabilities.macros);
  const builtins = $derived(builtinMacros(snapshot, effectivePresets(settingsState.values.heat_presets)));
  const enabled = $derived(canControl(snapshot));

  type Entry = { key: string; label: string; builtin: BuiltinMacro | null };
  const entries = $derived<Entry[]>([
    ...builtins.map((macro) => ({
      key: `builtin:${macro.id}`,
      label: t(`macro.${macro.id}.title` as TranslationKey),
      builtin: macro,
    })),
    ...firmware.map((name) => ({ key: `fw:${name}`, label: name, builtin: null })),
  ]);

  // Скролла нет: показываем столько строк, сколько влезает, остальные —
  // следующими страницами по кнопке «ещё».
  let list = $state<HTMLElement | null>(null);
  let fit = $state(Number.POSITIVE_INFINITY);
  let page = $state(0);
  const perPage = $derived(entries.length > fit ? Math.max(1, fit - 1) : entries.length);
  const pages = $derived(Math.max(1, Math.ceil(entries.length / Math.max(1, perPage))));
  const shown = $derived(entries.slice((page % pages) * perPage, (page % pages) * perPage + perPage));
  const rest = $derived(entries.length - shown.length);

  $effect(() => {
    const node = list;
    // На телефоне высоту задаёт содержимое: прятать нечего.
    if (!node || device.phone) return undefined;
    const measure = () => {
      const item = node.querySelector('li');
      if (!item) return;
      const gap = Number.parseFloat(getComputedStyle(node).rowGap) || 0;
      const step = item.offsetHeight + gap;
      if (step > 0) fit = Math.max(1, Math.floor((node.clientHeight + gap) / step));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  });

  async function runFirmware(name: string) {
    busy = name;
    error = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, { command: 'run_macro', name });
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = null;
    }
  }

  // ---- Встроенный сценарий: подтверждение, ход выполнения, отмена ----
  let dialog = $state<HTMLDialogElement | null>(null);
  let pending = $state<BuiltinMacro | null>(null);
  let running = $state<{ macro: BuiltinMacro; step: number; controller: AbortController } | null>(null);
  let resume = $state<(() => void) | null>(null);
  let finished = $state(false);

  function ask(macro: BuiltinMacro) {
    pending = macro;
    dialog?.showModal();
  }

  async function start() {
    const macro = pending;
    dialog?.close();
    if (!macro) return;
    const controller = new AbortController();
    running = { macro, step: 0, controller };
    error = '';
    finished = false;
    try {
      // shortcut: сценарий живёт в этом виджете — при уходе со страницы он
      // отменяется с очисткой; фоновое выполнение — в ядре, если понадобится.
      await runMacro(macro, {
        send: (command) => sendPrinterCommand(snapshot.printer.id, command),
        snapshot: () => snapshot,
        confirm: () => new Promise<void>((done) => (resume = done)),
        onStep: (index) => {
          resume = null;
          if (running) running.step = index;
        },
        signal: controller.signal,
      });
      finished = true;
    } catch (cause) {
      if (cause instanceof MacroTimeout) error = t('macro.timeout');
      else if (!(cause instanceof MacroCancelled)) error = errorMessage(cause);
    } finally {
      running = null;
      resume = null;
    }
  }

  $effect(() => () => running?.controller.abort());

  const current = $derived(running ? running.macro.steps[running.step] : null);
  const progress = $derived.by(() => {
    if (current?.kind !== 'wait') return '';
    const { value, target } = current.progress(snapshot);
    return value === null ? '' : `${Math.round(value)} → ${target} °C`;
  });
</script>

{#if running && current}
  <div class="run" aria-live="polite">
    <p class="run__title">{t(`macro.${running.macro.id}.title` as TranslationKey)}</p>
    <ol class="run__dots" aria-hidden="true">
      {#each running.macro.steps as _, index (index)}
        <li class:is-done={index < running.step} class:is-now={index === running.step}></li>
      {/each}
    </ol>
    <p class="run__step">
      <span class="run__count">{running.step + 1}/{running.macro.steps.length}</span>
      {t(current.label)}
    </p>
    {#if progress}<p class="run__progress">{progress}</p>{/if}
    <div class="run__actions">
      {#if current.kind === 'prompt'}
        <button type="button" class="run__next" onclick={() => resume?.()}>{t('macro.next')}</button>
      {/if}
      <button type="button" class="run__cancel" onclick={() => running?.controller.abort()}>{t('macro.cancel')}</button>
    </div>
  </div>
{:else if entries.length === 0}
  <p class="macros__empty">{t('printers.macros_empty')}</p>
{:else}
  <ul class="macros" bind:this={list}>
    {#each shown as entry (entry.key)}
      <li>
        <button
          type="button"
          class="macros__run"
          class:is-builtin={entry.builtin}
          disabled={busy !== null || !enabled}
          onclick={() => (entry.builtin ? ask(entry.builtin) : runFirmware(entry.label))}
        >
          <span>{entry.label}</span>
          <span class="macros__hint">{busy === entry.label ? '…' : entry.builtin ? '◆' : '▸'}</span>
        </button>
      </li>
    {/each}
    {#if rest > 0}
      <li>
        <button type="button" class="macros__run macros__more" onclick={() => (page += 1)}>
          <span>{t('printers.macros_more', { count: rest })}</span>
          <span class="macros__hint">↻</span>
        </button>
      </li>
    {/if}
  </ul>
{/if}
{#if finished && !running}<p class="macros__done" role="status">{t('macro.done')}</p>{/if}
{#if error}<p role="alert" class="macros__error">{error}</p>{/if}

<dialog bind:this={dialog} class="confirm" aria-labelledby="macro-confirm-title" onclose={() => (pending = null)}>
  {#if pending}
    <h2 id="macro-confirm-title">{t(`macro.${pending.id}.title` as TranslationKey)}</h2>
    <p class="confirm__lead">{t(`macro.${pending.id}.description` as TranslationKey)}</p>
    <ol class="confirm__steps">
      {#each pending.steps as step, index (index)}
        <li class:is-prompt={step.kind === 'prompt'}>{t(step.label)}</li>
      {/each}
    </ol>
    <p class="confirm__note">{t('macro.cancel_note')}</p>
    <footer>
      <button type="button" class="ghost" onclick={() => dialog?.close()}>{t('common.cancel')}</button>
      <button type="button" class="primary" onclick={start}>{t('macro.start')}</button>
    </footer>
  {/if}
</dialog>

<style>
  .macros {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 2px;
    overflow: hidden;
    height: 100%;
    align-content: start;
  }

  .macros__run {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    gap: var(--pp-space-2);
    padding: 5px 8px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.04em;
    overflow-wrap: anywhere;
    text-align: start;
  }

  .macros__run.is-builtin .macros__hint {
    color: var(--pp-accent);
  }

  .macros__run:hover:not(:disabled) {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .macros__run:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .macros__more {
    border-style: dashed;
    color: var(--pp-ink-muted);
  }

  .macros__hint {
    color: var(--pp-ink-muted);
  }

  .macros__empty,
  .macros__error,
  .macros__done {
    margin: 0;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .macros__error {
    color: var(--pp-danger);
  }

  .macros__done {
    color: var(--pp-success);
  }

  /* Ход сценария: заменяет список, пока сценарий идёт. */
  .run {
    display: flex;
    flex-direction: column;
    gap: 6px;
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .run__title {
    margin: 0;
    font-family: var(--pp-font-display);
    font-size: 15px;
  }

  .run__dots {
    display: flex;
    gap: 3px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .run__dots li {
    flex: 1;
    height: 3px;
    border-radius: var(--pp-radius-sm);
    background: var(--pp-line-strong);
  }

  .run__dots li.is-done {
    background: var(--pp-accent);
  }

  .run__dots li.is-now {
    background: color-mix(in srgb, var(--pp-accent) 55%, transparent);
    animation: pulse 1.2s ease-in-out infinite;
  }

  @keyframes pulse {
    50% {
      opacity: 0.4;
    }
  }

  .run__step {
    margin: 0;
    font-size: 13px;
    line-height: 1.3;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
  }

  .run__count {
    margin-inline-end: 4px;
    font-family: var(--pp-font-data);
    color: var(--pp-ink-muted);
  }

  .run__progress {
    margin: 0;
    font-family: var(--pp-font-data);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    color: var(--pp-accent);
  }

  .run__actions {
    margin-top: auto;
    display: flex;
    gap: 6px;
  }

  .run__next,
  .primary {
    padding: 5px 14px;
    border-radius: var(--pp-radius-control);
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
    font-size: 13px;
  }

  .run__cancel,
  .ghost {
    padding: 5px 12px;
    border-radius: var(--pp-radius-control);
    font-size: 13px;
    color: var(--pp-ink-muted);
    box-shadow: inset 0 0 0 1px var(--pp-line-strong);
  }

  .run__cancel:hover {
    color: var(--pp-danger);
  }

  .confirm {
    width: min(420px, calc(100vw - 32px));
    padding: 18px;
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    border: 1px solid var(--pp-line-strong);
    color: var(--pp-ink);
    box-shadow: var(--pp-shadow);
  }

  .confirm::backdrop {
    background: rgba(10, 10, 10, 0.5);
  }

  .confirm h2 {
    margin: 0 0 4px;
    font-family: var(--pp-font-display);
    font-size: 20px;
  }

  .confirm__lead,
  .confirm__note {
    margin: 0 0 10px;
    font-size: 13px;
    color: var(--pp-ink-muted);
  }

  .confirm__steps {
    margin: 0 0 10px;
    padding-inline-start: 20px;
    font-size: 13px;
    line-height: 1.6;
  }

  .confirm__steps li.is-prompt {
    color: var(--pp-accent);
  }

  .confirm footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
