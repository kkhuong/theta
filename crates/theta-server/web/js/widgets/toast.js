// Short notices in a corner of the page: toast('Saved'), toast(message, 'error').

import { h } from '../dom.js';

let host;

export function toast(message, kind = 'info', ms = kind === 'error' ? 9000 : 3500) {
  if (!host) {
    host = h('div', { class: 'toasts', role: 'status', 'aria-live': 'polite' });
    document.body.append(host);
  }
  const close = h('button', { type: 'button', class: 'quiet icon', 'aria-label': 'Dismiss' }, '×');
  const el = h('div', { class: `toast ${kind}`, role: kind === 'error' ? 'alert' : null },
    h('span', null, kind === 'error' ? h('strong', null, 'Error ') : null, message), close);
  const remove = () => el.remove();
  close.addEventListener('click', remove);
  host.append(el);
  if (ms > 0) setTimeout(remove, ms);
  return remove;
}
