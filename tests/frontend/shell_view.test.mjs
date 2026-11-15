// Tests for js/views/shell.js against the real index.html markup.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { setupDom } from './harness/dom.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../src/print_pilot/static');
const indexHtml = readFileSync(path.join(root, 'index.html'), 'utf8').replace(/<script[\s\S]*?<\/script>/g, '');

const router = await import('/static/js/core/router.js');
const { initShell, toolbarFor, SECTION_TOOLBARS } = await import('/static/js/views/shell.js');

test('index.html: shell landmarks and the ids the legacy screens still use', () => {
  for (const id of [
    'pp-shell', 'pp-rail', 'pp-rail-nav', 'pp-rail-toggle', 'context-section-title', 'pp-palette-btn', 'pp-toolbar',
    'pp-toolbar-tabs', 'context-filter-row', 'context-primary-cta', 'context-primary-cta-text', 'global-search-input',
    'vault-preflight-input', 'clear-preflight-btn', 'spool-status-filter', 'spool-sort-select', 'btn-toggle-spool-archive',
    'view-toggle-grid', 'view-toggle-table', 'pp-statusbar', 'backend-status-badge', 'backend-status-db',
    'theme-toggle-btn', 'pp-density-btn', 'pp-notify-btn', 'pp-main', 'toast-container',
    'tab-content-dashboard', 'tab-content-spools', 'tab-content-printers', 'tab-content-ops', 'tab-content-history', 'tab-content-settings',
  ]) {
    assert.ok(indexHtml.includes(`id="${id}"`), `missing #${id}`);
  }
  assert.ok(!/<(header|main|aside)[\s>]/.test(indexHtml), 'no element selectors that the legacy stylesheet styles');
});

test('toolbarFor: primary action, tabs and controls per route', () => {
  const materials = toolbarFor(router.parseHash('#/materials'));
  assert.equal(materials.cta.action, 'openAddSpoolModal');
  assert.equal(materials.controls, true);
  assert.deepEqual(materials.tabs, []);

  const jobs = toolbarFor(router.parseHash('#/jobs'));
  assert.deepEqual(jobs.tabs.map(tab => [tab.label, tab.current]), [['Учёт расхода', true], ['История', false]]);
  assert.equal(jobs.cta.action, 'openLogJobModal');

  const history = toolbarFor(router.parseHash('#/jobs?tab=history'));
  assert.deepEqual(history.tabs.map(tab => tab.current), [false, true]);
  assert.equal(history.cta, null, 'history has no primary action');
  assert.equal(history.visible, true);

  const settings = toolbarFor(router.parseHash('#/settings/backups'));
  assert.deepEqual(settings.tabs.filter(tab => tab.current).map(tab => tab.section), ['backups']);
  assert.equal(settings.cta, null);

  assert.equal(toolbarFor(router.parseHash('#/printers/4')).cta.label, 'Добавить принтер');
  assert.equal(toolbarFor(router.parseHash('#/')).cta.label, 'Записать печать');
  assert.equal(toolbarFor({ name: 'unknown', params: {}, tab: 'x' }).visible, false);
  assert.ok(SECTION_TOOLBARS.materials.controls);
});

function boot(extra = {}) {
  const dom = setupDom({ html: indexHtml });
  const calls = [];
  const went = [];
  const state = {
    printers: [{ id: 1, name: 'P1S', connection_type: 'bambu_cloud', is_online: false }],
    spools: [{ id: 1, brand: 'A', material: 'PLA' }, { id: 2, brand: 'B', material: 'PETG', is_archived: true }],
    maintenance: [{ status: 'OVERDUE' }, { status: 'OK' }],
    ...extra,
  };
  const actions = new Proxy({}, { get: (_t, name) => (...args) => calls.push([name, ...args]) });
  return { dom, calls, went, state, actions };
}

test('initShell: rail, routing state, badges, toolbar and primary action', async () => {
  const { dom, calls, went, state, actions } = boot();
  try {
    const shell = initShell({ getState: () => state, actions, go: hash => went.push(hash) });
    const links = [...dom.document.querySelectorAll('.pp-rail__link')];
    assert.deepEqual(links.map(link => link.getAttribute('href')), ['#/', '#/printers', '#/materials', '#/jobs', '#/settings/tariffs']);
    assert.ok(links.every(link => link.title));

    shell.setRoute(router.parseHash('#/materials'));
    assert.equal(dom.document.querySelector('.pp-rail__link[aria-current="page"]').dataset.section, 'materials');
    assert.equal(dom.document.getElementById('context-section-title').textContent, 'Материалы');
    assert.equal(dom.document.title, 'Материалы · PrintPilot');
    assert.equal(dom.document.getElementById('pp-shell').dataset.section, 'materials');
    assert.equal(dom.document.getElementById('context-filter-row').hidden, false);
    assert.equal(dom.document.getElementById('pp-toolbar-tabs').hidden, true);
    assert.equal(dom.document.getElementById('context-primary-cta-text').textContent, 'Новая катушка');
    dom.document.getElementById('context-primary-cta').click();
    assert.deepEqual(calls.at(-1), ['openAddSpoolModal']);

    shell.setRoute(router.parseHash('#/jobs?tab=history'));
    const tabs = [...dom.document.querySelectorAll('#pp-toolbar-tabs a')];
    assert.deepEqual(tabs.map(tab => tab.getAttribute('href')), ['#/jobs', '#/jobs?tab=history']);
    assert.equal(tabs[1].getAttribute('aria-current'), 'page');
    assert.equal(tabs[0].hasAttribute('aria-current'), false);
    assert.equal(dom.document.getElementById('context-filter-row').hidden, true);
    assert.equal(dom.document.getElementById('context-primary-cta').hidden, true);
    const before = calls.length;
    dom.document.getElementById('context-primary-cta').click();
    assert.equal(calls.length, before, 'no primary action on history, even if the hidden button is clicked');

    shell.setRoute(router.parseHash('#/printers'));
    assert.equal(dom.document.getElementById('context-primary-cta').hidden, false);
    assert.equal(dom.document.getElementById('pp-toolbar').hidden, false);

    // Badges follow the data
    shell.updateBadges(state);
    assert.equal(dom.document.getElementById('badge-spool-count').textContent, '1');
    assert.equal(dom.document.getElementById('badge-spool-count').hidden, false);
    assert.equal(dom.document.getElementById('badge-maint-alert').textContent, '1');
    shell.updateBadges({ spools: [], maintenance: [] });
    assert.equal(dom.document.getElementById('badge-spool-count').hidden, true);
    assert.equal(dom.document.getElementById('badge-maint-alert').hidden, true);
  } finally {
    dom.dispose();
  }
});

test('initShell: rail state is remembered and toggles aria-expanded', async () => {
  const { dom, state, actions } = boot();
  try {
    window.localStorage.setItem('printpilot_rail', 'open');
    const shell = initShell({ getState: () => state, actions, go() {} });
    const toggle = dom.document.getElementById('pp-rail-toggle');
    const shellEl = dom.document.getElementById('pp-shell');
    assert.equal(shellEl.dataset.rail, 'open');
    assert.equal(toggle.getAttribute('aria-expanded'), 'true');
    toggle.click();
    assert.equal(shellEl.dataset.rail, 'closed');
    assert.equal(toggle.getAttribute('aria-expanded'), 'false');
    assert.equal(toggle.getAttribute('aria-label'), 'Развернуть меню');
    assert.equal(window.localStorage.getItem('printpilot_rail'), 'closed');
    shell.toggleRail();
    assert.equal(shellEl.dataset.rail, 'open');
    shell.setRail(false, { persist: false });
    assert.equal(window.localStorage.getItem('printpilot_rail'), 'open');
  } finally {
    dom.dispose();
  }
});

test('initShell: theme and density persist and update the status bar', async () => {
  const { dom, state, actions } = boot();
  try {
    const shell = initShell({ getState: () => state, actions, go() {} });
    const root = dom.document.documentElement;
    assert.equal(shell.getTheme(), 'light');
    assert.equal(shell.setTheme('dark'), 'dark');
    assert.ok(root.classList.contains('dark'));
    assert.equal(window.localStorage.getItem('printpilot_theme'), 'dark');
    assert.equal(dom.document.getElementById('theme-toggle-text').textContent, 'Светлая тема');

    assert.equal(shell.getDensity(), 'comfortable');
    dom.document.getElementById('pp-density-btn').click();
    assert.equal(shell.getDensity(), 'compact');
    assert.equal(root.getAttribute('data-density'), 'compact');
    assert.equal(window.localStorage.getItem('printpilot_density'), 'compact');
    dom.document.getElementById('pp-density-btn').click();
    assert.equal(shell.getDensity(), 'comfortable');
  } finally {
    dom.dispose();
  }
});

test('initShell: Ctrl+K and the top bar button open the palette; notifications button runs its action', async () => {
  const { dom, calls, went, state, actions } = boot();
  try {
    const shell = initShell({ getState: () => state, actions, go: hash => went.push(hash) });
    assert.equal(shell.palette.isOpen(), false);
    const press = init => dom.document.dispatchEvent(new window.KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));

    press({ key: 'k', ctrlKey: true });
    assert.equal(shell.palette.isOpen(), true);
    press({ key: 'K', ctrlKey: true });
    assert.equal(shell.palette.isOpen(), false, 'Ctrl+K toggles');
    press({ key: 'k', metaKey: true });
    assert.equal(shell.palette.isOpen(), true, 'Cmd+K works too');
    shell.palette.close();
    press({ key: 'k' });
    press({ key: 'k', ctrlKey: true, altKey: true });
    assert.equal(shell.palette.isOpen(), false, 'plain K and Ctrl+Alt+K are ignored');

    dom.document.getElementById('pp-palette-btn').click();
    assert.equal(shell.palette.isOpen(), true);
    const input = dom.document.querySelector('#pp-palette input');
    input.value = 'p1s';
    input.dispatchEvent(new window.Event('input'));
    assert.equal(dom.document.querySelectorAll('#pp-palette [role="option"]').length, 1);
    input.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.deepEqual(went, ['#/printers/1']);

    dom.document.getElementById('pp-notify-btn').click();
    assert.deepEqual(calls.at(-1), ['openNotifications']);
  } finally {
    dom.dispose();
  }
});

test('initShell: tolerates markup without a shell (legacy or test pages)', async () => {
  const dom = setupDom();
  try {
    const shell = initShell({ getState: () => undefined, actions: {}, go() {} });
    shell.setRoute(router.parseHash('#/materials'));
    shell.updateBadges({});
    shell.toggleRail();
    assert.equal(shell.getTheme(), 'light');
  } finally {
    dom.dispose();
  }
});
