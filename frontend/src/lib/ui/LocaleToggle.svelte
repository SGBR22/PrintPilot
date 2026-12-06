<script lang="ts">
  import { t } from '$lib/i18n';
  import type { LocaleCode } from '$lib/api/types';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';

  let { compact = false }: { compact?: boolean } = $props();

  const options: readonly LocaleCode[] = ['ru', 'en'];

  const SHORT_KEYS = { ru: 'locale.short.ru', en: 'locale.short.en' } as const;
  const FULL_KEYS = { ru: 'locale.ru', en: 'locale.en' } as const;

  function choose(value: LocaleCode): void {
    if (value === settingsState.values.locale) return;
    void updateSetting('locale', value);
  }
</script>

<div class="segmented" role="radiogroup" aria-label={t('locale.label')}>
  {#each options as option (option)}
    <button
      type="button"
      role="radio"
      aria-checked={settingsState.values.locale === option}
      class:active={settingsState.values.locale === option}
      title={t(FULL_KEYS[option])}
      onclick={() => choose(option)}
    >
      {compact ? t(SHORT_KEYS[option]) : t(FULL_KEYS[option])}
    </button>
  {/each}
</div>

<style>
  .segmented {
    display: inline-flex;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-control);
    overflow: hidden;
  }

  button {
    padding: 6px 10px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.12em;
    color: var(--pp-ink-muted);
    border-right: 1px solid var(--pp-line);
    transition: background var(--pp-transition), color var(--pp-transition);
  }

  button:last-child {
    border-right: 0;
  }

  button:hover {
    color: var(--pp-ink);
  }

  button.active {
    background: var(--pp-surface-2);
    color: var(--pp-ink);
  }
</style>
