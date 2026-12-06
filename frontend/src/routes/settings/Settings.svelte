<script lang="ts">
  import { SETTINGS_TABS, settingsHref } from '$app/router';
  import type { SettingsTab } from '$app/router';
  import type { LocaleCode } from '$lib/api/types';
  import { formatDateTime, formatMegabytes, formatPercent } from '$lib/format';
  import { t } from '$lib/i18n';
  import type { TranslationKey } from '$lib/i18n';
  import { settingsState, loadSettings, updateSetting } from '$lib/stores/settings.svelte';
  import { systemState } from '$lib/stores/system.svelte';
  import {
    checkForUpdates,
    installAndRestart,
    updaterState,
  } from '$lib/stores/updater.svelte';
  import { downloadRatio } from '$lib/updater/logic';
  import Button from '$lib/ui/Button.svelte';
  import LocaleToggle from '$lib/ui/LocaleToggle.svelte';
  import PalettePicker from '$lib/ui/PalettePicker.svelte';
  import ThemeToggle from '$lib/ui/ThemeToggle.svelte';

  import Diagnostics from './Diagnostics.svelte';

  let { tab = 'appearance' }: { tab?: SettingsTab } = $props();

  const TAB_KEYS = {
    appearance: 'settings.tab.appearance',
    interface: 'settings.tab.interface',
    updates: 'settings.tab.updates',
    privacy: 'settings.tab.privacy',
    diagnostics: 'settings.tab.diagnostics',
  } as const satisfies Record<SettingsTab, TranslationKey>;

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

  const version = $derived(systemState.system?.app_version ?? '—');
  const apiVersion = $derived(systemState.system?.api_version ?? '—');
  const checking = $derived(updaterState.stage === 'checking');
  const installing = $derived(
    updaterState.stage === 'downloading' || updaterState.stage === 'installing',
  );
  const ratio = $derived(downloadRatio(updaterState.progress));

  const updateStatus = $derived<TranslationKey>(statusKey());

  function statusKey(): TranslationKey {
    switch (updaterState.stage) {
      case 'checking':
        return 'updates.checking';
      case 'up-to-date':
        return 'updates.upToDate';
      case 'available':
        return 'updates.available';
      case 'downloading':
        return 'updates.downloading';
      case 'installing':
        return 'updates.installing';
      case 'restart-required':
        return 'updates.restarting';
      case 'unsupported':
        return 'updates.error.unsupported';
      case 'error':
        return `updates.error.${updaterState.errorKind ?? 'unknown'}` as TranslationKey;
      default:
        return 'updates.notChecked';
    }
  }

  function statusText(): string {
    const key = updateStatus;
    if (key === 'updates.available') {
      return t(key, { version: updaterState.available?.version ?? '' });
    }
    return t(key);
  }

  function lastCheckText(): string {
    if (!updaterState.checkedAt) return t('updates.notChecked');
    return formatDateTime(new Date(updaterState.checkedAt).toISOString(), locale);
  }

  function progressText(): string {
    const done = formatMegabytes(updaterState.progress.downloaded, locale, t('unit.megabyte'));
    const total = updaterState.progress.total;
    return total === null
      ? t('updates.progressUnknown', { done })
      : t('updates.progress', {
          done,
          total: formatMegabytes(total, locale, t('unit.megabyte')),
        });
  }

  function toggleSidebar(): void {
    void updateSetting('sidebar_collapsed', !settingsState.values.sidebar_collapsed);
  }

  function toggleMotion(): void {
    void updateSetting('reduce_motion', !settingsState.values.reduce_motion);
  }

  function toggleTelemetry(): void {
    void updateSetting('telemetry_enabled', !settingsState.values.telemetry_enabled);
  }

  function toggleAutoUpdate(): void {
    void updateSetting('auto_update_check', !settingsState.values.auto_update_check);
  }

  function retry(): void {
    void loadSettings();
  }
</script>

<div class="pp-page">
  <header class="pp-page__header">
    <span class="pp-label">{t('kicker.preferences')}</span>
    <h1 class="pp-page__title">{t('settings.title')}</h1>
    <p class="pp-page__subtitle">{t('settings.subtitle')}</p>
  </header>

  <nav class="tabs" aria-label={t('settings.title')}>
    {#each SETTINGS_TABS as item (item)}
      <a
        href={settingsHref(item)}
        class:is-active={tab === item}
        aria-current={tab === item ? 'page' : undefined}
      >
        {t(TAB_KEYS[item])}
      </a>
    {/each}
  </nav>

  {#if tab !== 'diagnostics'}

  {#if !settingsState.loaded}
    <div class="notice" role="alert">
      <p>{settingsState.error ?? t('settings.offline')}</p>
      <Button onclick={retry}>{t('dashboard.refresh')}</Button>
    </div>
  {/if}

  {#if tab === 'appearance'}
  <section class="panel pp-enter">
    <h2 class="panel__title">{t('settings.appearance')}</h2>

    <div class="field field--stack">
      <div class="field__text">
        <span class="field__label">{t('palette.label')}</span>
        <span class="field__hint">{t('settings.palette.hint')}</span>
      </div>
      <PalettePicker />
    </div>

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
  {/if}

  {#if tab === 'interface'}
  <section class="panel pp-enter">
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
  {/if}

  {#if tab === 'privacy'}
  <section class="panel pp-enter">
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
  {/if}

  {#if tab === 'updates'}
  <section class="panel pp-enter">
    <h2 class="panel__title">{t('updates.title')}</h2>

    <div class="field">
      <div class="field__text">
        <span class="field__label">{t('updates.currentVersion')}</span>
        <span class="field__hint">{t('updates.hint')}</span>
      </div>
      <div class="versionBlock">
        <span class="pp-value">{version}</span>
        <span class="pp-label">API {apiVersion}</span>
      </div>
    </div>

    <label class="field field--toggle">
      <span class="field__text">
        <span class="field__label">{t('updates.autoCheck')}</span>
        <span class="field__hint">{t('updates.autoCheck.hint')}</span>
      </span>
      <input
        type="checkbox"
        role="switch"
        checked={settingsState.values.auto_update_check}
        onchange={toggleAutoUpdate}
      />
    </label>

    <div class="field">
      <div class="field__text">
        <span class="field__label">{t('updates.status')}</span>
        <span class="field__hint" data-state={updaterState.stage}>{statusText()}</span>
      </div>
      <Button
        variant="solid"
        onclick={() => void checkForUpdates()}
        disabled={checking || installing}
      >
        {checking ? t('updates.checking') : t('updates.check')}
      </Button>
    </div>

    <div class="field">
      <div class="field__text">
        <span class="field__label">{t('updates.lastCheck')}</span>
        <span class="field__hint">{lastCheckText()}</span>
      </div>
      <span class="pp-value">{t('updates.sourceValue')}</span>
    </div>

    {#if updaterState.available}
      <div class="field field--stack">
        <div class="releaseHead">
          <span class="pp-label">{t('updates.whatsNew')}</span>
          <span class="pp-value">
            {t('updates.versionPair', {
              current: updaterState.available.currentVersion,
              next: updaterState.available.version,
            })}
          </span>
        </div>

        {#if updaterState.available.notes.length > 0}
          <ul class="notes">
            {#each updaterState.available.notes as note, index (index)}
              <li>
                <span class="marker" aria-hidden="true"></span>
                {note}
              </li>
            {/each}
          </ul>
        {:else}
          <p class="field__hint">{t('updates.noNotes')}</p>
        {/if}

        {#if installing}
          <div class="progress">
            <span class="progress__bar" aria-hidden="true">
              <span class="progress__fill" style="width: {(ratio ?? 0) * 100}%"></span>
            </span>
            <span class="progress__text">
              {progressText()}
              {#if ratio !== null}
                · {formatPercent(ratio * 100, locale)}
              {/if}
            </span>
          </div>
        {:else if updaterState.stage === 'restart-required'}
          <p class="field__hint">{t('updates.wait')}</p>
        {:else}
          <div class="releaseActions">
            <Button variant="solid" onclick={() => void installAndRestart()}>
              {t('updates.install')}
            </Button>
            {#if updaterState.available.releasedAt}
              <span class="field__hint">
                {t('updates.availableDate', {
                  date: formatDateTime(updaterState.available.releasedAt, locale),
                })}
              </span>
            {/if}
          </div>
        {/if}
      </div>
    {/if}

    {#if updaterState.stage === 'error'}
      <div class="field field--stack">
        <p class="updateError" role="alert">{statusText()}</p>
        {#if updaterState.errorDetails}
          <p class="field__hint updateDetails">{updaterState.errorDetails}</p>
        {/if}
        <div class="releaseActions">
          <Button onclick={() => void checkForUpdates()}>{t('updates.retry')}</Button>
        </div>
      </div>
    {/if}

    <p class="signedNote">{t('updates.signed')}</p>
  </section>
  {/if}

  {:else}
    <Diagnostics />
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
  {/if}
</div>

<style>
  .tabs {
    display: flex;
    align-items: center;
    gap: var(--pp-space-5);
    border-bottom: 1px solid var(--pp-line);
  }

  .tabs a {
    padding: var(--pp-space-2) 2px var(--pp-space-2);
    margin-bottom: -1px;
    border-bottom: 2px solid transparent;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    transition: color var(--pp-transition), border-color var(--pp-transition);
  }

  .tabs a:hover {
    color: var(--pp-ink);
  }

  .tabs a.is-active {
    view-transition-name: pp-tab-active;
    color: var(--pp-ink);
    border-bottom-color: var(--pp-accent);
  }
  .panel {
    display: flex;
    flex-direction: column;
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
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

  .field--stack {
    flex-direction: column;
    align-items: stretch;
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
    transition: transform var(--pp-motion-base) var(--pp-ease-enter);
  }

  input[type='checkbox']:checked {
    background: var(--pp-toggle-on, var(--pp-ink));
    border-color: var(--pp-toggle-on, var(--pp-ink));
  }

  input[type='checkbox']:checked::after {
    transform: translateX(18px);
    background: var(--pp-toggle-knob-on, var(--pp-ink-inverse));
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
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    min-height: 16px;
  }

  .meta__status[data-state='error'] {
    color: var(--pp-danger);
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

  /* --- Обновления --- */

  .versionBlock {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 2px;
    flex: none;
  }

  .field--stack {
    flex-direction: column;
    align-items: stretch;
    gap: var(--pp-space-3);
  }

  .releaseHead {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--pp-space-3);
  }

  .notes {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
  }

  .notes li {
    display: flex;
    align-items: baseline;
    gap: var(--pp-space-3);
    color: var(--pp-ink-soft);
    font-size: var(--pp-text-small);
  }

  .marker {
    flex: none;
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--pp-ink-muted);
  }

  .releaseActions {
    display: flex;
    align-items: center;
    gap: var(--pp-space-4);
    flex-wrap: wrap;
  }

  .progress {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
  }

  .progress__bar {
    display: block;
    flex: 1 1 auto;
    height: 3px;
    background: var(--pp-line);
    border-radius: 999px;
    overflow: hidden;
  }

  .progress__fill {
    display: block;
    height: 100%;
    background: var(--pp-ink);
    transition: width var(--pp-transition);
  }

  .progress__text {
    flex: none;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-soft);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .updateError {
    color: var(--pp-danger);
    font-size: var(--pp-text-small);
  }

  .updateDetails {
    font-family: var(--pp-font-data);
    font-size: 11px;
    overflow-wrap: anywhere;
  }

  .signedNote {
    padding: var(--pp-space-3) var(--pp-space-5) var(--pp-space-4);
    color: var(--pp-ink-muted);
    font-size: 11px;
  }
</style>
