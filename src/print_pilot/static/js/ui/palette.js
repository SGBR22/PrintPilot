// Command palette (Ctrl+K): navigation, actions and search over printers/spools.
// Pure filtering is exported separately for tests; the widget lives in a native <dialog>.
import { h, icon } from '../core/dom.js';
import { openDialog, closeDialog } from './dialog.js';

export function normalize(text) {
  return String(text ?? '').toLowerCase().replace(/ё/g, 'е').trim();
}

/** Score of a command for a query; 0 means "does not match". Every query word must match. */
export function scoreCommand(command, query) {
  const words = normalize(query).split(/\s+/).filter(Boolean);
  if (!words.length) return 1;
  const title = normalize(command.title);
  const extra = normalize(`${command.subtitle || ''} ${command.keywords || ''} ${command.group || ''}`);
  let total = 0;
  for (const word of words) {
    let best = 0;
    if (title.startsWith(word)) best = 100;
    else if (title.split(/[\s·:/-]+/).some(part => part.startsWith(word))) best = 80;
    else if (title.includes(word)) best = 60;
    else if (extra.split(/[\s·:/-]+/).some(part => part.startsWith(word))) best = 40;
    else if (extra.includes(word)) best = 20;
    if (!best) return 0;
    total += best;
  }
  return total;
}

/** Filters and ranks; with an empty query returns the commands in their original order. */
export function filterCommands(commands, query) {
  if (!normalize(query)) return commands.slice();
  return commands
    .map((command, index) => ({ command, index, score: scoreCommand(command, query) }))
    .filter(item => item.score > 0)
    .sort((a, b) => b.score - a.score || a.index - b.index)
    .map(item => item.command);
}

/**
 * @param {{getCommands: (query: string) => Array<{id: string, title: string, group?: string,
 *   subtitle?: string, keywords?: string, icon?: string, hint?: string, run: () => void}>}} options
 */
export function createPalette({ getCommands }) {
  const input = h('input', {
    type: 'text', class: 'pp-palette__input', role: 'combobox', autocomplete: 'off', spellcheck: 'false',
    'aria-expanded': 'true', 'aria-controls': 'pp-palette-list', 'aria-autocomplete': 'list',
    'aria-label': 'Поиск по командам, принтерам и катушкам', placeholder: 'Куда перейти или что сделать?',
  });
  const list = h('div', { id: 'pp-palette-list', class: 'pp-palette__list', role: 'listbox', 'aria-label': 'Результаты' });
  const dialog = h('dialog', { id: 'pp-palette', class: 'pp-palette pp-scope', 'aria-label': 'Палитра команд' },
    h('div', { class: 'pp-palette__head' }, icon('search', 'sm'), input,
      h('kbd', { class: 'pp-kbd', 'aria-hidden': 'true' }, 'Esc')),
    list,
    h('div', { class: 'pp-palette__foot', 'aria-hidden': 'true' },
      h('span', {}, '↑↓ выбор'), h('span', {}, 'Enter — выполнить'), h('span', {}, 'Esc — закрыть')));
  document.body.append(dialog);

  let results = [];
  let active = 0;

  function optionId(index) {
    return `pp-palette-opt-${index}`;
  }

  function setActive(index, { scroll = true } = {}) {
    if (!results.length) {
      active = 0;
      input.removeAttribute('aria-activedescendant');
      return;
    }
    active = (index + results.length) % results.length;
    list.querySelectorAll('[role="option"]').forEach(node => {
      node.setAttribute('aria-selected', node.id === optionId(active) ? 'true' : 'false');
    });
    input.setAttribute('aria-activedescendant', optionId(active));
    if (scroll) list.querySelector(`#${optionId(active)}`)?.scrollIntoView?.({ block: 'nearest' });
  }

  function render() {
    results = filterCommands(getCommands(input.value), input.value).slice(0, 40);
    list.replaceChildren();
    if (!results.length) {
      list.append(h('p', { class: 'pp-palette__empty', role: 'status' }, 'Ничего не найдено. Попробуйте другое слово.'));
      setActive(0);
      return;
    }
    let group = null;
    results.forEach((command, index) => {
      if (command.group && command.group !== group) {
        group = command.group;
        list.append(h('div', { class: 'pp-palette__group', role: 'presentation' }, group));
      }
      list.append(h('div', {
        id: optionId(index), class: 'pp-palette__item', role: 'option', 'aria-selected': 'false',
        dataset: { index: String(index) },
      },
      command.icon ? icon(command.icon, 'sm') : h('span', { class: 'pp-palette__noicon' }),
      h('span', { class: 'pp-palette__title' }, command.title),
      command.subtitle ? h('span', { class: 'pp-palette__sub' }, command.subtitle) : null,
      command.hint ? h('kbd', { class: 'pp-kbd' }, command.hint) : null));
    });
    setActive(0, { scroll: false });
  }

  function runAt(index) {
    const command = results[index];
    if (!command) return;
    close();
    // Run after the dialog released focus so the action can open its own layer.
    setTimeout(() => command.run(), 0);
  }

  function open() {
    input.value = '';
    openDialog(dialog);
    render();
    input.focus();
  }

  function close() {
    closeDialog(dialog);
  }

  input.addEventListener('input', render);
  input.addEventListener('keydown', event => {
    if (event.key === 'ArrowDown') { event.preventDefault(); setActive(active + 1); }
    else if (event.key === 'ArrowUp') { event.preventDefault(); setActive(active - 1); }
    else if (event.key === 'Home') { event.preventDefault(); setActive(0); }
    else if (event.key === 'End') { event.preventDefault(); setActive(results.length - 1); }
    else if (event.key === 'Enter') { event.preventDefault(); runAt(active); }
  });
  list.addEventListener('click', event => {
    const item = event.target instanceof Element ? event.target.closest('[role="option"]') : null;
    if (item) runAt(Number(item.dataset.index));
  });
  list.addEventListener('pointermove', event => {
    const item = event.target instanceof Element ? event.target.closest('[role="option"]') : null;
    if (item && Number(item.dataset.index) !== active) setActive(Number(item.dataset.index), { scroll: false });
  });

  return {
    element: dialog,
    open,
    close,
    toggle() { (dialog.hasAttribute('open') ? close : open)(); },
    isOpen: () => dialog.hasAttribute('open'),
  };
}
