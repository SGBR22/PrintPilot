<script lang="ts">
  import { routeHref, settingsHref } from '$app/router';
  import { routerState } from '$app/router.svelte';
  import type { RouteId } from '$app/router';
  import { routeSection } from '$app/router';
  import { t } from '$lib/i18n';
  import type { TranslationKey } from '$lib/i18n';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';
  import { systemState } from '$lib/stores/system.svelte';
  import StatusDot from '$lib/ui/StatusDot.svelte';

  interface NavItem {
    route: RouteId;
    labelKey: TranslationKey;
    icon: string;
  }

  const items: readonly NavItem[] = [
    {
      route: 'dashboard',
      labelKey: 'nav.dashboard',
      icon: 'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
    },
    {
      route: 'printers',
      labelKey: 'nav.printers',
      icon: 'M5 4h14v7H5z M3 11h18v6h-4 M7 17h10v4H7z',
    },
    {
      route: 'materials',
      labelKey: 'nav.materials',
      icon: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18 M12 7.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9',
    },
    {
      route: 'history',
      labelKey: 'nav.history',
      icon: 'M4 12a8 8 0 1 0 2.5-5.8 M4 4v4h4 M12 8v4.5l3 2',
    },
    {
      route: 'lab',
      labelKey: 'nav.lab',
      icon: 'M9 3h6 M10 3v6L4.5 19a1.5 1.5 0 0 0 1.3 2h12.4a1.5 1.5 0 0 0 1.3-2L14 9V3 M7 15h10',
    },
    {
      route: 'assistant',
      labelKey: 'nav.assistant',
      icon: 'M4 5h16v11H10l-5 4v-4H4z M8 9.5h8 M8 12.5h5',
    },
    {
      route: 'settings',
      labelKey: 'nav.settings',
      icon: 'M4 7h9 M17 7h3 M4 17h5 M13 17h7 M15 4v6 M9 14v6',
    },
  ];

  const collapsed = $derived(settingsState.values.sidebar_collapsed);
  const section = $derived(routeSection(routerState.route));
  const statusKey = $derived<TranslationKey>(
    systemState.status === 'online'
      ? 'status.online'
      : systemState.status === 'offline'
        ? 'status.offline'
        : 'status.connecting',
  );

  function toggle(): void {
    void updateSetting('sidebar_collapsed', !collapsed);
  }
</script>

<aside class="sidebar" class:is-collapsed={collapsed} aria-label={t('app.title')}>
  <a class="brand" href="#/dashboard" title={t('app.title')}>
    <span class="brand__mark" aria-hidden="true"></span>
    <span class="brand__text">
      <span class="brand__name">PrintPilot</span>
      <span class="brand__sub">STUDIO</span>
    </span>
  </a>

  <nav class="nav">
    <ul>
      {#each items as item (item.route)}
        <li>
          <a
            href={routeHref(item.route)}
            class:active={section === item.route}
            aria-current={section === item.route ? 'page' : undefined}
            title={collapsed ? t(item.labelKey) : undefined}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d={item.icon} />
            </svg>
            <span class="nav__label">{t(item.labelKey)}</span>
          </a>
        </li>
      {/each}
    </ul>
  </nav>

  <div class="footer">
    <a
      class="status-link"
      href={settingsHref('diagnostics')}
      title={t(statusKey)}
      aria-label={`${t('diagnostics.title')}: ${t(statusKey)}`}
    >
      <StatusDot status={systemState.status} label={t(statusKey)} compact={collapsed} />
    </a>

    <button
      type="button"
      class="collapse"
      onclick={toggle}
      aria-label={collapsed ? t('nav.expand') : t('nav.collapse')}
      title={collapsed ? t('nav.expand') : t('nav.collapse')}
    >
      <span class="collapse__glyph" aria-hidden="true">{collapsed ? '+' : '−'}</span>
      <span class="nav__label">{t('nav.collapse')}</span>
    </button>
  </div>
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-6);
    width: var(--pp-sidebar-width);
    flex: none;
    padding: var(--pp-space-5) var(--pp-space-4);
    background: var(--pp-sidebar-bg);
    backdrop-filter: var(--pp-glass-blur);
    border-right: 1px solid var(--pp-sidebar-line);
    transition: width var(--pp-transition);
  }

  .sidebar.is-collapsed {
    width: var(--pp-sidebar-width-collapsed);
    padding-inline: var(--pp-space-2);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    padding: var(--pp-space-2);
    border-radius: var(--pp-radius-sm);
  }

  .brand__mark {
    width: 18px;
    height: 18px;
    flex: none;
    border-radius: 50%;
    border: 1px solid var(--pp-ink);
    background:
      radial-gradient(var(--pp-ink) 1.5px, transparent 1.6px) 0 0 / 5px 5px;
  }

  .brand__text {
    display: flex;
    flex-direction: column;
    line-height: 1.1;
    white-space: nowrap;
    overflow: hidden;
  }

  .brand__name {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .brand__sub {
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.3em;
    color: var(--pp-ink-muted);
  }

  .nav ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .nav a {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    padding: 10px var(--pp-space-3);
    border-radius: var(--pp-radius-control);
    color: var(--pp-ink-soft);
    border-left: 2px solid transparent;
    transition: background var(--pp-transition), color var(--pp-transition);
    white-space: nowrap;
  }

  .nav a:hover {
    background: var(--pp-surface-2);
    color: var(--pp-ink);
  }

  .nav a.active {
    /* Подложка активного пункта «перетекает» между пунктами при смене экрана. */
    view-transition-name: pp-nav-active;
    color: var(--pp-nav-active-ink);
    background: var(--pp-nav-active-bg);
    border-left-color: var(--pp-nav-active-bar);
  }

  svg {
    width: 18px;
    height: 18px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .nav__label {
    font-size: 14px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .is-collapsed .brand__text,
  .is-collapsed .nav__label {
    display: none;
  }

  .is-collapsed .nav a {
    justify-content: center;
    padding-inline: 0;
  }

  .footer {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-1);
    margin-top: auto;
  }

  .status-link {
    display: flex;
    align-items: center;
    padding: 10px var(--pp-space-3);
    border-top: 1px solid var(--pp-line);
    color: var(--pp-ink-muted);
    transition: color var(--pp-transition);
  }

  .status-link:hover {
    color: var(--pp-ink);
  }

  .is-collapsed .status-link {
    justify-content: center;
    padding-inline: 0;
  }

  .collapse {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    padding: 10px var(--pp-space-3);
    border-top: 1px solid var(--pp-line);
    color: var(--pp-ink-muted);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    white-space: nowrap;
  }

  .collapse:hover {
    color: var(--pp-ink);
  }

  .collapse__glyph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    flex: none;
    border: 1px solid var(--pp-line-strong);
    border-radius: 50%;
    font-size: 12px;
    line-height: 1;
  }

  .is-collapsed .collapse {
    justify-content: center;
    padding-inline: 0;
  }
</style>
