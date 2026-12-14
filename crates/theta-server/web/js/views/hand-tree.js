// The decision tree of a hand, as HRC's strategy table shows it: one row per
// action with the columns Action, Amt [BB], Player, Range and a small 13x13
// grid of the action's strategy; a row opens to the actions of the decision
// it leads to. Selecting a row selects that decision and action for every
// other part of the editor.
//
// The context menu of a row lists the commands registered with menu: 'node';
// they run with ctx.node = { hand, entry, decision, action }.
//
// The strategy column draws a range mode of rangeview.js (off, selected range,
// EVs, all actions, continuation); hovering a row shows the same grid large,
// with HRC's line on how often the player gets there.

import { hasDetail, onThemeChange } from '../detail.js';
import { h, clear, pct, plain } from '../dom.js';
import { actionSeries, classCombos, describeEntry, handTree, seatsOf, STREETS } from '../hand.js';
import { buildView, modeProblem, rangeMode, rangeModes } from '../rangeview.js';
import { bus, prefs, selectNode } from '../state.js';
import { CLASS_NAMES } from '../widgets/grid.js';
import { drawGrid } from '../widgets/gridcanvas.js';
import { createTree } from '../widgets/tree.js';
import { bindNodeKeys, lockIcon, openNodeMenu } from './node-menu.js';
import { ensureDecisions, ensureVisible, isPartial, openRows } from '../visible.js';

const COLUMN_MODES = ['selected', 'ev', 'bars', 'continue'];

export function frequencyLockText(decision, index) {
  const lock = decision.frequency_lock;
  if (!lock) return null;
  const target = lock.targets?.[index];
  const actual = lock.actual?.[index] ?? 0;
  const edge = lock.edge?.[index] || 0;
  const edgeText = `${edge < 0 ? '−' : '+'}${Math.abs(edge).toFixed(4)}`;
  if (target == null) return `[Freq.: ${(actual * 100).toFixed(1)}%, Edge: ${edgeText}]`;
  return `[Freq. Target: ${(target * 100).toFixed(1)}%, Freq. Actual: ${(actual * 100).toFixed(1)}%, Edge: ${edgeText}]`;
}

export function createTreePanel(ctx) {
  const { hand } = ctx;
  const bb = () => hand.args.big_blind || 0;
  const seats = () => seatsOf(hand);
  let columnMode = prefs.get('treeGrid') ?? 'selected';
  // HRC's "Show info-popup grid for the strategy table" (Preferences > Display); the checkbox in the head is the same setting.
  let popupOn = prefs.get('infoPopup') !== false;

  const cellOfEntry = (entry, modeId) => {
    const view = buildView(hand, entry.decision, entry.index);
    if (!view) return null;
    const mode = rangeMode(modeId);
    if (modeProblem(mode, view)) return null;
    return { view, mode, cellOf: (index) => mode.cell(view, index) };
  };

  function miniGrid(entry) {
    if (columnMode === 'off') return null;
    const made = cellOfEntry(entry, columnMode);
    if (!made) return h('span', { class: 'mini-grid none' });
    const canvas = h('canvas', { class: 'mini-grid', 'aria-hidden': 'true' });
    drawGrid(canvas, made.cellOf, { cell: 3, gap: 0 });
    return canvas;
  }

  function rangeText(entry) {
    const { decision, action, index } = entry;
    const street = decision.street ?? 0;
    const locked = frequencyLockText(decision, index);
    if (locked) return locked;
    if (decision.reached === false) return 'Line not reached';
    if (street > 0) return `${pct(action.frequency ?? 0)} on ${STREETS[street].toUpperCase()}`;
    if (action.range_text) return action.range_text.trim();
    return pct(action.frequency ?? 0);
  }

  const columns = () => [
    {
      title: 'Action',
      render(entry) {
        const info = describeEntry(entry, bb());
        return h('span', { class: 'tree-action' }, h('span', { class: `swatch act-${actionSeries(entry.decision.actions, entry.index, info.allIn)}` }), info.word,
          entry.action.locked ? lockIcon() : null);
      },
    },
    { title: 'Amt [BB]', class: 'numeric', render: (entry) => { const a = describeEntry(entry, bb()).amountBb; return a == null ? '' : plain(a, 2); } },
    { title: 'Player', render: (entry) => seats()[entry.decision.player] ?? entry.decision.seat },
    { title: 'Range', class: 'tree-range', render: (entry) => { const text = rangeText(entry); return h('span', { title: entry.action.range ? `${text}\n${entry.action.range}` : text }, text); } },
    ...(columnMode === 'off' ? [] : [{ title: 'Strategy', class: 'tree-strategy', render: miniGrid }]),
  ];

  let tree = null;
  const scroll = h('div', { class: 'tree-scroll' });

  // The decisions whose rows are open, for what the hand's results carry (visible.js). The key
  // of a row is that of its action, "path#index"; the row shows the decision the action leads to.
  const ledTo = new Map();
  function noteOpen(keys) {
    const open = openRows(hand);
    const model = handTree(hand);
    open.clear();
    for (const k of keys) {
      if (!ledTo.has(k)) {
        const at = k.lastIndexOf('#');
        const entry = model.entryOf(k.slice(0, at), Number(k.slice(at + 1)));
        if (entry) ledTo.set(k, entry.childPath);
      }
      if (ledTo.has(k)) open.add(ledTo.get(k));
    }
    if (isPartial(hand.result)) queueMicrotask(() => ensureVisible(hand));
  }

  function makeTree() {
    const before = tree;
    tree = createTree({
      label: 'Decision tree',
      emptyText: 'The tree appears once the hand has been read or calculated.',
      key: (entry) => entry.key,
      children: (entry) => entry.children(),
      columns: columns(),
      rowClass: (entry) => (entry.next ? '' : 'tree-end') + ((entry.action.frequency ?? 0) < 0.0005 ? ' tree-unused' : ''),
      onExpanded: noteOpen,
      onSelect: (entry) => selectNode(hand, entry.decision.path, entry.index),
      onActivate(entry) {
        // Enter or a double click steps into the decision the action leads to.
        if (!entry.next) return;
        tree.expand(entry.key);
        tree.refresh();
        selectNode(hand, entry.childPath, 0);
      },
      onContext(entry, event) {
        hidePopup();
        const node = { hand, entry, decision: entry.decision, action: entry.index };
        openNodeMenu(hand, node, { x: event.clientX, y: event.clientY }, [
          { label: 'Expand Everything Below', onSelect: () => { expandBelowRead(entry); } },
        ]);
      },
    });
    if (before) {
      // The open rows carry over to the tree with the other columns.
      const model = handTree(hand);
      const copy = (entries) => {
        for (const entry of entries) {
          if (!before.isExpanded(entry.key)) continue;
          tree.expand(entry.key);
          copy(entry.children());
        }
      };
      copy(model.roots);
    }
    clear(scroll).append(tree.el);
  }

  function expandBelow(entry, budget = { left: 1500 }) {
    if (!entry.next || budget.left-- <= 0) return;
    tree.expand(entry.key);
    for (const child of entry.children()) expandBelow(child, budget);
  }

  // A part of a large tree: the decisions a few levels down are read first.
  const LEVELS = 3;
  async function readBelow(path) {
    if (isPartial(hand.result)) await ensureDecisions(hand, [path], LEVELS);
  }
  async function expandBelowRead(entry) {
    await readBelow(entry.childPath);
    const again = handTree(hand).entryOf(entry.decision.path, entry.index);
    if (again) expandBelow(again);
    tree.refresh();
  }
  async function expandAllRead() {
    const first = handTree(hand).first;
    if (first) await readBelow(first.path);
    tree.expandAll();
  }

  // ---- the info popup of a row ----

  const popup = h('div', { class: 'info-popup', role: 'tooltip', hidden: true });
  let popupTimer = null;
  let popupKey = null;

  function hidePopup() {
    clearTimeout(popupTimer);
    popupKey = null;
    popup.hidden = true;
  }

  function entryOfRow(tr) {
    const [path, index] = [tr.dataset.key.slice(0, tr.dataset.key.lastIndexOf('#')), Number(tr.dataset.key.slice(tr.dataset.key.lastIndexOf('#') + 1))];
    return handTree(hand).entryOf(path, index);
  }

  function showPopup(tr) {
    const entry = entryOfRow(tr);
    if (!entry) return;
    const modeId = columnMode === 'off' ? 'selected' : columnMode;
    const made = cellOfEntry(entry, modeId);
    if (!made) return;
    const info = describeEntry(entry, bb());
    const seat = seats()[entry.decision.player];
    const canvas = h('canvas', { 'aria-hidden': 'true' });
    drawGrid(canvas, made.cellOf, { cell: 24, gap: 1, labels: true, aspect: 1.15 });
    const lines = [];
    const reach = made.view.reach;
    if (reach) {
      const share = reach.reduce((sum, r, i) => sum + r * classCombos(CLASS_NAMES[i]), 0) / 1326;
      if (share < 0.9999) lines.push(`${seat} reaches this decision with ${(share * 100).toFixed(1)}% of the hands, ${(100 - share * 100).toFixed(1)}% are removed by earlier actions of ${seat}.`);
    }
    const action = made.view.actions[entry.index];
    clear(popup).append(
      h('div', { class: 'tip-head' }, h('strong', null, `Details for ${seat} ${info.word}${info.amountBb != null ? ` ${plain(info.amountBb, 2)}` : ''}`), h('span', { class: 'hint' }, made.mode.title)),
      canvas,
      h('p', { class: 'hint' }, `${pct(action.frequency ?? 0)} of the hands that get here${action.combos != null ? `, ${plain(action.combos, 1)} combinations` : ''}.${hasDetail(hand) ? '' : ' Reading EVs and reach...'}`),
      lines.map((line) => h('p', { class: 'hint' }, line)));
    popup.hidden = false;
    if (!popup.isConnected) document.body.append(popup);
    const r = tr.getBoundingClientRect();
    const box = popup.getBoundingClientRect();
    let x = r.right + 8;
    if (x + box.width > window.innerWidth - 6) x = Math.max(6, r.left - box.width - 8);
    let y = Math.min(r.top, window.innerHeight - box.height - 6);
    y = Math.max(6, y);
    popup.style.left = `${x}px`;
    popup.style.top = `${y}px`;
  }

  scroll.addEventListener('mouseover', (e) => {
    if (!popupOn) return;
    const tr = e.target.closest?.('tr[data-key]');
    if (!tr || tr.dataset.key === popupKey) return;
    clearTimeout(popupTimer);
    popupKey = tr.dataset.key;
    popup.hidden = true;
    popupTimer = setTimeout(() => { if (tr.isConnected && popupKey === tr.dataset.key) showPopup(tr); }, 550);
  });
  scroll.addEventListener('mouseleave', hidePopup);
  scroll.addEventListener('scroll', hidePopup);
  scroll.addEventListener('mousedown', hidePopup);
  scroll.addEventListener('keydown', hidePopup);

  // ---- head ----

  const count = h('span', { class: 'hint' });
  const columnSelect = h('select', { class: 'small', 'aria-label': 'Strategy column of the tree', title: 'What the small grid of each row shows' },
    h('option', { value: 'off' }, 'Strategy column: off'),
    COLUMN_MODES.map((id) => h('option', { value: id }, `Strategy column: ${rangeModes().find((m) => m.id === id)?.short || id}`)));
  columnSelect.value = columnMode;
  columnSelect.addEventListener('change', () => {
    columnMode = columnSelect.value;
    prefs.set('treeGrid', columnMode);
    makeTree();
    tree.setRoots(handTree(hand).roots);
    syncSelection();
  });
  const popupBox = h('input', { type: 'checkbox', id: `info-popup-${hand.id}`, checked: popupOn });
  popupBox.addEventListener('change', () => {
    popupOn = popupBox.checked;
    prefs.set('infoPopup', popupOn);
    if (!popupOn) hidePopup();
  });

  const el = h('div', { class: 'panel tree-panel' },
    h('div', { class: 'panel-head' }, h('h2', null, 'Decision tree'), count,
      h('span', { class: 'spacer' }),
      h('button', { type: 'button', class: 'small', onclick: () => expandAllRead(), title: 'Open every row (up to 2000 decisions; of a large Monte Carlo hand, the first levels)' }, 'Expand all'),
      h('button', { type: 'button', class: 'small', onclick: () => tree.collapseAll() }, 'Collapse')),
    h('div', { class: 'panel-head tree-options' }, columnSelect,
      h('span', { class: 'field check inline', title: 'Hovering a row shows its grid large (HRC\'s info popup)' }, popupBox, h('label', { for: popupBox.id }, 'Info popup'))),
    scroll);

  bindNodeKeys(el, hand, () => {
    const { decision, entry, action } = ctx.selected();
    return decision && entry ? { hand, entry, decision, action } : null;
  });

  function syncSelection() {
    const { decision, entry } = ctx.selected();
    if (!decision || !entry) return;
    tree.select(entry.key, { ancestors: handTree(hand).ancestorKeys(decision.path) });
  }

  makeTree();
  const offTheme = onThemeChange(() => { if (columnMode !== 'off') tree.refresh(); });
  const offPrefs = bus.on('prefs', (key) => {
    if (key !== 'infoPopup') return;
    popupOn = prefs.get('infoPopup') !== false;
    popupBox.checked = popupOn;
    if (!popupOn) hidePopup();
  });
  const off = () => { offTheme(); offPrefs(); };

  return {
    el,
    update(reason) {
      if (reason === 'result') {
        hidePopup();
        ledTo.clear();
        const model = handTree(hand);
        tree.setRoots(model.roots);
        const decisions = hand.result?.selection?.decisions ?? model.byPath.size;
        count.textContent = decisions ? `${decisions} decision${decisions === 1 ? '' : 's'}` : '';
      }
      syncSelection();
    },
    dispose() {
      off();
      clearTimeout(popupTimer);
      popup.remove();
    },
  };
}
