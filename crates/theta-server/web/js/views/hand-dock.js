// Dockable views of the hand editor (HRC's views around the editor, Window > Show View and
// Reset Perspective). A dock has three areas, left and right beside each other and one below;
// every view (decision tree, range view, players, table ..) is a tab of one area. A view can
// be moved to another area, hidden and shown again; a splitter between left and right sets
// their widths and one above the bottom area the height of the upper row. The layout is one
// per browser (localStorage), shared by every open hand, and Window > Reset Layout restores
// the one the program starts with.
//
//   const dock = createDock({ label, views: [{ id, title, area: 'left', padded, create: () => element, onShow }] });
//   dock.el; dock.isShown(id); dock.dispose();
//
// A view is created the first time it is shown. Keys: the tabs of an area are a tab list
// (arrows, Home, End); Shift+F10 or the area's "View" button opens the menu of a view; a
// splitter takes the focus and is moved with the arrow keys, Home and End, Enter resets it.

import { registerCommand, registerKeys } from '../commands.js';
import { h, clear, store, uid } from '../dom.js';
import { popupMenu } from '../widgets/menu.js';

export const AREAS = ['left', 'right', 'bottom'];
const AREA_NAMES = { left: 'Left', right: 'Right', bottom: 'Bottom' };
const STORE_KEY = 'pie.dock.hand';
const SPLIT_DEFAULT = 0.42;
const SPLIT_MIN = 0.15;
const SPLIT_MAX = 0.85;
const TOP_MIN = 160;
const TOP_MAX = 2400;

const emptyLayout = () => ({ version: 1, areas: { left: [], right: [], bottom: [] }, active: {}, hidden: [], split: SPLIT_DEFAULT, topHeight: null });

/** What the store holds, made safe: a layout somebody edited by hand, or one of another version, must not break the page. */
function readLayout() {
  const saved = store.get(STORE_KEY);
  const layout = emptyLayout();
  if (!saved || typeof saved !== 'object' || saved.version !== 1) return layout;
  const seen = new Set();
  for (const area of AREAS) {
    for (const id of Array.isArray(saved.areas?.[area]) ? saved.areas[area] : []) {
      if (typeof id !== 'string' || seen.has(id)) continue;
      seen.add(id);
      layout.areas[area].push(id);
    }
    if (typeof saved.active?.[area] === 'string') layout.active[area] = saved.active[area];
  }
  layout.hidden = (Array.isArray(saved.hidden) ? saved.hidden : []).filter((id) => typeof id === 'string');
  if (Number.isFinite(saved.split)) layout.split = Math.max(SPLIT_MIN, Math.min(SPLIT_MAX, saved.split));
  if (Number.isFinite(saved.topHeight)) layout.topHeight = Math.max(TOP_MIN, Math.min(TOP_MAX, saved.topHeight));
  return layout;
}

let layout = readLayout();
const docks = new Set();
/** The view the user last worked in: what "Move Active View" and "Hide Active View" of the Window menu act on. */
let activeView = null;

function changed() {
  store.set(STORE_KEY, layout);
  for (const dock of docks) dock.render();
}

function resized() {
  store.set(STORE_KEY, layout);
  for (const dock of docks) dock.applySizes();
}

const areaOf = (id) => AREAS.find((area) => layout.areas[area].includes(id)) || null;
const isHidden = (id) => layout.hidden.includes(id);

function moveView(id, area, before = null) {
  for (const a of AREAS) layout.areas[a] = layout.areas[a].filter((v) => v !== id);
  const list = layout.areas[area];
  const at = before ? list.indexOf(before) : -1;
  if (at >= 0) list.splice(at, 0, id);
  else list.push(id);
  layout.hidden = layout.hidden.filter((v) => v !== id);
  layout.active[area] = id;
  activeView = id;
  changed();
}

function setHidden(id, hidden) {
  layout.hidden = layout.hidden.filter((v) => v !== id);
  if (hidden) layout.hidden.push(id);
  else {
    const area = areaOf(id);
    if (area) layout.active[area] = id;
    activeView = id;
  }
  changed();
}

function resetLayout() {
  layout = emptyLayout();
  activeView = null;
  changed();
}

/** The dock on screen: the one of the workspace tab that is shown. */
const visibleDock = () => [...docks].find((dock) => dock.el.isConnected && dock.el.offsetParent !== null) || null;

export function createDock({ label = 'Views', views }) {
  const byId = new Map(views.map((view) => [view.id, view]));
  const made = new Map();          // id -> the view's element, once created
  const wrappers = new Map();      // id -> div.dock-view
  const areas = {};
  for (const area of AREAS) {
    const tablist = h('div', { class: 'dock-tabs', role: 'tablist', 'aria-label': `${AREA_NAMES[area]} area` });
    const menuButton = h('button', { type: 'button', class: 'quiet small dock-menu', 'aria-haspopup': 'menu', title: 'Move or hide the view that is shown here', 'aria-label': `View options, ${AREA_NAMES[area].toLowerCase()} area` }, 'View ▾');
    menuButton.addEventListener('click', () => { const id = shownIn(area); if (id) viewMenu(id, { anchor: menuButton }); });
    const body = h('div', { class: 'dock-body' });
    const el = h('section', { class: `dock-area dock-${area}`, 'data-area': area, 'aria-label': `${AREA_NAMES[area]} area` }, h('div', { class: 'dock-head' }, tablist, menuButton), body);
    el.addEventListener('focusin', () => { activeView = shownIn(area) || activeView; });
    el.addEventListener('pointerdown', () => { activeView = shownIn(area) || activeView; });
    // A tab dragged onto an area goes there, onto another tab before it.
    el.addEventListener('dragover', (e) => { if (dragged) { e.preventDefault(); e.dataTransfer.dropEffect = 'move'; el.classList.add('drop'); } });
    el.addEventListener('dragleave', (e) => { if (!el.contains(e.relatedTarget)) el.classList.remove('drop'); });
    el.addEventListener('drop', (e) => {
      if (!dragged) return;
      e.preventDefault();
      const id = dragged;
      const before = e.target.closest?.('[data-view]')?.dataset.view;
      endDrag();
      if (before !== id) moveView(id, area, before && areaOf(before) === area ? before : null);
    });
    areas[area] = { el, tablist, body, menuButton };
  }
  let dragged = null;
  function endDrag() {
    dragged = null;
    el.classList.remove('dragging');
    for (const area of AREAS) areas[area].el.classList.remove('drop');
  }

  const vsplit = h('div', { class: 'dock-split dock-split-v', role: 'separator', tabIndex: 0, 'aria-orientation': 'vertical', 'aria-label': 'Width of the left area', 'aria-valuemin': Math.round(SPLIT_MIN * 100), 'aria-valuemax': Math.round(SPLIT_MAX * 100), title: 'Drag, or use the arrow keys, to resize. Double-click or Enter resets.' });
  const hsplit = h('div', { class: 'dock-split dock-split-h', role: 'separator', tabIndex: 0, 'aria-orientation': 'horizontal', 'aria-label': 'Height of the upper areas', 'aria-valuemin': TOP_MIN, 'aria-valuemax': TOP_MAX, title: 'Drag, or use the arrow keys, to resize. Double-click or Enter returns to the natural height.' });
  const top = h('div', { class: 'dock-top' }, areas.left.el, vsplit, areas.right.el);
  const el = h('div', { class: 'dock', role: 'group', 'aria-label': label }, top, hsplit, areas.bottom.el);

  /** The views of an area that this dock has and that are not hidden, in order. */
  const visibleIn = (area) => layout.areas[area].filter((id) => byId.has(id) && !isHidden(id));
  function shownIn(area) {
    const ids = visibleIn(area);
    return ids.includes(layout.active[area]) ? layout.active[area] : ids[0] || null;
  }

  function viewMenu(id, at) {
    const here = areaOf(id);
    popupMenu([
      ...AREAS.map((area) => ({ label: `Move to ${AREA_NAMES[area]} Area`, disabled: area === here && visibleIn(area).length === 1, checked: area === here, onSelect: () => { moveView(id, area); focusTab(id); } })),
      'separator',
      { label: 'Hide', title: 'Window > Show View brings it back', onSelect: () => setHidden(id, true) },
      { label: 'Reset Layout', onSelect: resetLayout },
    ], { ...at, label: `View ${byId.get(id).title}` });
  }
  const focusTab = (id) => el.querySelector(`[role="tab"][data-view="${CSS.escape(id)}"]`)?.focus();

  function select(area, id, focus = false) {
    layout.active[area] = id;
    activeView = id;
    changed();
    if (focus) focusTab(id);
  }

  function render() {
    // A view the stored layout does not know (a new one, or the first start) goes to its own area.
    for (const view of views) if (!areaOf(view.id)) layout.areas[AREAS.includes(view.area) ? view.area : 'bottom'].push(view.id);
    const focused = document.activeElement?.closest?.('.dock-tabs') && el.contains(document.activeElement) ? document.activeElement.dataset.view : null;
    const newlyShown = [];
    for (const area of AREAS) {
      const part = areas[area];
      const ids = visibleIn(area);
      const shown = shownIn(area);
      part.el.hidden = !ids.length;
      clear(part.tablist);
      for (const id of ids) {
        const view = byId.get(id);
        let wrapper = wrappers.get(id);
        if (!wrapper) {
          wrapper = h('div', { class: 'dock-view' + (view.padded ? ' padded' : ''), role: 'tabpanel', id: uid('dockview'), 'data-view-panel': id, hidden: true });
          wrappers.set(id, wrapper);
        }
        const on = id === shown;
        const tab = h('button', { type: 'button', role: 'tab', id: `${wrapper.id}-tab`, 'data-view': id, 'aria-selected': String(on), 'aria-controls': wrapper.id, tabIndex: on ? 0 : -1, draggable: 'true', title: 'Shift+F10 or right click: move or hide this view. It can also be dragged to another area.' }, view.title);
        wrapper.setAttribute('aria-labelledby', tab.id);
        tab.addEventListener('click', () => select(area, id, true));
        tab.addEventListener('keydown', (e) => {
          const at = ids.indexOf(id);
          const next = e.key === 'ArrowRight' ? ids[(at + 1) % ids.length] : e.key === 'ArrowLeft' ? ids[(at - 1 + ids.length) % ids.length] : e.key === 'Home' ? ids[0] : e.key === 'End' ? ids[ids.length - 1] : null;
          if (next != null) {
            e.preventDefault();
            if (next !== id) select(area, next, true);
          } else if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) {
            e.preventDefault();
            viewMenu(id, { anchor: tab });
          }
        });
        tab.addEventListener('contextmenu', (e) => { e.preventDefault(); viewMenu(id, { x: e.clientX, y: e.clientY }); });
        tab.addEventListener('dragstart', (e) => {
          dragged = id;
          e.dataTransfer.effectAllowed = 'move';
          e.dataTransfer.setData('text/plain', view.title);
          // The empty areas appear as places to drop on once the drag has started.
          setTimeout(() => { if (dragged) el.classList.add('dragging'); });
        });
        tab.addEventListener('dragend', endDrag);
        part.tablist.append(tab);
        if (wrapper.parentNode !== part.body) part.body.append(wrapper);
        if (on && !made.has(id)) {
          const content = view.create();
          made.set(id, content);
          wrapper.append(content);
        }
        if (on && wrapper.hidden !== false) newlyShown.push(id);
        wrapper.hidden = !on;
      }
    }
    // Hidden views leave the page but keep their element and state.
    for (const [id, wrapper] of wrappers) if (isHidden(id) || !areaOf(id)) { wrapper.hidden = true; wrapper.remove(); }

    applySizes();
    el.classList.toggle('empty', !anyTop() && areas.bottom.el.hidden);
    emptyNote.hidden = anyTop() || !areas.bottom.el.hidden;
    if (focused) focusTab(focused);
    for (const id of newlyShown) byId.get(id).onShow?.();
  }

  const anyTop = () => !areas.left.el.hidden || !areas.right.el.hidden;

  /** The splitters and the sizes they set. */
  function applySizes() {
    const both = !areas.left.el.hidden && !areas.right.el.hidden;
    top.hidden = !anyTop();
    vsplit.hidden = !both;
    hsplit.hidden = !anyTop() || areas.bottom.el.hidden;
    el.style.setProperty('--dock-split', `${(layout.split * 100).toFixed(2)}%`);
    vsplit.setAttribute('aria-valuenow', Math.round(layout.split * 100));
    vsplit.setAttribute('aria-valuetext', `${Math.round(layout.split * 100)}% of the width`);
    const fixed = layout.topHeight != null && anyTop();
    el.classList.toggle('fixed-top', fixed);
    if (fixed) el.style.setProperty('--dock-top', `${Math.round(layout.topHeight)}px`);
    else el.style.removeProperty('--dock-top');
    hsplit.setAttribute('aria-valuenow', Math.round(layout.topHeight ?? top.getBoundingClientRect().height));
    hsplit.setAttribute('aria-valuetext', layout.topHeight == null ? 'natural height' : `${Math.round(layout.topHeight)} pixels`);
  }

  // ---- splitters ----

  function setSplit(value) {
    layout.split = Math.max(SPLIT_MIN, Math.min(SPLIT_MAX, value));
    resized();
  }
  function setTop(value) {
    layout.topHeight = value == null ? null : Math.max(TOP_MIN, Math.min(TOP_MAX, value));
    resized();
  }
  const topHeight = () => layout.topHeight ?? top.getBoundingClientRect().height;

  function dragSplit(handle, onMove) {
    handle.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      handle.focus();
      handle.setPointerCapture?.(e.pointerId);
      handle.classList.add('dragging');
      const move = (ev) => onMove(ev);
      const up = () => {
        handle.classList.remove('dragging');
        handle.removeEventListener('pointermove', move);
        handle.removeEventListener('pointerup', up);
        handle.removeEventListener('pointercancel', up);
      };
      handle.addEventListener('pointermove', move);
      handle.addEventListener('pointerup', up);
      handle.addEventListener('pointercancel', up);
    });
  }
  dragSplit(vsplit, (e) => {
    const box = top.getBoundingClientRect();
    if (box.width > 0) setSplit((e.clientX - box.left) / box.width);
  });
  dragSplit(hsplit, (e) => setTop(e.clientY - top.getBoundingClientRect().top));
  vsplit.addEventListener('dblclick', () => setSplit(SPLIT_DEFAULT));
  hsplit.addEventListener('dblclick', () => setTop(null));
  vsplit.addEventListener('keydown', (e) => {
    const step = e.shiftKey ? 0.1 : 0.02;
    const to = { ArrowLeft: layout.split - step, ArrowRight: layout.split + step, Home: SPLIT_MIN, End: SPLIT_MAX, Enter: SPLIT_DEFAULT }[e.key];
    if (to == null) return;
    e.preventDefault();
    setSplit(to);
  });
  hsplit.addEventListener('keydown', (e) => {
    const step = e.shiftKey ? 120 : 24;
    if (e.key === 'Enter') {
      e.preventDefault();
      setTop(null);
      return;
    }
    const to = { ArrowUp: topHeight() - step, ArrowDown: topHeight() + step, Home: TOP_MIN, End: Math.max(TOP_MIN, window.innerHeight - 120) }[e.key];
    if (to == null) return;
    e.preventDefault();
    setTop(to);
  });

  const emptyNote = h('p', { class: 'note dock-empty', hidden: true }, 'Every view of the hand is hidden. ',
    h('button', { type: 'button', class: 'link', onclick: resetLayout }, 'Reset the layout'), ', or choose a view under Window > Show View.');
  el.append(emptyNote);

  const dock = {
    el, render, applySizes, views,
    /** Whether the view is on screen within the dock: not hidden, and the selected tab of its area. */
    isShown(id) {
      const area = areaOf(id);
      return !!area && byId.has(id) && !isHidden(id) && shownIn(area) === id;
    },
    dispose() { docks.delete(dock); },
  };
  docks.add(dock);
  render();
  return dock;
}

export function registerHandDock() {
  registerKeys('Views of a hand (Window menu)', [
    ['← → Home End', 'another view of the same area, when a view\'s tab has the focus'],
    ['Shift+F10 or right click', 'on a view\'s tab: move it to another area, hide it'],
    ['← → ↑ ↓', 'on a splitter between two areas: resize (with Shift in larger steps)'],
    ['Home End', 'on a splitter: smallest / largest'],
    ['Enter or double click', 'on a splitter: back to the size the program starts with'],
  ], 24);
  const onHand = (ctx) => ctx.tab?.kind === 'hand' && !!visibleDock();
  const target = () => {
    const dock = visibleDock();
    return dock && activeView && dock.isShown(activeView) ? activeView : null;
  };
  registerCommand({
    id: 'window.views', title: 'Show View', menu: 'Window', group: 1, order: 10, enabled: onHand,
    description: 'The views of a hand; a checked one is shown',
    items: () => (visibleDock()?.views || []).map((view) => ({
      label: view.title, checked: !isHidden(view.id), title: isHidden(view.id) ? 'Show this view' : 'Hide this view',
      onSelect: () => setHidden(view.id, !isHidden(view.id)),
    })),
  });
  for (const area of AREAS) {
    registerCommand({
      id: `window.move.${area}`, title: `Move Active View to ${AREA_NAMES[area]} Area`, menu: 'Window', group: 2, order: 10 + AREAS.indexOf(area),
      description: 'Moves the view that was last used (clicked, or holding the focus)',
      enabled: (ctx) => onHand(ctx) && !!target() && areaOf(target()) !== area,
      run: () => { const id = target(); if (id) moveView(id, area); },
    });
  }
  registerCommand({
    id: 'window.hide', title: 'Hide Active View', menu: 'Window', group: 2, order: 20, enabled: (ctx) => onHand(ctx) && !!target(),
    description: 'Hides the view that was last used; Show View brings it back',
    run: () => { const id = target(); if (id) setHidden(id, true); },
  });
  registerCommand({
    id: 'window.reset', title: 'Reset Layout', menu: 'Window', group: 3, order: 10,
    description: 'Every view back where the program starts with it, in its first size (HRC: Reset Perspective)',
    run: resetLayout,
  });
}
