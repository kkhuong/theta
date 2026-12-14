// A tree with columns (ARIA treegrid): one row per item, children on demand.
//
//   const tree = createTree({
//     label: 'Decision tree',
//     columns: [{ title: 'Action', render: (item) => 'text or element', class: 'numeric' }, ..],
//     key: (item) => 'unique string',
//     children: (item) => [items],          // [] or undefined for a leaf; called when a row opens
//     onSelect: (item) => {}, onActivate: (item) => {}, onContext: (item, event) => {},
//     rowClass: (item) => 'extra classes',
//     onExpanded: (keys) => {},             // after each drawing: the keys of the open rows (a Set, not to keep)
//   });
//   tree.setRoots(items);                   // keeps the open rows and the selection by key
//   tree.select(key, { reveal: true }); tree.expand(key); tree.refresh();
//
// The first column is indented and carries the twisty. Up/Down move, Right
// opens or steps in, Left closes or steps out, Enter activates.

import { h } from '../dom.js';
import { registerKeys } from '../commands.js';

// The keys handled below, for Help > Keyboard Shortcuts.
registerKeys('Trees (decisions, structures, saved ranges, preview)', [['↑ ↓ Home End', 'move'], ['→ ←', 'open / close a row, step in / out'], ['Enter or double click', 'activate (step into the decision, edit, apply)'], ['Shift+F10 or the menu key', 'context menu']], 30);

export function createTree({ label, columns, key, children, onSelect, onActivate, onContext, rowClass, onExpanded, emptyText = 'Nothing to show' }) {
  const body = h('tbody');
  const el = h('table', { class: 'tree', role: 'treegrid', 'aria-label': label },
    h('thead', null, h('tr', { role: 'row' }, columns.map((c) => h('th', { role: 'columnheader', class: c.class || '', scope: 'col' }, c.title)))),
    body);
  let roots = [];
  const expanded = new Set();
  let selectedKey = null;
  /** Visible rows in order: {item, key, depth, parent, kids, tr}. */
  let rows = [];

  const kidsOf = (item) => children(item) || [];

  function build() {
    rows = [];
    const walk = (items, depth, parent) => {
      for (const item of items) {
        const k = key(item);
        const kids = kidsOf(item);
        const row = { item, key: k, depth, parent, kids };
        rows.push(row);
        if (kids.length && expanded.has(k)) walk(kids, depth + 1, row);
      }
    };
    walk(roots, 0, null);
  }

  function render() {
    build();
    onExpanded?.(expanded);
    const focusInside = el.contains(document.activeElement);
    body.replaceChildren();
    if (!rows.length) {
      body.append(h('tr', null, h('td', { class: 'tree-empty', colSpan: columns.length }, emptyText)));
      return;
    }
    if (selectedKey == null || !rows.some((r) => r.key === selectedKey)) {
      // The selection may sit under a closed row; keep it, but give the first row the tab stop.
    }
    const tabKey = rows.some((r) => r.key === selectedKey) ? selectedKey : rows[0].key;
    for (const row of rows) {
      const open = row.kids.length ? expanded.has(row.key) : null;
      const twisty = h('span', { class: 'twisty' + (row.kids.length ? '' : ' leaf'), 'aria-hidden': 'true' }, row.kids.length ? (open ? '▾' : '▸') : '');
      const cells = columns.map((column, i) => {
        const content = column.render(row.item);
        const td = h('td', { role: 'gridcell', class: column.class || '' });
        if (i === 0) {
          const wrap = h('span', { class: 'tree-first' }, twisty, h('span', { class: 'tree-label' }, content));
          wrap.style.paddingLeft = `${row.depth * 16}px`;
          td.append(wrap);
        } else if (content != null) {
          td.append(content);
        }
        return td;
      });
      const tr = h('tr', {
        role: 'row', class: rowClass ? rowClass(row.item) || '' : '', tabIndex: row.key === tabKey ? 0 : -1,
        'aria-level': row.depth + 1, 'aria-expanded': open == null ? null : String(open), 'aria-selected': String(row.key === selectedKey),
      }, cells);
      tr.dataset.key = row.key;
      row.tr = tr;
      body.append(tr);
    }
    if (focusInside) rows.find((r) => r.key === tabKey)?.tr.focus();
  }

  const rowOf = (target) => {
    const tr = target.closest?.('tr[data-key]');
    return tr ? rows.find((r) => r.key === tr.dataset.key) : null;
  };

  function setSelected(row, { focus = true, notify = true } = {}) {
    for (const r of rows) {
      if (!r.tr) continue;
      const on = r === row;
      r.tr.setAttribute('aria-selected', String(on));
      r.tr.tabIndex = on ? 0 : -1;
    }
    selectedKey = row.key;
    if (focus) row.tr.focus();
    row.tr.scrollIntoView({ block: 'nearest' });
    if (notify) onSelect?.(row.item);
  }

  function toggle(row, open = !expanded.has(row.key)) {
    if (!row.kids.length) return;
    if (open) expanded.add(row.key);
    else expanded.delete(row.key);
    render();
  }

  body.addEventListener('click', (e) => {
    const row = rowOf(e.target);
    if (!row) return;
    if (e.target.closest('.twisty') && row.kids.length) toggle(row);
    const again = rows.find((r) => r.key === row.key);
    if (again) setSelected(again);
  });
  body.addEventListener('dblclick', (e) => {
    const row = rowOf(e.target);
    if (!row || e.target.closest('.twisty')) return;
    if (onActivate) onActivate(row.item);
    else toggle(row);
  });
  body.addEventListener('contextmenu', (e) => {
    const row = rowOf(e.target);
    if (!row || !onContext) return;
    e.preventDefault();
    setSelected(row);
    onContext(row.item, e);
  });
  body.addEventListener('keydown', (e) => {
    const row = rowOf(e.target);
    if (!row) return;
    const at = rows.indexOf(row);
    const move = (i) => { if (rows[i]) setSelected(rows[i]); };
    switch (e.key) {
      case 'ArrowDown': move(at + 1); break;
      case 'ArrowUp': move(at - 1); break;
      case 'Home': move(0); break;
      case 'End': move(rows.length - 1); break;
      case 'ArrowRight':
        if (row.kids.length && !expanded.has(row.key)) {
          toggle(row, true);
          move(rows.findIndex((r) => r.key === row.key));
        } else if (row.kids.length) move(at + 1);
        break;
      case 'ArrowLeft':
        if (row.kids.length && expanded.has(row.key)) {
          toggle(row, false);
          move(rows.findIndex((r) => r.key === row.key));
        } else if (row.parent) move(rows.indexOf(row.parent));
        break;
      case 'Enter':
        if (onActivate) onActivate(row.item);
        else toggle(row);
        break;
      case 'ContextMenu':
      case 'F10':
        if (e.key === 'F10' && !e.shiftKey) return;
        if (onContext) {
          const r = row.tr.getBoundingClientRect();
          onContext(row.item, { clientX: r.left + 40, clientY: r.bottom });
        }
        break;
      default: return;
    }
    e.preventDefault();
  });

  return {
    el,
    /** Replaces the items. Open rows and the selection are kept by key. */
    setRoots(items) {
      roots = items || [];
      render();
    },
    refresh: render,
    expand(k, open = true) {
      if (open) expanded.add(k);
      else expanded.delete(k);
    },
    expandAll(limit = 2000) {
      let count = 0;
      const walk = (items) => {
        for (const item of items) {
          const kids = kidsOf(item);
          if (!kids.length || count++ > limit) continue;
          expanded.add(key(item));
          walk(kids);
        }
      };
      walk(roots);
      render();
    },
    collapseAll() {
      expanded.clear();
      render();
    },
    isExpanded: (k) => expanded.has(k),
    /** Selects by key without calling onSelect; with `ancestors` (keys from the root) opens the way to it. */
    select(k, { ancestors = [], focus = false } = {}) {
      let changed = false;
      for (const a of ancestors) {
        if (!expanded.has(a)) {
          expanded.add(a);
          changed = true;
        }
      }
      selectedKey = k;
      if (changed || !rows.some((r) => r.key === k && r.tr)) render();
      const row = rows.find((r) => r.key === k);
      if (row?.tr) setSelected(row, { focus, notify: false });
    },
    selectedKey: () => selectedKey,
    rowCount: () => rows.length,
  };
}
