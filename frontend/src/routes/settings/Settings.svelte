<script lang="ts">
  import type { LocaleCode } from '$lib/api/types';
  import { formatDateTime } from '$lib/format';
  import { t } from '$lib/i18n';
  import { settingsState, loadSettings, updateSetting } from '$lib/stores/settings.svelte';
  import Button from '$lib/ui/Button.svelte';
  import LocaleToggle from '$lib/ui/LocaleToggle.svelte';
  import ThemeToggle from '$lib/ui/ThemeToggle.svelte';

  const locale = $derived(settingsState.values.locale as LocaleCode);
  const stateLabel = $derived(
    settingsState.status === 'saving'
      ? t('settings.state.saving')
      : settingsState.status === 'error'
        ? t('settings.state.error')
        : settingsState.status === 'saved'
          ? t('settings.state.saved')
          : '',
  );

  function toggleSidebar(): void {
    void updateSetting('sidebar_collapsed', !settingsState.values.sidebar_collapsed);
  }

  function toggleMotion(): void {
    void updateSetting('reduce_motion', !settingsState.values.reduce_motion);
  }

  function toggleTelemetry(): void {
    void updateSetting('telemetry_enabled', !settingsState.values.telemetry_enabled);
  }

  function retry(): void {
    void loadSettings();
  }
</script>

<div class="pp-page">
  <header class="pp-page__header">
    <span class="pp-label">PREFERENCES</span>
    <h1 class="pp-page__title">{t('settings.title')}</h1>
    <p class="pp-page__subtitle">{t('settings.subtitle')}</p>
  </header>

  {#if !settingsState.loaded}
    <div class="notice" role="alert">
      <p>{settingsState.error ?? t('settings.offline')}</p>
      <Button onclick={retry}>{t('dashboard.refresh')}</Button>
    </div>
  {/if}

  <section class="panel">
    <h2 class="panel__title">{t('settings.appearance')}</h2>

    <div class="field">
      <div class="field__text">
        <span class="field__label">{t('theme.label')}</span>
        <span class="field__hint">{t('settings.theme.hint')}</span>
      </div>
      <ThemeToggle />
    </div>

    <div class="field">
      <div class="field__text">
        <span class="field__label">{t('locale.label')}</span>
        <span class="field__hint">{t('settings.language.hint')}</span>
      </div>
      <LocaleToggle />
    </div>
  </section>

  <section class="panel">
    <h2 class="panel__title">{t('settings.workspace')}</h2>

    <label class="field field--toggle">
      <span class="field__text">
        <span class="field__label">{t('settings.sidebar')}</span>
        <span class="field__hint">{t('settings.sidebar.hint')}</span>
      </span>
      <input
        type="checkbox"
        role="switch"
        checked={settingsState.values.sidebar_collapsed}
        onchange={toggleSidebar}
      />
    </label>

    <label class="field field--toggle">
      <span class="field__text">
        <span class="field__label">{t('settings.reduceMotion')}</span>
        <span class="field__hint">{t('settings.reduceMotion.hint')}</span>
      </span>
      <input
        type="checkbox"
        role="switch"
        checked={settingsState.values.reduce_motion}
        onchange={toggleMotion}
      />
    </label>
  </section>

  <section class="panel">
    <h2 class="panel__title">{t('settings.privacy')}</h2>

    <label class="field field--toggle">
      <span class="field__text">
        <span class="field__label">{t('settings.telemetry')}</span>
        <span class="field__hint">{t('settings.telemetry.hint')}</span>
      </span>
      <input
        type="checkbox"
        role="switch"
        checked={settingsState.values.telemetry_enabled}
        onchange={toggleTelemetry}
      />
    </label>
  </section>

  <section class="meta">
    <div class="meta__item">
      <span class="pp-label">{t('settings.meta.schema')}</span>
      <span class="pp-value">v{settingsState.schemaVersion}</span>
    </div>
    <div class="meta__item">
      <span class="pp-label">{t('settings.meta.updated')}</span>
      <span class="pp-value">
        {settingsState.updatedAt
          ? formatDateTime(settingsState.updatedAt, locale)
          : t('settings.meta.none')}
      </span>
    </div>
    <p class="meta__status" aria-live="polite" data-state={settingsState.status}>
      {stateLabel}
      {#if settingsState.error && settingsState.status === 'error'}— {settingsState.error}{/if}
    </p>
  </section>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
  }

  .panel__title {
    padding: var(--pp-space-4) var(--pp-space-5);
    font-size: 14px;
    font-weight: 500;
    border-bottom: 1px solid var(--pp-line);
  }

  .field {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-5);
    padding: var(--pp-space-4) var(--pp-space-5);
    border-bottom: 1px solid var(--pp-line);
  }

  .field:last-child {
    border-bottom: 0;
  }

  .field--toggle {
    cursor: pointer;
  }

  .field__text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-width: 62ch;
  }

  .field__label {
    font-size: 14px;
  }

  .field__hint {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  input[type='checkbox'] {
    appearance: none;
    flex: none;
    width: 42px;
    height: 24px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    background: var(--pp-surface-2);
    position: relative;
    cursor: pointer;
    transition: background var(--pp-transition), border-color var(--pp-transition);
  }

  input[type='checkbox']::after {
    content: '';
    position: absolute;
    top: 2px;
    left: 2px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--pp-ink);
    transition: transform var(--pp-transition);
  }

  input[type='checkbox']:checked {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
  }

  input[type='checkbox']:checked::after {
    transform: translateX(18px);
    background: var(--pp-ink-inverse);
  }

  .meta {
    display: flex;
    align-items: center;
    gap: var(--pp-space-6);
    flex-wrap: wrap;
    padding-top: var(--pp-space-2);
  }

  .meta__item {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .meta__status {
    margin-left: auto;
    font-family: var(--pp-font-mono);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
    min-height: 16px;
  }

  .meta__status[data-state='error'] {
    color: var(--pp-accent);
  }

  .notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-4);
    padding: var(--pp-space-4) var(--pp-space-5);
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius);
    background: var(--pp-accent-soft);
    color: var(--pp-ink-soft);
  }
</style>
