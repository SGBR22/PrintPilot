// Hash router (docs/plans/UI_REBRAND_PLAN.md, 5.2). Pure parsing/building plus a thin
// window-bound controller. Every address maps to one legacy "tab" so the v0.4 screens
// keep working inside the new shell until they are rewritten.

export const SETTINGS_SECTIONS = [
  { id: 'tariffs', label: 'Тарифы' },
  { id: 'backups', label: 'Резервные копии' },
  { id: 'notifications', label: 'Уведомления' },
  { id: 'appearance', label: 'Внешний вид' },
];

export const SECTIONS = [
  { name: 'dashboard', tab: 'dashboard', path: '/', title: 'Обзор', icon: 'layout-dashboard' },
  { name: 'printers', tab: 'printers', path: '/printers', title: 'Парк', icon: 'cpu' },
  { name: 'materials', tab: 'spools', path: '/materials', title: 'Материалы', icon: 'disc-3' },
  { name: 'jobs', tab: 'ops', path: '/jobs', title: 'Задания', icon: 'clipboard-list' },
  { name: 'settings', tab: 'settings', path: '/settings', title: 'Настройки', icon: 'settings' },
];

const TAB_ALIASES = { maintenance: 'printers' };
const DEFAULT_SETTINGS_SECTION = SETTINGS_SECTIONS[0].id;

function bySection(name) {
  return SECTIONS.find(section => section.name === name);
}

/** Returns the section record that owns a legacy tab id ('spools' -> materials). */
export function sectionForTab(tabId) {
  const tab = TAB_ALIASES[tabId] || tabId;
  if (tab === 'history') return bySection('jobs');
  return SECTIONS.find(section => section.tab === tab) || null;
}

/**
 * Parses a location hash into a route. Unknown addresses fall back to the overview with
 * `known: false` so the caller can rewrite the URL.
 * @returns {{name: string, tab: string, title: string, params: {id?: string, section?: string},
 *   query: Record<string, string>, known: boolean, hash: string}}
 */
export function parseHash(hash) {
  const raw = String(hash || '').replace(/^#/, '');
  const [pathPart, queryPart = ''] = raw.split('?');
  const segments = pathPart.split('/').filter(Boolean).map(part => {
    try { return decodeURIComponent(part); } catch (error) { return part; }
  });
  const query = Object.fromEntries(new URLSearchParams(queryPart));
  const fallback = () => ({ ...routeOf('dashboard'), params: {}, query: {}, known: false, hash: '#/' });

  if (!segments.length) return { ...routeOf('dashboard'), params: {}, query, known: true, hash: buildHash('dashboard', {}, query) };
  const section = bySection(segments[0] === 'overview' ? 'dashboard' : segments[0]);
  if (!section || segments[0] === 'dashboard') return fallback();

  const [, second, ...rest] = segments;
  if (rest.length) return fallback();
  const params = {};
  let name = section.name;
  if (name === 'printers' || name === 'materials') {
    if (second !== undefined) {
      if (!/^\d+$/.test(second)) return fallback();
      params.id = second;
    }
  } else if (name === 'settings') {
    params.section = second === undefined ? DEFAULT_SETTINGS_SECTION : second;
    if (!SETTINGS_SECTIONS.some(item => item.id === params.section)) return fallback();
  } else if (second !== undefined) {
    return fallback();
  }

  const route = routeOf(name);
  if (name === 'jobs' && query.tab === 'history') route.tab = 'history';
  return { ...route, params, query, known: true, hash: buildHash(name, params, query) };
}

function routeOf(name) {
  const section = bySection(name);
  return { name: section.name, tab: section.tab, title: section.title };
}

/** Builds a canonical hash such as `#/printers/3` or `#/jobs?tab=history`. */
export function buildHash(name, params = {}, query = {}) {
  const section = bySection(name);
  if (!section) return '#/';
  let path = section.path;
  if (params.id !== undefined && params.id !== null && params.id !== '') path += `/${encodeURIComponent(params.id)}`;
  else if (name === 'settings') path += `/${encodeURIComponent(params.section || DEFAULT_SETTINGS_SECTION)}`;
  const search = new URLSearchParams(query).toString();
  return `#${path}${search ? `?${search}` : ''}`;
}

/** Hash for a legacy tab id, used by the `switchTab` compatibility wrapper. */
export function hashForTab(tabId) {
  if (tabId === 'history') return buildHash('jobs', {}, { tab: 'history' });
  const section = sectionForTab(tabId);
  return section ? buildHash(section.name) : '#/';
}

/**
 * Creates the router bound to a window. `onChange(route, previous)` runs for the initial
 * address and after every hash change (links, Back/Forward, manual edits).
 */
export function createRouter({ win = window, onChange }) {
  let current = null;
  let started = false;

  function handle() {
    const route = parseHash(win.location.hash);
    if (!route.known || win.location.hash !== route.hash) {
      win.history.replaceState(null, '', route.hash);
    }
    const previous = current;
    current = route;
    onChange(route, previous);
  }

  return {
    start() {
      if (started) return;
      started = true;
      win.addEventListener('hashchange', handle);
      handle();
    },
    stop() {
      win.removeEventListener('hashchange', handle);
      started = false;
    },
    /** Navigates to a hash (`#/printers`) or a route name with params. */
    navigate(target, { replace = false } = {}) {
      const hash = typeof target === 'string'
        ? (target.startsWith('#') ? target : `#${target}`)
        : buildHash(target.name, target.params, target.query);
      if (win.location.hash === hash) return;
      if (replace) {
        win.history.replaceState(null, '', hash);
        handle();
      } else {
        win.location.hash = hash;
      }
    },
    current: () => current,
  };
}
