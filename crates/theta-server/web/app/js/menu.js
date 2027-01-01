// theta app: a popup menu (the node menu, the Hand menu, ▾ buttons). Keyboard first: arrows move,
// Enter / Space pick, Esc or a click outside closes, letters jump to an item.
//
//   popupMenu(anchorOrEvent, items)
//     anchorOrEvent  an element (the menu opens under it) or a mouse event (at the pointer)
//     items          [{ label, keys?, disabled?, title?, run() } | { group: 'Title' } | { sep: true }]
//   menuButton(label, items | () => items, opts)  a button that opens the menu (▾)

import { h, button } from './ui.js';

/** A row: what it says and does; or a line between rows (`sep`), a heading (`group`). @typedef {{ label?: string, run?: () => unknown, disabled?: boolean, title?: string | null, keys?: string, sep?: boolean, group?: string }} MenuItem
 *  @type {{ el: HTMLElement, outside: (e: Event) => void, focusBack: HTMLElement | null } | null} */


let open = null;

export function closeMenu() {
  if (!open) return;
  open.el.remove();
  document.removeEventListener('pointerdown', open.outside, true);
  const back = open.focusBack;
  open = null;
  back?.focus?.({ preventScroll: true });
}

/** @param {Element | { clientX: number, clientY: number } | null | undefined} at @param {Array<MenuItem | null | false | undefined>} items */
export function popupMenu(at, items) {
  closeMenu();
  const list = items.filter((x) => !!x);
  const el = h('div', { class: 'mn', role: 'menu' });
  /** @type {HTMLButtonElement[]} */
  const buttons = [];
  for (const it of list) {
    if (it.sep) { el.append(h('div', { class: 'mn-sep', role: 'separator' })); continue; }
    if (it.group) { el.append(h('div', { class: 'mn-group', role: 'presentation' }, it.group)); continue; }
    const b = h('button', { type: 'button', class: 'mn-item', role: 'menuitem', disabled: !!it.disabled, title: it.title || null },
      h('span', { class: 'mn-l' }, it.label), it.keys ? h('kbd', null, it.keys) : null);
    b.addEventListener('click', () => { closeMenu(); it.run?.(); });
    buttons.push(b);
    el.append(b);
  }
  const enabled = () => buttons.filter((b) => !b.disabled);
  el.addEventListener('keydown', (e) => {
    const bs = enabled();
    const i = bs.findIndex((b) => b === document.activeElement);
    if (e.key === 'ArrowDown') { bs[(i + 1) % bs.length]?.focus(); e.preventDefault(); } else if (e.key === 'ArrowUp') { bs[(i - 1 + bs.length) % bs.length]?.focus(); e.preventDefault(); } else if (e.key === 'Home') { bs[0]?.focus(); e.preventDefault(); } else if (e.key === 'End') { bs[bs.length - 1]?.focus(); e.preventDefault(); } else if (e.key === 'Escape' || e.key === 'Tab') { closeMenu(); e.preventDefault(); } else if (e.key.length === 1 && /\S/.test(e.key)) {
      const k = e.key.toLowerCase();
      const from = i + 1;
      const hit = [...bs.slice(from), ...bs.slice(0, from)].find((b) => b.textContent.trim().toLowerCase().startsWith(k));
      hit?.focus();
    }
    e.stopPropagation();
  });
  document.body.append(el);
  let x = 0;
  let y = 0;
  const anchor = at instanceof Element ? at : null;
  if (anchor) { const r = anchor.getBoundingClientRect(); x = r.left; y = r.bottom + 2; } else if (at && 'clientX' in at) { x = at.clientX; y = at.clientY; }
  const vw = window.innerWidth || 1024;
  const vh = window.innerHeight || 768;
  el.style.left = `${Math.max(4, Math.min(x, vw - 240))}px`;
  el.style.top = `${Math.max(4, Math.min(y, vh - 80))}px`;
  /** @param {Event} e */
  const outside = (e) => { if (!el.contains(/** @type {Node} */ (e.target)) && e.target !== anchor) closeMenu(); };
  document.addEventListener('pointerdown', outside, true);
  const focused = document.activeElement;
  open = { el, outside, focusBack: anchor instanceof HTMLElement ? anchor : focused instanceof HTMLElement ? focused : null };
  enabled()[0]?.focus({ preventScroll: true });
  return el;
}

/** A button that opens a menu under itself; `items` may be a function, read on each open.
 *  @param {string} label @param {() => Array<MenuItem | null | false | undefined>} items @param {{ kind?: string, title?: string }} [options] */
export function menuButton(label, items, { kind = 'ghost sm', title } = {}) {
  const b = button(`${label} ▾`, null, { kind, title });
  b.setAttribute('aria-haspopup', 'menu');
  b.addEventListener('click', () => popupMenu(b, typeof items === 'function' ? items() : items));
  return b;
}
