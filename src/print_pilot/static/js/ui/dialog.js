// Wrapper over the native <dialog> (plan 5.3 / 7): showModal gives the focus trap, Esc and
// the inert background for free. Falls back to the `open` attribute where showModal is missing.
import { h } from '../core/dom.js';

function isOpen(dialog) {
  return dialog.hasAttribute('open');
}

export function openDialog(dialog) {
  if (!dialog || isOpen(dialog)) return;
  dialog._returnFocus = document.activeElement;
  if (!dialog._ppBound) {
    dialog._ppBound = true;
    // Click on the backdrop (the dialog element itself, outside its content box) closes it.
    dialog.addEventListener('click', event => {
      if (event.target === dialog && dialog.dataset.dismiss !== 'false') closeDialog(dialog);
    });
    dialog.addEventListener('close', () => {
      const target = dialog._returnFocus;
      dialog._returnFocus = null;
      if (target && typeof target.focus === 'function' && document.contains(target)) target.focus();
    });
  }
  if (typeof dialog.showModal === 'function') dialog.showModal();
  else dialog.setAttribute('open', '');
}

export function closeDialog(dialog, returnValue = '') {
  if (!dialog || !isOpen(dialog)) return;
  if (typeof dialog.close === 'function') {
    dialog.close(returnValue);
  } else {
    dialog.returnValue = returnValue;
    dialog.removeAttribute('open');
    dialog.dispatchEvent(new Event('close'));
  }
}

/**
 * Short confirmation (delete, discard). Resolves true on confirm, false on cancel/Esc/backdrop.
 * Destructive actions pass `danger: true` and get the danger button style.
 */
export function confirmDialog({ title, message = '', confirmLabel = 'Подтвердить', cancelLabel = 'Отмена', danger = false }) {
  return new Promise(resolve => {
    const titleId = `pp-confirm-${Math.random().toString(36).slice(2, 8)}`;
    const cancel = h('button', { type: 'button', class: 'pp-btn pp-btn-secondary', 'data-close': '' }, cancelLabel);
    const confirm = h('button', {
      type: 'button',
      class: `pp-btn ${danger ? 'pp-btn-danger' : 'pp-btn-primary'}`,
      'data-confirm': '',
    }, confirmLabel);
    const dialog = h('dialog', { class: 'pp-dialog pp-scope', 'aria-labelledby': titleId },
      h('div', { class: 'pp-dialog__body' },
        h('h2', { id: titleId, class: 'pp-dialog__title' }, title),
        message ? h('p', { class: 'pp-dialog__text' }, message) : null),
      h('div', { class: 'pp-dialog__actions' }, cancel, confirm));
    let result = false;
    cancel.addEventListener('click', () => closeDialog(dialog, 'cancel'));
    confirm.addEventListener('click', () => {
      result = true;
      closeDialog(dialog, 'confirm');
    });
    dialog.addEventListener('close', () => {
      dialog.remove();
      resolve(result);
    });
    document.body.append(dialog);
    openDialog(dialog);
    (danger ? cancel : confirm).focus();
  });
}
