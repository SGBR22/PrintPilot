<script lang="ts">
  /**
   * Диалог создания и редактирования катушки.
   *
   * Форма проверяет данные теми же правилами, что и ядро, и показывает
   * ошибку рядом с полем. Сохранение выполняет родитель: диалог не знает,
   * как устроен API.
   */

  import { onMount, untrack } from 'svelte';

  import type { Spool, SpoolInput } from '$lib/api/types';
  import { MATERIAL_TYPES } from '$lib/api/types';
  import { CURRENCY_CODES } from '$lib/api/types';
  import type { LocaleCode } from '$lib/api/types';
  import { formatNumber } from '$lib/format';
  import { t } from '$lib/i18n';
  import type { TranslationKey } from '$lib/i18n';
  import { materialLabel } from '$lib/spools/labels';
  import {
    COST_MAX,
    emptyForm,
    formFromSpool,
    parseNumber,
    previewPercent,
    validate,
  } from '$lib/spools/form';
  import type { SpoolFormErrors, SpoolFormValues } from '$lib/spools/form';
  import Button from '$lib/ui/Button.svelte';
  import SpoolRing from '$lib/ui/SpoolRing.svelte';

  let {
    spool = null,
    locale = 'ru',
    onsave,
    oncancel,
  }: {
    spool?: Spool | null;
    locale?: LocaleCode;
    onsave: (input: SpoolInput, version: string) => Promise<string | null>;
    oncancel: () => void;
  } = $props();

  let dialogElement = $state<HTMLDialogElement | null>(null);

  /** Начальные значения формы: диалог монтируется на каждое открытие. */
  function initialForm(): SpoolFormValues {
    return spool ? formFromSpool(spool) : emptyForm();
  }

  // Берётся при открытии: правка с другого устройства даст ошибку, а не пропадёт.
  const version = untrack(() => spool?.updated_at) ?? crypto.randomUUID();

  let form = $state<SpoolFormValues>(initialForm());
  let errors = $state<SpoolFormErrors>({});
  let serverError = $state<string | null>(null);
  let saving = $state(false);

  const editing = $derived(spool !== null);
  const percent = $derived(previewPercent(form));
  const previewRemaining = $derived(parseNumber(form.remainingWeightG) ?? 0);
  const previewNominal = $derived(parseNumber(form.nominalWeightG) ?? 0);

  onMount(() => {
    dialogElement?.showModal();
  });

  function errorFor(field: keyof SpoolFormValues): string | null {
    const key: TranslationKey | undefined = errors[field];
    return key ? t(key) : null;
  }

  function setColor(event: Event): void {
    form.colorHex = (event.currentTarget as HTMLInputElement).value;
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    serverError = null;

    const result = validate(form);
    errors = result.errors;
    if (!result.input) return;

    saving = true;
    try {
      const failure = await onsave(result.input, version);
      if (failure) serverError = failure;
    } finally {
      saving = false;
    }
  }
  function dismiss(): void {
    if (saving) return;
    oncancel();
  }
</script>

<dialog
  bind:this={dialogElement}
  class="dialog"
  onclose={() => oncancel()}
  aria-labelledby="spool-dialog-title"
>
  <form class="dialog__form" onsubmit={submit}>
    <header class="dialog__head">
      <div class="dialog__titleBlock">
        <span class="pp-label">{editing ? t('spool.editLabel') : t('spool.createLabel')}</span>
        <h2 id="spool-dialog-title">
          {editing ? t('spool.editTitle') : t('spool.createTitle')}
        </h2>
      </div>
      <SpoolRing
        percent={percent}
        remainingG={previewRemaining}
        nominalG={previewNominal}
        colorHex={form.colorHex}
        size={92}
        {locale}
        low={percent <= 15}
      />
    </header>

    {#if serverError}
      <p class="dialog__notice" role="alert">{serverError}</p>
    {/if}

    <div class="dialog__grid">
      <label class="field field--wide">
        <span class="field__label">{t('spool.form.manufacturer')}</span>
        <input type="text" bind:value={form.manufacturer} maxlength={90} autocomplete="off" />
        {#if errorFor('manufacturer')}
          <span class="field__error">{errorFor('manufacturer')}</span>
        {/if}
      </label>

      <label class="field field--wide">
        <span class="field__label">{t('spool.form.name')}</span>
        <input type="text" bind:value={form.name} maxlength={130} autocomplete="off" />
        {#if errorFor('name')}
          <span class="field__error">{errorFor('name')}</span>
        {/if}
      </label>

      <label class="field">
        <span class="field__label">{t('spool.form.material')}</span>
        <select bind:value={form.material}>
          {#each MATERIAL_TYPES as material (material)}
            <option value={material}>{materialLabel(material)}</option>
          {/each}
        </select>
      </label>

      <label class="field">
        <span class="field__label">{t('spool.form.color')}</span>
        <span class="field__color">
          <input
            type="color"
            class="colorInput"
            value={form.colorHex}
            oninput={setColor}
            aria-label={t('spool.form.color')}
          />
          <input
            type="text"
            class="colorText"
            bind:value={form.colorHex}
            maxlength={7}
            spellcheck="false"
          />
        </span>
        {#if errorFor('colorHex')}
          <span class="field__error">{errorFor('colorHex')}</span>
        {/if}
      </label>

      <label class="field field--wide">
        <span class="field__label">{t('spool.form.colorName')}</span>
        <input type="text" bind:value={form.colorName} maxlength={45} autocomplete="off" />
        <span class="field__hint">{t('spool.form.colorName.hint')}</span>
        {#if errorFor('colorName')}
          <span class="field__error">{errorFor('colorName')}</span>
        {/if}
      </label>

      <label class="field">
        <span class="field__label">{t('spool.form.nominal')}</span>
        <input type="text" inputmode="numeric" bind:value={form.nominalWeightG} />
        <span class="field__hint">{t('spool.form.nominal.hint')}</span>
        {#if errorFor('nominalWeightG')}
          <span class="field__error">{errorFor('nominalWeightG')}</span>
        {/if}
      </label>

      <label class="field">
        <span class="field__label">{t('spool.form.remaining')}</span>
        <input type="text" inputmode="numeric" bind:value={form.remainingWeightG} />
        <span class="field__hint">{t('spool.form.remaining.hint')}</span>
        {#if errorFor('remainingWeightG')}
          <span class="field__error">{errorFor('remainingWeightG')}</span>
        {/if}
      </label>

      <label class="field">
        <span class="field__label">{t('spool.form.cost')}</span>
        <input
          type="text"
          inputmode="decimal"
          bind:value={form.cost}
          placeholder={t('spool.form.cost.placeholder')}
          autocomplete="off"
        />
        <span class="field__hint">
          {t('spool.form.cost.hint', { max: formatNumber(COST_MAX, locale) })}
        </span>
        {#if errorFor('cost')}
          <span class="field__error">{errorFor('cost')}</span>
        {/if}
      </label>

      <label class="field">
        <span class="field__label">{t('spool.form.currency')}</span>
        <select bind:value={form.currency}>
          {#each CURRENCY_CODES as code (code)}
            <option value={code}>{code.toUpperCase()}</option>
          {/each}
        </select>
      </label>

      <label class="field field--wide">
        <span class="field__label">{t('spool.form.note')}</span>
        <textarea bind:value={form.note} rows="2" maxlength={520}></textarea>
        <span class="field__hint">{t('spool.form.note.hint')}</span>
        {#if errorFor('note')}
          <span class="field__error">{errorFor('note')}</span>
        {/if}
      </label>
    </div>

    <footer class="dialog__foot">
      <Button onclick={dismiss} disabled={saving}>{t('spool.form.cancel')}</Button>
      <Button variant="solid" type="submit" disabled={saving}>
        {saving ? t('spool.saving') : editing ? t('spool.save') : t('spool.create')}
      </Button>
    </footer>
  </form>
</dialog>

<style>
  .dialog {
    width: min(680px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
    padding: 0;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    color: var(--pp-ink);
    overflow: auto;
  }

  .dialog::backdrop {
    background: rgba(10, 10, 10, 0.55);
    backdrop-filter: blur(1px);
  }

  .dialog__form {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-4);
    padding: var(--pp-space-5);
  }

  .dialog__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-4);
    padding-bottom: var(--pp-space-3);
    border-bottom: 1px solid var(--pp-line);
  }

  .dialog__titleBlock {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .dialog__titleBlock h2 {
    font-size: 20px;
    font-weight: 500;
  }

  .dialog__notice {
    padding: var(--pp-space-2) var(--pp-space-3);
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-accent-soft);
    color: var(--pp-ink);
    font-size: var(--pp-text-small);
  }

  .dialog__grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--pp-space-3) var(--pp-space-4);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .field--wide {
    grid-column: 1 / -1;
  }

  .field__label {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
  }

  .field__hint {
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .field__error {
    font-size: 11px;
    color: var(--pp-danger);
  }

  input,
  select,
  textarea {
    width: 100%;
    padding: 7px var(--pp-space-3);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-bg);
    color: var(--pp-ink);
    font: inherit;
    font-size: 14px;
  }

  .colorText {
    font-family: var(--pp-font-mono);
    font-variant-numeric: tabular-nums;
  }  input:focus-visible,
  select:focus-visible,
  textarea:focus-visible {
    outline: 2px solid var(--pp-accent);
    outline-offset: 0;
  }

  textarea {
    resize: vertical;
    min-height: 52px;
  }

  .field__color {
    display: flex;
    gap: var(--pp-space-2);
    align-items: center;
  }

  .colorInput {
    width: 42px;
    height: 34px;
    flex: none;
    padding: 2px;
    cursor: pointer;
  }

  .colorText {
    text-transform: lowercase;
  }

  .dialog__foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--pp-space-3);
    padding-top: var(--pp-space-3);
    border-top: 1px solid var(--pp-line);
  }

  @media (max-width: 640px) {
    .dialog__grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
