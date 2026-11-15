// Sanity tests for the frontend test stand itself (docs/plans/UI_REBRAND_PLAN.md, 9.4).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { setupDom } from './harness/dom.mjs';

test('loader resolves browser-absolute imports and nested module graphs', async () => {
  const api = await import('/static/js/api.js');
  assert.equal(api.escapeHtml('<b>"x"</b>'), '&lt;b&gt;&quot;x&quot;&lt;/b&gt;');
  // dashboard.js imports ./api.js (relative, with a cache-busting query in app.js)
  const dashboard = await import('/static/js/dashboard.js?v=2');
  assert.equal(typeof dashboard.renderDashboard, 'function');
});

test('real module renders into the test DOM', async () => {
  const dom = setupDom({ html: '<body><div id="dashboard-container"></div></body>' });
  try {
    const { renderDashboard } = await import('/static/js/dashboard.js?v=2');
    renderDashboard({ printers: [], spools: [], jobs: [], maintenance: [] });
    const html = dom.document.getElementById('dashboard-container').innerHTML;
    assert.ok(html.length > 0, 'dashboard should render markup for an empty workshop');
  } finally {
    dom.dispose();
  }
});

test('browser API stubs: animate, view transitions, matchMedia', async () => {
  const dom = setupDom({ reducedMotion: true });
  try {
    const el = dom.document.createElement('div');
    dom.document.body.appendChild(el);
    await el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 160 }).finished;
    assert.equal(dom.calls.animate.length, 1);
    assert.equal(dom.calls.animate[0].options.duration, 160);

    let updated = false;
    await dom.document.startViewTransition(() => { updated = true; }).finished;
    assert.equal(updated, true);
    assert.equal(dom.calls.viewTransitions, 1);

    assert.equal(window.matchMedia('(prefers-reduced-motion: reduce)').matches, true);
    assert.equal(window.matchMedia('(min-width: 768px)').matches, false);
  } finally {
    dom.dispose();
  }
});

test('dialog element is available for the layer components', () => {
  const dom = setupDom();
  try {
    const dialog = dom.document.createElement('dialog');
    dom.document.body.appendChild(dialog);
    assert.equal(typeof dialog.showModal, 'function');
    dialog.showModal();
    assert.equal(dialog.open, true);
    dialog.close();
    assert.equal(dialog.open, false);
  } finally {
    dom.dispose();
  }
});

test('dispose restores globals so tests stay isolated', () => {
  const before = typeof globalThis.document;
  const dom = setupDom();
  assert.equal(typeof globalThis.document, 'object');
  dom.dispose();
  assert.equal(typeof globalThis.document, before);
});
