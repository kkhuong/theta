// theta app: the Tools page (#/tools, key K). One tool at a time, chosen with the tabs or the
// address (#/tools?tool=icm|bubble|equity|badugi-study|badugi|structures|console):
//   ICM             equities, satellites, bubble factors at the table, folding into a seat (icm.js)
//   Bubble factors  the grid of a table or a saved hand, copies and export (bubble.js)
//   Equity          two or three ranges all-in preflop, outcomes, equity by hand (equitytool.js)
//   Badugi study    any decision of the solved heads-up hand (badugistudy.js)
//   Badugi          heads-up Play vs the solver, last-round solve, ranking (badugitool.js)
//   Structures      the tournament structures library (structures.js, libmanager.js)
//   API console     any operation with JSON arguments (apiconsole.js)
// ⌘/Ctrl+Enter runs the tool's calculation.

import { h, clear, segmented, store, problemEl } from './ui.js';

/** A tool of the page: its element, what ⌘/Ctrl+Enter runs, what takes the focus. @typedef {{ el: HTMLElement, run?: () => unknown, focus?: () => unknown }} Tool */

/** @type {Array<[string, string, () => Promise<Tool>]>} */
const TOOLS = [
  ['icm', 'ICM', () => import('./icm.js').then((m) => m.icmTool())],
  ['bubble', 'Bubble factors', () => import('./bubble.js').then((m) => m.bubbleTool())],
  ['equity', 'Equity', () => import('./equitytool.js').then((m) => m.equityTool())],
  ['badugi-study', 'Badugi study', () => import('./badugistudy.js').then((m) => m.badugiStudy())],
  ['badugi', 'Badugi', () => import('./badugitool.js').then((m) => m.badugiTool())],
  ['structures', 'Structures', () => import('./structures.js').then((m) => m.structuresTool())],
  ['console', 'API console', () => import('./apiconsole.js').then((m) => m.consoleTool())],
];

export function toolsPage() {
  const asked = new URLSearchParams(location.hash.split('?')[1] || '').get('tool');
  let id = asked && TOOLS.some(([t]) => t === asked) ? asked : store.get('tools.tab', 'icm');
  if (!TOOLS.some(([t]) => t === id)) id = 'icm';
  const body = h('div', { class: 'tl-body' });
  /** @type {Tool | null} */
  let current = null;
  let seq = 0;
  /** @param {string} t */
  async function show(t) {
    id = t;
    store.set('tools.tab', t);
    const base = location.hash.split('?')[0] || '#/tools';
    if (location.hash !== `${base}?tool=${t}`) window.history.replaceState(window.history.state, '', `${base}?tool=${t}`);
    const mine = ++seq;
    clear(body, h('p', { class: 'small muted' }, 'Loading…'));
    try {
      const tool = await (TOOLS.find(([x]) => x === t) ?? TOOLS[0])[2]();
      if (mine !== seq) return;
      current = tool;
      clear(body, tool.el);
    } catch (e) {
      console.error(e);
      clear(body, problemEl(e));
    }
  }
  const tabs = segmented(TOOLS.map(([t, label]) => [t, label]), id, (v) => show(v), { label: 'Tool' });
  const el = h('div', { class: 'page' }, h('div', { class: 'page-in tl-page' },
    h('div', { class: 'row tl-top' }, h('h1', null, 'Tools'), tabs),
    body));
  show(id);
  /** @param {KeyboardEvent} e */
  function onKey(e) {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && current?.run) { current.run(); return true; }
    return false;
  }
  return { el, onKey };
}
