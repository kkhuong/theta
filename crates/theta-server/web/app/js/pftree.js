// theta app: the decision tree of a preflop solve (HRC's tree view) as a tree grid. One row per
// action: who takes it, the action and its amount, how often, the range text and a strategy column;
// rows open into the next decision. Rows a hand never takes (< 0.05 %) are faint, ends of the hand
// are marked. The tree asks the server for the decisions it opens only (solve.js nodesView).
//
//   const t = createTree({ load(open) -> { nodes, result, root }, describe(view, path) -> { acts, deco, seats },
//                          onGo(path), onMenu(path, actionIndex, event), current() -> path })
//   t.el; t.refresh(); t.reveal(path)
//
// Keys (one tab stop): ↑ ↓ move, → opens, ← closes or goes to the parent, Enter goes to the
// decision below the row, Home / End, Shift+F10 the node menu.

import { h, clear, fmt, segmented, store, button } from './ui.js';
import { joinPath as childPath } from './hand.js';

const MODES = [['off', 'Off'], ['range', 'Range'], ['evs', 'EVs'], ['best', 'EVs vs best'], ['all', 'All actions'], ['continue', 'Continuation']];
const MAX_OPEN = 150; // decisions Expand all opens at most

export function createTree({ load, describe, onGo, onMenu, current }) {
  let open = new Set(['[]']);
  let view = null;
  let rows = [];
  let focus = 0;
  let mode = store.get('pftree.mode', 'range');
  const body = h('div', { class: 'pft-body', role: 'treegrid', tabindex: 0, 'aria-label': 'Decision tree', 'aria-readonly': 'true' });
  const countEl = h('span', { class: 'small faint' });
  const modeSeg = segmented(MODES, mode, (v) => { mode = v; store.set('pftree.mode', v); draw(); }, { label: 'Strategy column', small: true });
  const el = h('div', { class: 'pft' },
    h('div', { class: 'pft-tools row' },
      button('Expand all', () => expandAll(), { kind: 'ghost sm', title: 'Open every decision (the first levels of a big tree)' }),
      button('Collapse', () => { open = new Set(['[]']); refresh(); }, { kind: 'ghost sm' }),
      h('span', { class: 'small muted' }, 'Strategy'), modeSeg, countEl),
    h('div', { class: 'pft-head', role: 'row' }, h('span', { role: 'columnheader' }, 'Action'), h('span', { role: 'columnheader', class: 'num' }, 'Amt (bb)'), h('span', { role: 'columnheader' }, 'Player'), h('span', { role: 'columnheader', class: 'num' }, 'Freq'), h('span', { role: 'columnheader' }, 'Range'), h('span', { role: 'columnheader' }, 'Strategy')),
    body);

  async function refresh() {
    try {
      view = await load([...open]);
      for (const p of [...open]) if (!view.nodes.has(p) && p !== '[]') open.delete(p);
      draw();
    } catch (e) {
      clear(body, h('p', { class: 'err small' }, e.message));
    }
  }

  async function expandAll() {
    // A level at a time, until MAX_OPEN decisions are open (a Monte Carlo tree is big).
    if (!view) await refresh();
    for (let level = 0; level < 12 && view && open.size < MAX_OPEN; level++) {
      let added = 0;
      for (const o of [...open]) {
        const node = view.nodes.get(o);
        if (!node) continue;
        for (const a of node.actions) {
          const c = childPath(o, a.action);
          if (view.nodes.has(c) && !open.has(c) && open.size < MAX_OPEN) { open.add(c); added++; }
        }
      }
      if (!added) break;
      await refresh();
    }
  }

  /** Each open decision's actions, depth first: { path, ai, depth, node, child, d }. */
  function flatten() {
    const out = [];
    const walk = (p, depth) => {
      const node = view.nodes.get(p);
      if (!node || depth > 40) return;
      const d = describe(view, p);
      for (const a of d.deco) {
        const child = childPath(p, node.actions[a.index].action);
        const hasChild = view.nodes.has(child);
        out.push({ path: p, ai: a.index, depth, node, child, hasChild, d, a });
        if (hasChild && open.has(child)) walk(child, depth + 1);
      }
    };
    if (view) walk(view.root || '[]', 0);
    return out;
  }

  function stratCell(r) {
    const act = r.d.acts[r.ai];
    const reach = r.node.reach;
    if (mode === 'off') return h('span');
    if (mode === 'range') return h('span', { class: 'num' }, fmt.pct1(act.frequency));
    if (mode === 'evs' || mode === 'best') {
      const arr = mode === 'evs' ? act.ev : act.evBest;
      if (!arr) return h('span', { class: 'faint' }, '–');
      let s = 0; let w = 0;
      for (let k = 0; k < 169; k++) { const x = arr[k]; const ww = (reach?.[k] ?? 1) * (act.strategy?.[k] ?? 0); if (x != null && Number.isFinite(x) && ww > 0) { s += x * ww; w += ww; } }
      return h('span', { class: 'num' }, w > 0 ? fmt.signed(s / w, 2) : '–');
    }
    // A bar of the decision's actions (all) or of all but the fold (continuation); this row in full colour.
    const bar = h('span', { class: 'pft-bar', 'aria-hidden': 'true' });
    for (const a of r.d.deco) {
      if (mode === 'continue' && a.kind === 'fold') continue;
      const f = r.d.acts[a.index].frequency || 0;
      if (f > 0) bar.append(h('span', { style: { width: `${f * 100}%`, background: a.color, opacity: a.index === r.ai || mode === 'continue' ? 1 : 0.35 } }));
    }
    return bar;
  }

  function draw() {
    rows = flatten();
    countEl.textContent = view ? `${fmt.num(view.result?.selection?.decisions ?? view.nodes.size, 0)} decisions` : '';
    const cur = current();
    clear(body, rows.map((r, i) => {
      const freq = r.d.acts[r.ai].frequency || 0;
      const entry = r.d.tree?.entryOf?.(r.path, r.ai);
      const amt = entry?.state ? (() => { const st = entry.state; const p = r.node.player; const put = (st.start?.[p] ?? 0) - (st.stacks?.[p] ?? 0); return put > 0 ? fmt.bb(put / r.d.bb) : ''; })() : '';
      const row = h('div', {
        class: `pft-row${freq < 0.0005 ? ' unused' : ''}${r.hasChild ? '' : ' end'}${r.child === cur || r.path === cur ? ' here' : ''}${i === focus ? ' focus' : ''}`,
        role: 'row', 'aria-level': r.depth + 1, 'aria-expanded': r.hasChild ? String(open.has(r.child)) : null, 'aria-selected': String(i === focus), id: `pft-${i}`,
      },
      h('span', { role: 'gridcell', class: 'pft-a', style: { paddingLeft: `${4 + r.depth * 14}px` } },
        h('span', { class: 'pft-tw', 'aria-hidden': 'true' }, r.hasChild ? (open.has(r.child) ? '▾' : '▸') : ''),
        h('span', { class: 'sw', style: { background: r.a.color } }), r.a.label, r.node.actions[r.ai].locked ? h('span', { class: 'pill lock' }, 'locked') : null),
      h('span', { role: 'gridcell', class: 'num' }, amt),
      h('span', { role: 'gridcell' }, r.d.seats[r.node.player] || ''),
      h('span', { role: 'gridcell', class: 'num' }, fmt.pct1(freq)),
      h('span', { role: 'gridcell', class: 'pft-r mono', title: r.node.actions[r.ai].range || '' }, r.node.actions[r.ai].range || ''),
      h('span', { role: 'gridcell' }, stratCell(r)));
      row.addEventListener('click', (e) => { focus = i; if (e.target.closest('.pft-tw')) toggle(r); else draw(); });
      row.addEventListener('dblclick', () => go(r));
      row.addEventListener('contextmenu', (e) => { e.preventDefault(); focus = i; onMenu(r.path, r.ai, e); });
      return row;
    }));
    body.setAttribute('aria-activedescendant', rows.length ? `pft-${Math.min(focus, rows.length - 1)}` : '');
  }

  function toggle(r) {
    if (!r.hasChild) return;
    if (open.has(r.child)) open.delete(r.child); else open.add(r.child);
    refresh();
  }
  function go(r) { onGo(r.hasChild ? r.child : r.path); }

  body.addEventListener('keydown', (e) => {
    if (!rows.length) return;
    const r = rows[focus];
    if (e.key === 'ArrowDown') focus = Math.min(rows.length - 1, focus + 1);
    else if (e.key === 'ArrowUp') focus = Math.max(0, focus - 1);
    else if (e.key === 'Home') focus = 0;
    else if (e.key === 'End') focus = rows.length - 1;
    else if (e.key === 'ArrowRight') { if (r.hasChild && !open.has(r.child)) { toggle(r); e.preventDefault(); return; } focus = Math.min(rows.length - 1, focus + 1); }
    else if (e.key === 'ArrowLeft') {
      const parent = rows.findIndex((x) => x.child === r.path);
      if (r.hasChild && open.has(r.child)) { toggle(r); e.preventDefault(); return; }
      if (parent >= 0) focus = parent;
    } else if (e.key === 'Enter') { go(r); e.preventDefault(); e.stopPropagation(); return; }
    else if ((e.key === 'F10' && e.shiftKey) || e.key === 'ContextMenu') {
      const rowEl = body.querySelector(`#pft-${focus}`);
      const rc = rowEl?.getBoundingClientRect() || { left: 0, bottom: 0 };
      onMenu(r.path, r.ai, { clientX: rc.left + 40, clientY: rc.bottom });
      e.preventDefault(); e.stopPropagation(); return;
    } else return;
    e.preventDefault();
    e.stopPropagation();
    draw();
    body.querySelector(`#pft-${focus}`)?.scrollIntoView?.({ block: 'nearest' });
  });

  /** Opens the decisions on the way to `path`. */
  function reveal(path) {
    const inner = path.slice(1, -1);
    if (inner) {
      const parts = inner.split(', ');
      for (let i = 1; i <= parts.length; i++) open.add(`[${parts.slice(0, i).join(', ')}]`);
    }
    refresh();
  }

  return { el, refresh, reveal, get rows() { return rows; } };
}
