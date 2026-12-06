<script lang="ts">
  import { t } from '$lib/i18n';
  import type { ThemePreference } from '$lib/api/types';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';

  let { compact = false }: { compact?: boolean } = $props();

  const options: readonly ThemePreference[] = ['system', 'light', 'dark'];

  const SHORT_KEYS = {
    system: 'theme.short.system',
    light: 'theme.short.light',
    dark: 'theme.short.dark',
  } as const;

  const FULL_KEYS = {
    system: 'theme.system',
    light: 'theme.light',
    dark: 'theme.dark',
  } as const;

  function choose(value: ThemePreference): void {
    if (value === settingsState.values.theme) return;
    void updateSetting('theme', value);
  }
</script>

<div class="segmented" role="radiogroup" aria-label={t('theme.label')}>
  {#each options as option (option)}
    <button
      type="button"
      role="radio"
      aria-checked={settingsState.values.theme === option}
      class:active={settingsState.values.theme === option}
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
    font-family: var(--pp-label-font);
    font-size: 11px;
    letter-spacing: var(--pp-label-tracking);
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
