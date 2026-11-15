// Tests for js/core: router, format, prefs, dom (plan stage 2).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { setupDom } from './harness/dom.mjs';

const router = await import('/static/js/core/router.js');
const format = await import('/static/js/core/format.js');

test('parseHash: every address from plan 5.2 maps to a legacy tab', () => {
  const cases = [
    ['', 'dashboard', 'dashboard'],
    ['#/', 'dashboard', 'dashboard'],
    ['#/printers', 'printers', 'printers'],
    ['#/materials', 'materials', 'spools'],
    ['#/jobs', 'jobs', 'ops'],
    ['#/jobs?tab=history', 'jobs', 'history'],
    ['#/settings', 'settings', 'settings'],
  ];
  for (const [hash, name, tab] of cases) {
    const route = router.parseHash(hash);
    assert.equal(route.name, name, hash);
    assert.equal(route.tab, tab, hash);
    assert.equal(route.known, true, hash);
  }
});

test('parseHash: ids and settings sections', () => {
  assert.deepEqual(router.parseHash('#/printers/12').params, { id: '12' });
  assert.deepEqual(router.parseHash('#/materials/7').params, { id: '7' });
  assert.equal(router.parseHash('#/settings').params.section, 'tariffs');
  assert.equal(router.parseHash('#/settings/backups').params.section, 'backups');
  assert.equal(router.parseHash('#/settings').hash, '#/settings/tariffs');
});

test('parseHash: unknown or malformed addresses fall back to the overview', () => {
  for (const hash of ['#/nope', '#/printers/abc', '#/printers/1/extra', '#/settings/unknown', '#/jobs/3', '#/dashboard']) {
    const route = router.parseHash(hash);
    assert.equal(route.name, 'dashboard', hash);
    assert.equal(route.known, false, hash);
    assert.equal(route.hash, '#/');
  }
  assert.equal(router.parseHash('#/%E0%A4%A').known, false);
});

test('buildHash and hashForTab round-trip', () => {
  assert.equal(router.buildHash('printers', { id: 3 }), '#/printers/3');
  assert.equal(router.buildHash('jobs', {}, { tab: 'history' }), '#/jobs?tab=history');
  assert.equal(router.buildHash('settings', { section: 'backups' }), '#/settings/backups');
  assert.equal(router.buildHash('unknown'), '#/');
  assert.equal(router.hashForTab('spools'), '#/materials');
  assert.equal(router.hashForTab('ops'), '#/jobs');
  assert.equal(router.hashForTab('history'), '#/jobs?tab=history');
  assert.equal(router.hashForTab('maintenance'), '#/printers');
  assert.equal(router.hashForTab('dashboard'), '#/');
  assert.equal(router.hashForTab('whatever'), '#/');
  assert.equal(router.sectionForTab('history').name, 'jobs');
  assert.equal(router.sectionForTab('nope'), null);
});

function fakeWindow(initial = '') {
  const listeners = new Set();
  const win = {
    listeners,
    replaced: [],
    location: {
      _hash: initial,
      get hash() { return this._hash; },
      set hash(value) { this._hash = value; for (const fn of [...listeners]) fn(); },
    },
    history: { replaceState(_s, _t, url) { win.replaced.push(url); win.location._hash = url; } },
    addEventListener(type, fn) { if (type === 'hashchange') listeners.add(fn); },
    removeEventListener(type, fn) { listeners.delete(fn); },
  };
  return win;
}

test('createRouter: initial route, navigation, replace, stop', () => {
  const win = fakeWindow('');
  const seen = [];
  const r = router.createRouter({ win, onChange: (route, prev) => seen.push([route.name, prev?.name ?? null]) });
  r.start();
  r.start(); // idempotent
  assert.deepEqual(seen, [['dashboard', null]]);
  assert.equal(win.location.hash, '#/', 'empty hash is normalised');

  r.navigate('#/printers');
  r.navigate('/materials');
  r.navigate({ name: 'jobs', query: { tab: 'history' } });
  assert.deepEqual(seen.map(s => s[0]), ['dashboard', 'printers', 'materials', 'jobs']);
  assert.equal(r.current().tab, 'history');

  r.navigate('#/jobs?tab=history'); // same address: no duplicate callback
  assert.equal(seen.length, 4);

  r.navigate('#/settings/notifications', { replace: true });
  assert.equal(seen.at(-1)[0], 'settings');
  assert.ok(win.replaced.includes('#/settings/notifications'));

  win.location.hash = '#/broken/path';
  assert.equal(win.location.hash, '#/', 'unknown address is rewritten');
  assert.equal(seen.at(-1)[0], 'dashboard');

  r.stop();
  assert.equal(win.listeners.size, 0);
});

test('format: formatAgo handles seconds, minutes, hours, days and bad input', () => {
  const now = Date.parse('2026-11-15T12:00:00Z');
  assert.equal(format.formatAgo('2026-11-15T11:59:57Z', now), '3 с назад');
  assert.equal(format.formatAgo('2026-11-15T11:55:00Z', now), '5 мин назад');
  assert.equal(format.formatAgo('2026-11-15T09:00:00Z', now), '3 ч назад');
  assert.equal(format.formatAgo('2026-11-12T12:00:00Z', now), '3 дн назад');
  assert.equal(format.formatAgo('2026-11-15T11:59:50', now), '10 с назад', 'naive timestamps are UTC');
  assert.equal(format.formatAgo(new Date(now - 1000), now), '1 с назад');
  assert.equal(format.formatAgo('2026-11-15T13:00:00Z', now), '0 с назад', 'future clamps to zero');
  assert.equal(format.formatAgo(null, now), null);
  assert.equal(format.formatAgo('garbage', now), null);
});

test('format: printerFreshness never shows live state for offline or manual printers', () => {
  const now = Date.parse('2026-11-15T12:00:00Z');
  assert.equal(format.printerFreshness({ connection_type: 'offline' }, now).state, 'manual');
  assert.equal(format.printerFreshness({}, now).label, 'Ручной учёт');
  const online = format.printerFreshness({ connection_type: 'bambu_cloud', is_online: true, last_seen: '2026-11-15T11:59:57Z' }, now);
  assert.deepEqual([online.state, online.label], ['online', 'Онлайн · 3 с назад']);
  const offline = format.printerFreshness({ connection_type: 'bambu_local', is_online: false, last_seen: '2026-11-15T10:00:00Z' }, now);
  assert.deepEqual([offline.state, offline.label], ['offline', 'Офлайн · 2 ч назад']);
  assert.equal(format.printerFreshness({ connection_type: 'moonraker', is_online: false }, now).label, 'Офлайн · нет связи');
  assert.equal(format.printerFreshness({ connection_type: 'octoprint', is_online: true }, now).label, 'Онлайн');
});

test('format: fleetFreshness summarises the park', () => {
  const now = Date.parse('2026-11-15T12:00:00Z');
  assert.equal(format.fleetFreshness([], now).state, 'empty');
  assert.equal(format.fleetFreshness(undefined, now).state, 'empty');
  assert.equal(format.fleetFreshness([{ connection_type: 'offline' }], now).state, 'manual');
  const offline = format.fleetFreshness([{ connection_type: 'bambu_cloud', is_online: false, last_seen: '2026-11-15T11:58:00Z' }], now);
  assert.deepEqual([offline.state, offline.text], ['offline', 'Нет связи · ответ 2 мин назад']);
  assert.equal(format.fleetFreshness([{ connection_type: 'bambu_cloud', is_online: false }], now).text, 'Нет связи');
  const all = format.fleetFreshness([{ connection_type: 'bambu_cloud', is_online: true, last_seen: '2026-11-15T11:59:58Z' }], now);
  assert.deepEqual([all.state, all.text], ['online', 'Онлайн 1 из 1 · 2 с назад']);
  const partial = format.fleetFreshness([
    { connection_type: 'bambu_cloud', is_online: true },
    { connection_type: 'moonraker', is_online: false },
    { connection_type: 'offline' },
  ], now);
  assert.deepEqual([partial.state, partial.text, partial.offline], ['partial', 'Онлайн 1 из 2', 1]);
});

test('prefs: theme, density and storage failures', async () => {
  const dom = setupDom();
  try {
    const prefs = await import('/static/js/core/prefs.js');
    const root = dom.document.documentElement;
    assert.equal(prefs.getPref('missing', 'x'), 'x');
    assert.equal(prefs.setPref('k', 'v'), true);
    assert.equal(prefs.getPref('k'), 'v');

    assert.equal(prefs.applyTheme('dark', root), 'dark');
    assert.ok(root.classList.contains('dark'));
    assert.equal(prefs.applyTheme('weird', root), 'light');
    assert.ok(!root.classList.contains('dark'));

    assert.equal(prefs.readTheme(), 'light', 'no saved value and no system preference');
    prefs.setPref(prefs.PREF_KEYS.theme, 'dark');
    assert.equal(prefs.readTheme(), 'dark');

    assert.equal(prefs.applyDensity('compact', root), 'compact');
    assert.equal(root.getAttribute('data-density'), 'compact');
    assert.equal(prefs.applyDensity('x', root), 'comfortable');
    assert.equal(root.hasAttribute('data-density'), false);
    assert.equal(prefs.readDensity(), 'comfortable');
    prefs.setPref(prefs.PREF_KEYS.density, 'compact');
    assert.equal(prefs.readDensity(), 'compact');

    assert.equal(prefs.prefersReducedMotion(), false);

    // Blocked storage must never throw
    const blocked = { getItem() { throw new Error('blocked'); }, setItem() { throw new Error('blocked'); } };
    Object.defineProperty(window, 'localStorage', { value: blocked, configurable: true });
    assert.equal(prefs.getPref('k', 'fallback'), 'fallback');
    assert.equal(prefs.setPref('k', 'v'), false);
    assert.equal(prefs.readTheme(), 'light');
    window.matchMedia = () => { throw new Error('no media'); };
    assert.equal(prefs.prefersReducedMotion(), false);
    assert.equal(prefs.readTheme(), 'light');
  } finally {
    dom.dispose();
  }
});

test('prefs: system dark preference and reduced motion are honoured', async () => {
  const dom = setupDom({ reducedMotion: true });
  try {
    const prefs = await import('/static/js/core/prefs.js');
    assert.equal(prefs.prefersReducedMotion(), true);
    window.matchMedia = query => ({ matches: /prefers-color-scheme: dark/.test(query) });
    assert.equal(prefs.readTheme(), 'dark');
  } finally {
    dom.dispose();
  }
});

test('dom helpers: h escapes text, wires events; icon, setIcon, delegate', async () => {
  const dom = setupDom();
  try {
    const { h, icon, setIcon, delegate } = await import('/static/js/core/dom.js');
    let clicked = 0;
    const node = h('button', { class: 'a', type: 'button', hidden: true, skip: false, nothing: null, dataset: { id: '5' }, onClick: () => { clicked++; } },
      '<img src=x onerror=alert(1)>', null, [h('span', { text: 'inner' }), 7]);
    assert.equal(node.querySelector('img'), null, 'markup in text is not parsed');
    assert.ok(node.textContent.includes('<img src=x'));
    assert.equal(node.dataset.id, '5');
    assert.equal(node.hasAttribute('hidden'), true);
    assert.equal(node.hasAttribute('skip'), false);
    assert.equal(node.querySelector('span').textContent, 'inner');
    node.click();
    assert.equal(clicked, 1);

    const svg = icon('cpu', 'sm');
    assert.equal(svg.getAttribute('class'), 'pp-icon pp-icon-sm');
    assert.equal(svg.querySelector('use').getAttribute('href'), '/static/icons/sprite.svg#pp-cpu');
    assert.equal(icon('cpu').getAttribute('class'), 'pp-icon');
    setIcon(svg, 'moon');
    assert.ok(svg.querySelector('use').getAttribute('href').endsWith('#pp-moon'));
    setIcon(null, 'moon');
    setIcon(h('div'), 'moon');

    const root = h('div', {}, h('button', { 'data-action': 'go' }, h('b', {}, 'x')), h('p', {}, 'outside'));
    dom.document.body.append(root);
    const hits = [];
    const off = delegate(root, 'click', '[data-action]', (event, element) => hits.push(element.dataset.action));
    root.querySelector('b').click();
    root.querySelector('p').click();
    assert.deepEqual(hits, ['go']);
    off();
    root.querySelector('b').click();
    assert.equal(hits.length, 1);
  } finally {
    dom.dispose();
  }
});
