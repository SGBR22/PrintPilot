<script lang="ts">
  import { routerState } from '$app/router.svelte';
  import { t } from '$lib/i18n';
  import type { TranslationKey } from '$lib/i18n';
  import { systemState } from '$lib/stores/system.svelte';
  import LocaleToggle from '$lib/ui/LocaleToggle.svelte';
  import StatusDot from '$lib/ui/StatusDot.svelte';
  import ThemeToggle from '$lib/ui/ThemeToggle.svelte';

  const TITLES: Record<string, TranslationKey> = {
    dashboard: 'dashboard.title',
    printers: 'printers.title',
    materials: 'materials.title',
    settings: 'settings.title',
    'not-found': 'notFound.title',
  };

  const statusKey = $derived<TranslationKey>(
    systemState.status === 'online'
      ? 'status.online'
      : systemState.status === 'offline'
        ? 'status.offline'
        : 'status.connecting',
  );

  const titleKey = $derived<TranslationKey>(
    TITLES[routerState.route] ?? 'dashboard.title',
  );
</script>

<header class="topbar">
  <div class="topbar__title">
    <span class="pp-label">{t('app.title')}</span>
    <h1>{t(titleKey)}</h1>
  </div>

  <div class="topbar__tools">
    <StatusDot status={systemState.status} label={t(statusKey)} />
    <span class="topbar__divider" aria-hidden="true"></span>
    <ThemeToggle compact />
    <LocaleToggle compact />
  </div>
</header>

<style>
  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-4);
    height: var(--pp-topbar-height);
    flex: none;
    padding: 0 var(--pp-space-6);
    border-bottom: 1px solid var(--pp-line);
    background: var(--pp-bg);
  }

  .topbar__title {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .topbar__title h1 {
    font-size: 17px;
    font-weight: 500;
    letter-spacing: -0.01em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .topbar__tools {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    flex: none;
  }

  .topbar__divider {
    width: 1px;
    height: 18px;
    background: var(--pp-line);
  }

  @media (max-width: 760px) {
    .topbar {
      padding: 0 var(--pp-space-4);
    }

    .topbar__title .pp-label {
      display: none;
    }
  }
</style>
