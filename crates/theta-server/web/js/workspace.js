// The workspace: tabs, each showing one view (the home page, a hand, the
// setup wizard, a tool), like HRC's editors.
//
//   registerView('hand', {
//     title: (params) => 'text on the tab',
//     create: (tab) => ({ el, onShow(), canClose() -> bool | Promise<bool>, dispose() }),
//     canClose: (tab) => .., dispose: (tab) => ..,   // optional: for a tab closed before it was ever shown
//   });
//   openTab({ kind: 'hand', id: 'hand:h3', params: { handId: 'h3' } });   // or activates it
//   closeTab(id); activateTab(id); activeTab(); tabs
//
// A view is created the first time its tab is shown and lives until the tab is
// closed. shell.js draws the tab strip from `tabs` on the 'tabs' event.

import { h, store } from './dom.js';
import { bus } from './state.js';

const kinds = new Map();
export const tabs = [];
let active = null;
let host = null;

export function registerView(kind, spec) {
  kinds.set(kind, spec);
}

export function setHost(el) {
  host = el;
}

export const activeTab = () => tabs.find((t) => t.id === active) || null;

export function tabTitle(tab) {
  const spec = kinds.get(tab.kind);
  try {
    return tab.title || spec?.title?.(tab.params) || tab.kind;
  } catch {
    return tab.kind;
  }
}

function persist() {
  store.set('pie.tabs', { open: tabs.filter((t) => t.persist !== false).map((t) => ({ kind: t.kind, id: t.id, params: t.params })), active });
}

export const savedTabs = () => store.get('pie.tabs') || { open: [], active: null };

/** Opens a tab, or activates the one with the same id. */
export function openTab({ kind, id = kind, params = {}, closable = true, persist: keep = true, activate = true, title }) {
  let tab = tabs.find((t) => t.id === id);
  if (!tab) {
    if (!kinds.has(kind)) throw new Error(`no view "${kind}"`);
    tab = { kind, id, params, closable, persist: keep, title, view: null, el: null };
    tabs.push(tab);
  } else if (params && Object.keys(params).length) {
    Object.assign(tab.params, params);
    tab.view?.onParams?.(tab.params);
  }
  if (activate) activateTab(id);
  else {
    persist();
    bus.emit('tabs');
  }
  return tab;
}

export function activateTab(id) {
  const tab = tabs.find((t) => t.id === id);
  if (!tab) return;
  // Each tab keeps its own scroll position in the shared scroll area.
  const leaving = tabs.find((t) => t.id === active);
  if (leaving && leaving !== tab && host) leaving.scroll = host.scrollTop;
  active = id;
  if (!tab.view) {
    try {
      tab.view = kinds.get(tab.kind).create(tab);
    } catch (e) {
      console.error(e);
      tab.view = { el: h('div', { class: 'error' }, h('strong', null, 'Error'), ` This view failed to start: ${e.message}`) };
    }
    tab.el = h('section', { class: `view view-${tab.kind}`, role: 'tabpanel', 'aria-label': tabTitle(tab) }, tab.view.el);
    host.append(tab.el);
  }
  for (const t of tabs) if (t.el) t.el.hidden = t !== tab;
  if (leaving !== tab) host.scrollTop = tab.scroll || 0;
  persist();
  bus.emit('tabs');
  tab.view.onShow?.();
}

/** Closes a tab after its view agreed (a hand with unsaved changes asks). Resolves to whether it closed. */
export async function closeTab(id, { force = false } = {}) {
  const tab = tabs.find((t) => t.id === id);
  if (!tab || (!tab.closable && !force)) return false;
  // A tab that was never shown has no view yet: the kind answers for it (`canClose(tab)`, `dispose(tab)`).
  const spec = kinds.get(tab.kind);
  if (!force) {
    const agreed = tab.view ? await tab.view.canClose?.() : await spec?.canClose?.(tab);
    if (agreed === false) return false;
  }
  const at = tabs.indexOf(tab);
  if (at < 0) return false;
  tabs.splice(at, 1);
  if (tab.view) tab.view.dispose?.();
  else spec?.dispose?.(tab);
  tab.el?.remove();
  if (active === id) {
    active = null;
    const next = tabs[Math.min(at, tabs.length - 1)];
    if (next) activateTab(next.id);
  }
  persist();
  bus.emit('tabs');
  return true;
}

/** Redraws the strip, for a view whose title changed. */
export function retitle() {
  for (const tab of tabs) if (tab.el) tab.el.setAttribute('aria-label', tabTitle(tab));
  bus.emit('tabs');
}
