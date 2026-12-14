// In-page dialogs. The page never uses window.alert, confirm or prompt.
//
//   const modal = openModal({ title, body: element, buttons: [{ label, primary, value, onClick }] });
//   const value = await modal.result;        // what close(value) was given; undefined for Esc
//
// A button without onClick closes the dialog with its `value`. onClick(modal)
// may return false to keep the dialog open (after showing an error, say), a
// promise of that, or anything else to close with the button's value.

import { h, showError } from '../dom.js';
import { registerKeys } from '../commands.js';

// The keys handled below, for Help > Keyboard Shortcuts.
registerKeys('Dialogs', [['Enter', 'the highlighted button (in a field that does not use Enter itself)'], ['Esc', 'cancel'], ['Tab / Shift+Tab', 'next / previous field; the focus stays in the dialog']], 90);

const open = [];

export function openModal({ title, body, buttons = [], width = 520, dismissable = true, className = '' }) {
  const previous = document.activeElement;
  const titleEl = h('h2', { class: 'modal-title', id: `modal-title-${Date.now()}-${open.length}` }, title);
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const footer = h('div', { class: 'modal-buttons' });
  const content = h('div', { class: 'modal-body' }, body);
  const dialog = h('div', { class: `modal ${className}`, role: 'dialog', 'aria-modal': 'true', 'aria-labelledby': titleEl.id, tabIndex: -1 },
    h('div', { class: 'modal-head' }, titleEl,
      dismissable ? h('button', { type: 'button', class: 'quiet icon', 'aria-label': 'Close', onclick: () => close(undefined) }, '×') : null),
    content, error, footer);
  dialog.style.width = `min(${width}px, calc(100vw - 24px))`;
  const backdrop = h('div', { class: 'modal-backdrop' }, dialog);

  let settle;
  const result = new Promise((resolve) => { settle = resolve; });
  let closed = false;

  function close(value) {
    if (closed) return;
    closed = true;
    backdrop.remove();
    open.splice(open.indexOf(modal), 1);
    document.removeEventListener('keydown', onKey, true);
    if (previous?.isConnected) previous.focus();
    settle(value);
  }

  const modal = { el: dialog, body: content, close, result, showError: (message) => showError(error, message), buttons: {} };

  for (const spec of buttons) {
    const button = h('button', { type: 'button', class: spec.primary ? 'primary' : '' }, spec.label);
    modal.buttons[spec.label] = button;
    button.addEventListener('click', async () => {
      if (!spec.onClick) return close(spec.value);
      button.disabled = true;
      try {
        const keep = await spec.onClick(modal);
        if (keep !== false) close(keep === undefined ? spec.value : keep);
      } catch (e) {
        modal.showError(e.message || String(e));
      } finally {
        button.disabled = false;
      }
    });
    footer.append(button);
  }
  if (!buttons.length) footer.hidden = true;

  const focusable = () => [...dialog.querySelectorAll('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')]
    .filter((el) => !el.disabled && !el.hidden && el.offsetParent !== null);

  function onKey(event) {
    if (open[open.length - 1] !== modal) return;
    if (event.key === 'Escape' && dismissable) {
      event.preventDefault();
      event.stopPropagation();
      close(undefined);
    } else if (event.key === 'Enter' && !event.shiftKey && /^(INPUT|SELECT)$/.test(event.target.tagName) && event.target.type !== 'checkbox' && !event.target.closest('[data-no-submit]') && !event.target.dataset.ownEnter) {
      // (A field with data-own-enter handles Enter itself: the folder field of the file dialog.)
      const primary = footer.querySelector('button.primary:not(:disabled)');
      if (primary && !event.defaultPrevented) {
        event.preventDefault();
        primary.click();
      }
    } else if (event.key === 'Tab') {
      const items = focusable();
      if (!items.length) return;
      const first = items[0];
      const last = items[items.length - 1];
      if (event.shiftKey && (document.activeElement === first || !dialog.contains(document.activeElement))) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && (document.activeElement === last || !dialog.contains(document.activeElement))) {
        event.preventDefault();
        first.focus();
      }
    }
  }
  document.addEventListener('keydown', onKey, true);
  if (dismissable) backdrop.addEventListener('mousedown', (e) => { if (e.target === backdrop) close(undefined); });

  open.push(modal);
  document.body.append(backdrop);
  const initial = content.querySelector('[autofocus]') || content.querySelector('input:not([type=checkbox]), select, textarea') || footer.querySelector('button.primary') || dialog;
  initial.focus();
  if (initial.select && initial.type !== 'checkbox' && initial.tagName === 'INPUT') initial.select();
  return modal;
}

/** A question with two answers; resolves to true for the affirmative one. */
export function confirmDialog(message, { title = 'Confirm', okLabel = 'OK', cancelLabel = 'Cancel', danger = false } = {}) {
  const body = h('div', null, [].concat(message).map((line) => h('p', null, line)));
  return openModal({
    title, body, width: 440,
    buttons: [{ label: cancelLabel, value: false }, { label: okLabel, primary: !danger, value: true }],
  }).result.then((value) => value === true);
}

/** A notice with one button. */
export function messageDialog(message, { title = 'Note' } = {}) {
  const body = h('div', null, [].concat(message).map((line) => (typeof line === 'string' ? h('p', null, line) : line)));
  return openModal({ title, body, width: 480, buttons: [{ label: 'OK', primary: true, value: true }] }).result;
}

/**
 * Asks for one line of text; resolves to it, or null when cancelled. validate(text) returns an
 * error message (or a promise of one) to refuse the text.
 */
export function promptDialog({ title, label, value = '', okLabel = 'OK', validate, hint }) {
  const input = h('input', { type: 'text', value, spellcheck: false, autocomplete: 'off', id: `prompt-${Date.now()}` });
  const body = h('div', { class: 'field' }, h('label', { for: input.id }, label), input, hint ? h('p', { class: 'hint' }, hint) : null);
  return openModal({
    title, body, width: 440,
    buttons: [
      { label: 'Cancel', value: null },
      {
        label: okLabel, primary: true,
        async onClick(modal) {
          const problem = validate ? await validate(input.value) : null;
          if (problem) {
            modal.showError(problem);
            return false;
          }
          return input.value;
        },
      },
    ],
  }).result.then((v) => v ?? null);
}
