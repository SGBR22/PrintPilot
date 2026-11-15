// Tests for js/ui (dialog, transition, palette, statusbar) and js/views/commands.js.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { setupDom } from './harness/dom.mjs';

const tick = (ms = 0) => new Promise(resolve => setTimeout(resolve, ms));

test('transition: falls back to a direct update without the View Transitions API', async () => {
  const dom = setupDom();
  try {
    const { runTransition, supportsViewTransitions } = await import('/static/js/ui/transition.js');
    delete dom.document.startViewTransition;
    assert.equal(supportsViewTransitions(dom.document), false);
    let ran = 0;
    await runTransition(() => { ran++; }, { doc: dom.document });
    assert.equal(ran, 1);
    await assert.rejects(runTransition(() => { throw new Error('boom'); }, { doc: dom.document }), /boom/);
  } finally {
    dom.dispose();
  }
});

test('transition: runs the update once inside a view transition and cleans up', async () => {
  const dom = setupDom();
  try {
    const { runTransition, supportsViewTransitions } = await import('/static/js/ui/transition.js');
    assert.equal(supportsViewTransitions(dom.document), true);
    let ran = 0;
    const root = dom.document.documentElement;
    const promise = runTransition(() => { ran++; assert.equal(root.dataset.vt, 'theme'); }, {
      kind: 'theme', origin: { x: 10.4, y: 20.6 }, doc: dom.document,
    });
    assert.equal(root.style.getPropertyValue('--pp-vt-x'), '10px');
    assert.equal(root.style.getPropertyValue('--pp-vt-y'), '21px');
    await promise;
    await tick(200); // the guard timer must not run the update a second time
    assert.equal(ran, 1);
    assert.equal(dom.calls.viewTransitions, 1);
    assert.equal(root.dataset.vt, undefined);
    assert.equal(root.style.getPropertyValue('--pp-vt-x'), '');
  } finally {
    dom.dispose();
  }
});

test('transition: guard timer applies the update when frames are throttled', async () => {
  const dom = setupDom();
  try {
    const { runTransition } = await import('/static/js/ui/transition.js');
    // A browser that never calls the callback (hidden window): the guard must run it.
    dom.document.startViewTransition = () => ({ finished: new Promise(() => {}), updateCallbackDone: new Promise(() => {}) });
    let ran = 0;
    void runTransition(() => { ran++; }, { doc: dom.document });
    assert.equal(ran, 0);
    await tick(260);
    assert.equal(ran, 1);
    // A throwing update inside the guard is logged, not thrown from a timer.
    const original = console.error;
    const logged = [];
    console.error = (...args) => logged.push(args);
    try {
      void runTransition(() => { throw new Error('late'); }, { doc: dom.document });
      await tick(260);
    } finally {
      console.error = original;
    }
    assert.equal(logged.length, 1);
  } finally {
    dom.dispose();
  }
});

test('dialog: open, backdrop dismiss, Esc-style close, focus return, fallback without showModal', async () => {
  const dom = setupDom({ html: '<body><button id="opener">open</button><dialog id="d"><p>text</p></dialog></body>' });
  try {
    const { openDialog, closeDialog } = await import('/static/js/ui/dialog.js');
    const dialog = dom.document.getElementById('d');
    const opener = dom.document.getElementById('opener');
    opener.focus();

    openDialog(null);
    closeDialog(null);
    closeDialog(dialog); // not open: no-op

    openDialog(dialog);
    assert.equal(dialog.hasAttribute('open'), true);
    openDialog(dialog); // already open: no-op
    dialog.dispatchEvent(new window.MouseEvent('click', { bubbles: true })); // click on the backdrop = target is the dialog
    assert.equal(dialog.hasAttribute('open'), false);
    assert.equal(dom.document.activeElement, opener, 'focus returns to the opener');

    // Fallback path: no showModal / close
    const plain = dom.document.createElement('dialog');
    plain.showModal = undefined;
    plain.close = undefined;
    dom.document.body.append(plain);
    let closed = 0;
    plain.addEventListener('close', () => { closed++; });
    openDialog(plain);
    assert.equal(plain.hasAttribute('open'), true);
    closeDialog(plain, 'x');
    assert.equal(plain.hasAttribute('open'), false);
    assert.equal(plain.returnValue, 'x');
    assert.equal(closed, 1);

    // data-dismiss="false" keeps the dialog open on backdrop clicks
    const locked = dom.document.createElement('dialog');
    locked.dataset.dismiss = 'false';
    dom.document.body.append(locked);
    openDialog(locked);
    locked.dispatchEvent(new window.MouseEvent('click', { bubbles: true }));
    assert.equal(locked.hasAttribute('open'), true);
  } finally {
    dom.dispose();
  }
});

test('confirmDialog: resolves true on confirm, false on cancel, removes itself', async () => {
  const dom = setupDom();
  try {
    const { confirmDialog } = await import('/static/js/ui/dialog.js');
    const first = confirmDialog({ title: 'Удалить?', message: 'Нельзя отменить', confirmLabel: 'Удалить', danger: true });
    const dialog = dom.document.querySelector('dialog.pp-dialog');
    assert.ok(dialog.hasAttribute('open'));
    assert.equal(dialog.querySelector('.pp-btn-danger').textContent, 'Удалить');
    assert.equal(dialog.getAttribute('aria-labelledby'), dialog.querySelector('h2').id);
    assert.equal(dom.document.activeElement.textContent, 'Отмена', 'danger dialogs focus Cancel');
    dialog.querySelector('[data-confirm]').click();
    assert.equal(await first, true);
    assert.equal(dom.document.querySelector('dialog.pp-dialog'), null);

    const second = confirmDialog({ title: 'Сохранить?' });
    const again = dom.document.querySelector('dialog.pp-dialog');
    assert.equal(again.querySelector('.pp-dialog__text'), null);
    assert.equal(dom.document.activeElement.textContent, 'Подтвердить');
    again.querySelector('[data-close]').click();
    assert.equal(await second, false);
  } finally {
    dom.dispose();
  }
});

test('palette: scoring and filtering', async () => {
  const { scoreCommand, filterCommands, normalize } = await import('/static/js/ui/palette.js');
  const commands = [
    { id: 'a', title: 'Перейти: Материалы', group: 'Переход', keywords: 'materials spools' },
    { id: 'b', title: 'Новая катушка', group: 'Действия', keywords: 'добавить spool' },
    { id: 'c', title: 'Bambu Lab P1S', group: 'Принтеры', subtitle: 'Ручной учёт' },
    { id: 'd', title: 'Ёлочка', group: 'Принтеры' },
  ];
  assert.equal(normalize('  ЁЖ '), 'еж');
  assert.equal(normalize(null), '');
  assert.equal(scoreCommand(commands[0], ''), 1);
  assert.ok(scoreCommand(commands[1], 'нов') > scoreCommand(commands[1], 'катушка'), 'prefix beats word start beats substring');
  assert.ok(scoreCommand(commands[1], 'ушка') > 0, 'substring');
  assert.ok(scoreCommand(commands[1], 'добавить') > 0, 'keywords');
  assert.ok(scoreCommand(commands[2], 'ручной') > 0, 'subtitle');
  assert.ok(scoreCommand(commands[0], 'переход') > 0, 'group');
  assert.ok(scoreCommand(commands[0], 'мат ale') === 0, 'every word must match');
  assert.ok(scoreCommand(commands[3], 'елочка') > 0, 'ё folds to е');
  assert.equal(scoreCommand(commands[1], 'zzz'), 0);

  assert.deepEqual(filterCommands(commands, '').map(c => c.id), ['a', 'b', 'c', 'd']);
  assert.deepEqual(filterCommands(commands, 'bambu p1s').map(c => c.id), ['c']);
  assert.deepEqual(filterCommands(commands, 'zzz'), []);
  assert.equal(filterCommands(commands, 'катушка')[0].id, 'b');
});

test('palette: keyboard flow, rendering, escaping and running a command', async () => {
  const dom = setupDom();
  try {
    const { createPalette } = await import('/static/js/ui/palette.js');
    const ran = [];
    const commands = [
      { id: '1', group: 'Переход', title: 'Перейти: Обзор', icon: 'layout-dashboard', run: () => ran.push('1') },
      { id: '2', group: 'Переход', title: 'Перейти: Парк', run: () => ran.push('2') },
      { id: '3', group: 'Действия', title: '<b>Опасный</b> заголовок', subtitle: '5 г', hint: 'N', run: () => ran.push('3') },
    ];
    const queries = [];
    const palette = createPalette({ getCommands: query => { queries.push(query); return commands; } });
    const dialog = dom.document.getElementById('pp-palette');
    const input = dialog.querySelector('input');
    assert.equal(palette.isOpen(), false);

    palette.open();
    assert.equal(palette.isOpen(), true);
    assert.equal(dialog.querySelectorAll('[role="option"]').length, 3);
    assert.equal(dialog.querySelectorAll('.pp-palette__group').length, 2);
    assert.equal(dialog.querySelector('.pp-palette__item b'), null, 'titles are text, not markup');
    assert.equal(input.getAttribute('aria-activedescendant'), 'pp-palette-opt-0');
    assert.equal(dom.document.activeElement, input);

    const press = key => input.dispatchEvent(new window.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    press('ArrowDown');
    assert.equal(input.getAttribute('aria-activedescendant'), 'pp-palette-opt-1');
    press('ArrowUp'); press('ArrowUp'); // wraps to the last item
    assert.equal(input.getAttribute('aria-activedescendant'), 'pp-palette-opt-2');
    press('Home');
    assert.equal(input.getAttribute('aria-activedescendant'), 'pp-palette-opt-0');
    press('End');
    assert.equal(input.getAttribute('aria-activedescendant'), 'pp-palette-opt-2');
    assert.equal(dialog.querySelector('[aria-selected="true"]').id, 'pp-palette-opt-2');

    input.value = 'парк';
    input.dispatchEvent(new window.Event('input'));
    assert.equal(queries.at(-1), 'парк');
    assert.equal(dialog.querySelectorAll('[role="option"]').length, 1);

    input.value = 'нет такого';
    input.dispatchEvent(new window.Event('input'));
    assert.match(dialog.querySelector('.pp-palette__empty').textContent, /Ничего не найдено/);
    assert.equal(input.hasAttribute('aria-activedescendant'), false);
    press('Enter'); // nothing to run
    assert.deepEqual(ran, []);

    input.value = 'парк';
    input.dispatchEvent(new window.Event('input'));
    press('Enter');
    await tick(10);
    assert.deepEqual(ran, ['2']);
    assert.equal(palette.isOpen(), false, 'running a command closes the palette');

    palette.open();
    dialog.querySelectorAll('[role="option"]')[1].dispatchEvent(new window.MouseEvent('pointermove', { bubbles: true }));
    assert.equal(input.getAttribute('aria-activedescendant'), 'pp-palette-opt-1');
    dialog.querySelectorAll('[role="option"]')[2].click();
    await tick(10);
    assert.deepEqual(ran, ['2', '3']);

    palette.toggle();
    assert.equal(palette.isOpen(), true);
    palette.toggle();
    assert.equal(palette.isOpen(), false);
  } finally {
    dom.dispose();
  }
});

test('statusbar: database, telemetry, theme and density updates', async () => {
  const dom = setupDom({
    html: `<body><button id="backend-status-badge" data-state="checking"><span id="backend-status-db"></span></button>
      <span id="pp-status-telemetry"><span id="pp-status-telemetry-text"></span></span>
      <button id="theme-toggle-btn"><svg id="theme-toggle-icon"><use href=""/></svg><span id="theme-toggle-text"></span></button>
      <button id="pp-density-btn"><span id="pp-density-text"></span></button></body>`,
  });
  try {
    const { createStatusBar } = await import('/static/js/ui/statusbar.js');
    const bar = createStatusBar(dom.document);
    bar.setDb({ state: 'partial', text: 'Частично · 3/4', title: 'подсказка', label: 'метка' });
    const button = dom.document.getElementById('backend-status-badge');
    assert.equal(button.dataset.state, 'partial');
    assert.equal(button.title, 'подсказка');
    assert.equal(button.getAttribute('aria-label'), 'метка');
    assert.equal(dom.document.getElementById('backend-status-db').textContent, 'Частично · 3/4');
    bar.setDb({ state: 'bogus', text: '…' });
    assert.equal(button.dataset.state, 'checking');

    const summary = bar.setTelemetry([{ connection_type: 'bambu_cloud', is_online: false }]);
    assert.equal(summary.state, 'offline');
    assert.equal(dom.document.getElementById('pp-status-telemetry').dataset.state, 'offline');
    assert.equal(dom.document.getElementById('pp-status-telemetry-text').textContent, 'Нет связи');

    bar.setTheme('dark');
    assert.equal(dom.document.getElementById('theme-toggle-text').textContent, 'Светлая тема');
    assert.ok(dom.document.querySelector('#theme-toggle-icon use').getAttribute('href').endsWith('#pp-sun'));
    assert.equal(dom.document.getElementById('theme-toggle-btn').getAttribute('aria-label'), 'Включить светлую тему');
    bar.setTheme('light');
    assert.equal(dom.document.getElementById('theme-toggle-text').textContent, 'Тёмная тема');

    bar.setDensity('compact');
    assert.equal(dom.document.getElementById('pp-density-text').textContent, 'Плотно');
    assert.equal(dom.document.getElementById('pp-density-btn').getAttribute('aria-pressed'), 'true');
    bar.setDensity('comfortable');
    assert.equal(dom.document.getElementById('pp-density-text').textContent, 'Обычно');
  } finally {
    dom.dispose();
  }
});

test('statusbar: missing markup never throws', async () => {
  const dom = setupDom();
  try {
    const { createStatusBar } = await import('/static/js/ui/statusbar.js');
    const bar = createStatusBar(dom.document);
    bar.setDb({ state: 'ok', text: 'x' });
    bar.setTelemetry([]);
    bar.setTheme('dark');
    bar.setDensity('compact');
  } finally {
    dom.dispose();
  }
});

test('commands: navigation, actions, printers and spool search', async () => {
  const { createCommandSource } = await import('/static/js/views/commands.js');
  const went = [];
  const did = [];
  const state = {
    theme: 'dark', density: 'compact',
    printers: [
      { id: 1, name: 'Bambu Lab P1S', model: 'P1S', connection_type: 'bambu_cloud', is_online: false },
      { id: 2, connection_type: 'offline' },
    ],
    spools: [
      { id: 10, brand: 'Bambu', material: 'PLA', color_name: 'Charcoal', weight_remaining: 640.4 },
      { id: 11, brand: 'eSUN', material: 'PETG', weight_netto: 820 },
      { id: 12, brand: 'Old', material: 'ABS', is_archived: true },
      { id: 13, brand: 'NoWeight', material: 'TPU' },
    ],
  };
  const actions = new Proxy({}, { get: (_t, name) => (...args) => did.push([name, ...args]) });
  const getCommands = createCommandSource({ getState: () => state, go: hash => went.push(hash), actions });

  const base = getCommands('');
  const byId = Object.fromEntries(base.map(command => [command.id, command]));
  assert.ok(base.every(command => command.group !== 'Катушки'), 'spools stay hidden for an empty query');
  assert.equal(byId['go-printers'].title, 'Перейти: Парк');
  byId['go-materials'].run();
  byId['go-history'].run();
  byId['go-settings-backups'].run();
  byId['printer-1'].run();
  byId['printer-2'].run();
  assert.deepEqual(went, ['#/materials', '#/jobs?tab=history', '#/settings/backups', '#/printers/1', '#/printers/2']);
  assert.equal(byId['printer-1'].subtitle, 'Офлайн · нет связи');
  assert.equal(byId['printer-2'].title, 'Принтер 2');
  assert.equal(byId['printer-2'].subtitle, 'Ручной учёт');
  assert.equal(byId['act-theme'].title, 'Включить светлую тему');
  assert.equal(byId['act-density'].title, 'Обычная плотность');

  for (const id of ['act-new-spool', 'act-add-printer', 'act-log-job', 'act-theme', 'act-density', 'act-notify']) byId[id].run();
  assert.deepEqual(did.map(entry => entry[0]), ['openAddSpoolModal', 'openAddPrinterModal', 'openLogJobModal', 'toggleTheme', 'toggleDensity', 'openNotifications']);

  const withSpools = getCommands('пла');
  const spools = withSpools.filter(command => command.group === 'Катушки');
  assert.equal(spools.length, 3, 'archived spools are excluded');
  assert.equal(spools[0].title, 'Bambu PLA · Charcoal');
  assert.equal(spools[0].subtitle, '640 г');
  assert.equal(spools[1].subtitle, '820 г', 'falls back to weight_netto');
  assert.equal(spools[2].subtitle, '—');
  spools[0].run();
  assert.equal(did.at(-1)[0], 'focusSpool');
  assert.equal(did.at(-1)[1].id, 10);

  // Light theme and comfortable density labels, and a state without lists
  state.theme = 'light';
  state.density = 'comfortable';
  const light = Object.fromEntries(getCommands('').map(command => [command.id, command]));
  assert.equal(light['act-theme'].title, 'Включить тёмную тему');
  assert.equal(light['act-density'].title, 'Плотный режим');
  const bare = createCommandSource({ getState: () => undefined, go() {}, actions: {} })('xx');
  assert.ok(bare.length > 0);
  bare.find(command => command.id === 'act-notify').run(); // missing action handlers are ignored
});
