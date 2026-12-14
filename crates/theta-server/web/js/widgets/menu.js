// Menus: a popup list of items, used by the menu bar, toolbar pulldowns and
// context menus.
//
//   popupMenu([{ label, keys, disabled, checked, onSelect }, 'separator', ..], { anchor: button })
//   popupMenu(items, { x, y })            // a context menu at the pointer
//
// Arrow keys move, Enter or Space picks, Esc closes and returns the focus.

import { h } from '../dom.js';
import { registerKeys } from '../commands.js';

// The keys handled below, for Help > Keyboard Shortcuts.
registerKeys('Menus', [['↓ ↑ Home End', 'move in a menu'], ['← →', 'the menu to the left / right'], ['↓ or Enter', 'open the menu of the menu bar that has the focus'], ['Enter or Space', 'choose'], ['Esc or Tab', 'close']], 10);

let current = null;

export function closeMenu() {
  current?.close();
}

export function popupMenu(items, { anchor, x, y, onClose, label = 'Menu' } = {}) {
  closeMenu();
  const previous = document.activeElement;
  const list = h('div', { class: 'menu', role: 'menu', 'aria-label': label, tabIndex: -1 });
  const entries = [];
  for (const item of items) {
    if (item === 'separator') {
      if (list.lastChild && list.lastChild.className !== 'menu-sep') list.append(h('div', { class: 'menu-sep', role: 'separator' }));
      continue;
    }
    if (item.heading) {
      list.append(h('div', { class: 'menu-heading' }, item.heading));
      continue;
    }
    const el = h('button', {
      type: 'button', class: 'menu-item', role: item.checked == null ? 'menuitem' : 'menuitemcheckbox', tabIndex: -1,
      disabled: !!item.disabled, 'aria-checked': item.checked == null ? null : String(!!item.checked), title: item.title,
    }, h('span', { class: 'menu-check', 'aria-hidden': 'true' }, item.checked ? '✓' : ''),
    h('span', { class: 'menu-label' }, item.label), item.keys ? h('span', { class: 'menu-keys' }, item.keys) : null);
    el.addEventListener('click', () => {
      close(true);
      item.onSelect?.();
    });
    entries.push(el);
    list.append(el);
  }
  if (list.lastChild?.className === 'menu-sep') list.lastChild.remove();
  if (!entries.length) list.append(h('div', { class: 'menu-heading' }, 'Nothing here'));

  function close(refocus) {
    if (current !== handle) return;
    current = null;
    list.remove();
    document.removeEventListener('mousedown', outside, true);
    window.removeEventListener('blur', onBlur);
    window.removeEventListener('resize', onBlur);
    if (refocus && previous?.isConnected) previous.focus();
    onClose?.();
  }
  const outside = (e) => { if (!list.contains(e.target) && !(anchor && anchor.contains(e.target))) close(false); };
  const onBlur = () => close(false);
  const handle = { close: () => close(false), el: list };

  const enabled = () => entries.filter((e) => !e.disabled);
  list.addEventListener('keydown', (e) => {
    const items = enabled();
    const at = items.indexOf(document.activeElement);
    const go = (i) => items[(i + items.length) % items.length]?.focus();
    switch (e.key) {
      case 'ArrowDown': go(at + 1); break;
      case 'ArrowUp': go(at < 0 ? items.length - 1 : at - 1); break;
      case 'Home': go(0); break;
      case 'End': go(items.length - 1); break;
      case 'Escape': close(true); break;
      case 'Tab': close(true); return;
      case 'ArrowLeft':
      case 'ArrowRight':
        // The menu bar moves to the neighbouring menu.
        if (anchor) {
          close(true);
          anchor.dispatchEvent(new CustomEvent('menu-step', { detail: e.key === 'ArrowRight' ? 1 : -1, bubbles: true }));
        }
        break;
      default: {
        // A letter jumps to the next item that starts with it.
        if (e.key.length !== 1) return;
        const next = [...items.slice(at + 1), ...items.slice(0, at + 1)].find((el) => el.textContent.trim().toLowerCase().startsWith(e.key.toLowerCase()));
        next?.focus();
        return;
      }
    }
    e.preventDefault();
    e.stopPropagation();
  });

  document.body.append(list);
  const box = list.getBoundingClientRect();
  let left = x ?? 0;
  let top = y ?? 0;
  if (anchor) {
    const r = anchor.getBoundingClientRect();
    left = r.left;
    top = r.bottom + 2;
  }
  left = Math.max(4, Math.min(left, window.innerWidth - box.width - 4));
  if (top + box.height > window.innerHeight - 4) top = Math.max(4, (anchor ? anchor.getBoundingClientRect().top : top) - box.height - 2);
  list.style.left = `${left}px`;
  list.style.top = `${top}px`;
  current = handle;
  setTimeout(() => {
    document.addEventListener('mousedown', outside, true);
    window.addEventListener('blur', onBlur);
    window.addEventListener('resize', onBlur);
  });
  (enabled()[0] || list).focus();
  return handle;
}

/**
 * A menu bar: createMenuBar([{ label: 'File', items: () => [...] }, ..]).
 * Each button opens its menu; Left/Right move between the menus.
 */
export function createMenuBar(menus, label = 'Main menu') {
  const bar = h('div', { class: 'menubar', role: 'menubar', 'aria-label': label });
  const buttons = menus.map((menu, index) => {
    const button = h('button', { type: 'button', class: 'menubar-item', role: 'menuitem', 'aria-haspopup': 'menu', 'aria-expanded': 'false', tabIndex: index === 0 ? 0 : -1 }, menu.label);
    const openMenu = () => {
      button.setAttribute('aria-expanded', 'true');
      popupMenu(menu.items(), { anchor: button, label: menu.label, onClose: () => button.setAttribute('aria-expanded', 'false') });
    };
    button.addEventListener('click', () => (button.getAttribute('aria-expanded') === 'true' ? closeMenu() : openMenu()));
    button.addEventListener('mouseenter', () => { if (current && current.el.isConnected && button.getAttribute('aria-expanded') !== 'true' && bar.querySelector('[aria-expanded="true"]')) openMenu(); });
    button.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        openMenu();
      } else if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
        e.preventDefault();
        buttons[(index + (e.key === 'ArrowRight' ? 1 : -1) + buttons.length) % buttons.length].focus();
      }
    });
    button.addEventListener('menu-step', (e) => {
      const next = buttons[(index + e.detail + buttons.length) % buttons.length];
      next.focus();
      next.click();
    });
    return button;
  });
  bar.append(...buttons);
  return bar;
}
