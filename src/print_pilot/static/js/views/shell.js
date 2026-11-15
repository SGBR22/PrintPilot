// Application shell: icon rail, top bar, section toolbar, status bar and the palette.
// Markup is in index.html; this module renders the rail, keeps it in sync with the router
// and exposes small setters that the legacy screens (app.js) call instead of poking at
// the old header elements directly.
import { SECTIONS, SETTINGS_SECTIONS, buildHash } from '../core/router.js';
import { h, icon, setIcon } from '../core/dom.js';
import {
  PREF_KEYS, getPref, setPref, applyTheme, readTheme, applyDensity, readDensity,
} from '../core/prefs.js';
import { createPalette } from '../ui/palette.js';
import { createStatusBar } from '../ui/statusbar.js';
import { createCommandSource } from './commands.js';

/** Per-section toolbar: primary action, tabs. `action` is a key of the `actions` object. */
export const SECTION_TOOLBARS = {
  dashboard: { cta: { label: 'Записать печать', action: 'openLogJobModal' } },
  printers: { cta: { label: 'Добавить принтер', action: 'openAddPrinterModal' } },
  materials: { cta: { label: 'Новая катушка', action: 'openAddSpoolModal' }, controls: true },
  jobs: {
    cta: { label: 'Записать печать', action: 'openLogJobModal' },
    tabs: [
      { label: 'Учёт расхода', hash: buildHash('jobs'), tab: 'ops' },
      { label: 'История', hash: buildHash('jobs', {}, { tab: 'history' }), tab: 'history' },
    ],
  },
  settings: {
    tabs: SETTINGS_SECTIONS.map(item => ({
      label: item.label, hash: buildHash('settings', { section: item.id }), section: item.id,
    })),
  },
};

/** Which toolbar items are visible for a route (pure, covered by tests). */
export function toolbarFor(route) {
  const spec = SECTION_TOOLBARS[route.name] || {};
  const tabs = (spec.tabs || []).map(tab => ({
    ...tab,
    current: tab.section ? tab.section === route.params?.section : tab.tab === route.tab,
  }));
  const cta = spec.cta && route.tab !== 'history' ? spec.cta : null;
  return { cta, tabs, controls: !!spec.controls, visible: !!(cta || tabs.length || spec.controls) };
}

/**
 * @param {{getState: () => any, actions: Record<string, Function>, go: (hash: string) => void}} deps
 */
export function initShell({ getState, actions, go }) {
  const shell = document.getElementById('pp-shell');
  const railNav = document.getElementById('pp-rail-nav');
  const toggle = document.getElementById('pp-rail-toggle');
  const title = document.getElementById('context-section-title');
  const toolbar = document.getElementById('pp-toolbar');
  const tabsHost = document.getElementById('pp-toolbar-tabs');
  const controls = document.getElementById('context-filter-row');
  const cta = document.getElementById('context-primary-cta');
  const ctaText = document.getElementById('context-primary-cta-text');
  const paletteButton = document.getElementById('pp-palette-btn');

  const statusBar = createStatusBar(document);
  let theme = applyTheme(readTheme());
  let density = applyDensity(readDensity());
  let currentCta = null;

  const state = () => ({ ...(getState() || {}), theme, density });
  const palette = createPalette({
    getCommands: createCommandSource({ getState: state, go, actions }),
  });

  // --- rail -------------------------------------------------------------
  if (railNav) {
    railNav.replaceChildren(...SECTIONS.map(section => {
      const badge = section.name === 'materials'
        ? h('span', { id: 'badge-spool-count', class: 'pp-rail__badge', hidden: true, 'aria-label': 'Активных катушек' }, '0')
        : section.name === 'printers'
          ? h('span', { id: 'badge-maint-alert', class: 'pp-rail__badge pp-rail__badge-warn', hidden: true, 'aria-label': 'Просроченных регламентов' }, '0')
          : null;
      return h('a', {
        class: 'pp-rail__link', href: buildHash(section.name), title: section.title,
        dataset: { section: section.name },
      }, icon(section.icon), h('span', { class: 'pp-rail__label' }, section.title), badge);
    }));
  }

  function setRail(open, { persist = true } = {}) {
    if (shell) shell.dataset.rail = open ? 'open' : 'closed';
    toggle?.setAttribute('aria-expanded', String(open));
    toggle?.setAttribute('aria-label', open ? 'Свернуть меню' : 'Развернуть меню');
    setIcon(toggle, open ? 'panel-left-close' : 'panel-left-open');
    if (persist) setPref(PREF_KEYS.rail, open ? 'open' : 'closed');
  }
  setRail(getPref(PREF_KEYS.rail, 'closed') === 'open', { persist: false });
  toggle?.addEventListener('click', () => setRail(shell?.dataset.rail !== 'open'));

  // --- toolbar, title ---------------------------------------------------
  cta?.addEventListener('click', () => {
    if (currentCta) actions[currentCta.action]?.();
  });
  paletteButton?.addEventListener('click', () => palette.open());

  function setRoute(route) {
    railNav?.querySelectorAll('.pp-rail__link').forEach(link => {
      if (link.dataset.section === route.name) link.setAttribute('aria-current', 'page');
      else link.removeAttribute('aria-current');
    });
    if (shell) shell.dataset.section = route.name;
    if (title) title.textContent = route.title;
    document.title = `${route.title} · PrintPilot`;

    const view = toolbarFor(route);
    currentCta = view.cta;
    if (toolbar) toolbar.hidden = !view.visible;
    if (controls) controls.hidden = !view.controls;
    if (cta) cta.hidden = !view.cta;
    if (ctaText && view.cta) ctaText.textContent = view.cta.label;
    if (tabsHost) {
      tabsHost.hidden = !view.tabs.length;
      tabsHost.replaceChildren(...view.tabs.map(tab => h('a', {
        class: 'pp-tab', href: tab.hash, 'aria-current': tab.current ? 'page' : false,
      }, tab.label)));
    }
  }

  function updateBadges(appState) {
    const spools = document.getElementById('badge-spool-count');
    if (spools) {
      const count = (appState.spools || []).filter(spool => !spool.is_archived).length;
      spools.textContent = String(count);
      spools.hidden = count === 0;
    }
    const overdue = (appState.maintenance || []).filter(task => task.status === 'OVERDUE').length;
    const alert = document.getElementById('badge-maint-alert');
    if (alert) {
      alert.textContent = String(overdue);
      alert.hidden = overdue === 0;
    }
  }

  // --- theme / density --------------------------------------------------
  statusBar.setTheme(theme);
  statusBar.setDensity(density);

  function setTheme(next) {
    theme = applyTheme(next);
    setPref(PREF_KEYS.theme, theme);
    statusBar.setTheme(theme);
    return theme;
  }

  function setDensity(next) {
    density = applyDensity(next);
    setPref(PREF_KEYS.density, density);
    statusBar.setDensity(density);
    return density;
  }

  document.getElementById('pp-density-btn')?.addEventListener('click', () => {
    setDensity(density === 'compact' ? 'comfortable' : 'compact');
  });
  document.getElementById('pp-notify-btn')?.addEventListener('click', () => actions.openNotifications?.());

  // --- global shortcuts ---------------------------------------------------
  document.addEventListener('keydown', event => {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      palette.toggle();
    }
  });

  return {
    palette, statusBar, setRoute, updateBadges, setTheme, setDensity,
    getTheme: () => theme,
    getDensity: () => density,
    toggleRail: () => setRail(shell?.dataset.rail !== 'open'),
    setRail,
  };
}
