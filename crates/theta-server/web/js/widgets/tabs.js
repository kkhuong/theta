// A strip of tabs over panels that are created the first time they are shown.
//
//   const tabs = createTabs({ label: 'Details', tabs: [{ id, title, create: () => element, onShow }] });
//   tabs.add({ id, title, create });  tabs.show(id);  tabs.current();
//
// Left/Right move between the tabs (ARIA tablist).

import { h, uid } from '../dom.js';
import { registerKeys } from '../commands.js';

// The keys handled below, for Help > Keyboard Shortcuts.
registerKeys('Tab strips inside a view (details of a hand, preferences, import)', [['← → Home End', 'another tab, when a tab has the focus']], 22);

export function createTabs({ label, tabs = [], onChange, className = '' }) {
  const strip = h('div', { class: 'tabstrip', role: 'tablist', 'aria-label': label });
  const panels = h('div', { class: 'tabpanels' });
  const el = h('div', { class: `tabbed ${className}` }, strip, panels);
  const entries = [];
  let current = null;

  function show(id, focus = false) {
    const entry = entries.find((e) => e.id === id) || entries[0];
    if (!entry) return;
    current = entry.id;
    for (const e of entries) {
      const on = e === entry;
      e.button.setAttribute('aria-selected', String(on));
      e.button.tabIndex = on ? 0 : -1;
      if (on && !e.panel.firstChild) e.panel.append(e.create());
      e.panel.hidden = !on;
    }
    if (focus) entry.button.focus();
    entry.onShow?.();
    onChange?.(entry.id);
  }

  function add(tab) {
    const id = uid('tab');
    const panel = h('div', { class: 'tabpanel', role: 'tabpanel', id: id + '-panel', 'aria-labelledby': id, hidden: true });
    const button = h('button', { type: 'button', role: 'tab', id, 'aria-controls': panel.id, 'aria-selected': 'false', tabIndex: -1 }, tab.title);
    const entry = { ...tab, button, panel };
    button.addEventListener('click', () => show(tab.id));
    button.addEventListener('keydown', (e) => {
      const at = entries.indexOf(entry);
      let next = null;
      if (e.key === 'ArrowRight') next = entries[(at + 1) % entries.length];
      else if (e.key === 'ArrowLeft') next = entries[(at - 1 + entries.length) % entries.length];
      else if (e.key === 'Home') next = entries[0];
      else if (e.key === 'End') next = entries[entries.length - 1];
      if (next) {
        e.preventDefault();
        show(next.id, true);
      }
    });
    entries.push(entry);
    strip.append(button);
    panels.append(panel);
    if (entries.length === 1) show(tab.id);
    return entry;
  }

  tabs.forEach(add);
  return {
    el, add, show,
    current: () => current,
    /** Shows or hides a tab; a hidden current tab gives way to the first visible one. */
    setVisible(id, visible) {
      const entry = entries.find((e) => e.id === id);
      if (!entry) return;
      entry.button.hidden = !visible;
      if (!visible && current === id) show(entries.find((e) => !e.button.hidden)?.id);
    },
    setTitle(id, title) {
      const entry = entries.find((e) => e.id === id);
      if (entry) entry.button.textContent = title;
    },
  };
}
