// The node commands: what HRC's strategy table offers in its context menu.
// Each is a command of the 'node' menu (commands.js) and runs on
// ctx.node = { hand, entry, decision, action }, or on the selected action of
// the hand when started with a key.
//
// Copy / Paste Range, Copy / Paste Strategy, Edit Range, Lock / Unlock, Set
// Strategy, Frequency Lock, Best Response, Prune Action, Prune Children, the
// two resets, the four node plots, Copy as CSV and Export Grid.
//
// A decision after the flop of a whole Monte Carlo hand keeps a strategy per bucket of the
// card abstraction (HRC fails when it shows such a node locked; here it works). Edit Range
// and Set Strategy take a range per combo or per class on the board shown, which the server
// maps onto the buckets (`lock.board`: each bucket a combo of the board falls into gets the
// mean of their weights, the other buckets keep their frequency); Lock / Unlock locks the
// action as it is played. A decision of a postflop calculation keeps a strategy per hand: the
// same dialogs give each combo of its range its weight, on the calculation's board (with the
// later cards chosen for a decision on a later street).
//
// A change goes through applySteps() of detail.js: one more step on the solved
// hand (`steps` of nash / load).

import { fs, run as callOp } from '../api.js';
import { registerCommand } from '../commands.js';
import { applySteps, DISPLAY_UNITS, displayUnit, nodeRef, queryHand, setDisplayUnit, sourceOf, unitOf } from '../detail.js';
import { h, copyText, field, plain, uid } from '../dom.js';
import { describeEntry, handTree, seatsOf, STREETS } from '../hand.js';
import { buildView } from '../rangeview.js';
import { selectNode, setStatus } from '../state.js';
import { pickFile } from '../widgets/filepicker.js';
import { CLASS_INDEX, CLASS_NAMES } from '../widgets/grid.js';
import { parseCards } from '../widgets/cards.js';
import { gridPng, saveBlob } from '../widgets/gridcanvas.js';
import { confirmDialog, openModal, promptDialog } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';
import { createTree } from '../widgets/tree.js';
import { openPlot } from './hand-graph.js';
import { rangeViewOf } from './hand-range.js';
import { selectedNode } from './node-menu.js';
import { editRange } from './range-editor.js';

const nodeOf = (ctx) => ctx.node || selectedNode(ctx.hand);
const handOf = (ctx) => ctx.node?.hand || ctx.hand;

const isPreflop = (node) => (node.decision.street ?? 0) === 0;
const editable = (ctx) => {
  const node = nodeOf(ctx);
  const hand = handOf(ctx);
  return !!node && !!hand && !hand.viewer && !hand.run && (hand.engine !== 'monte_carlo' || !!hand.work);
};
const editablePreflop = (ctx) => editable(ctx) && isPreflop(nodeOf(ctx));
/** A decision of a postflop calculation (a Monte Carlo hand from a board with ranges): one strategy per hand. */
const calcPostflop = (node) => !!node && !isPreflop(node) && node.hand.engine === 'monte_carlo' && !!node.hand.args?.subtree;
/** A decision after the flop of a whole Monte Carlo hand: one strategy per bucket of the card abstraction. */
const wholeHandPostflop = (node) => !!node && !isPreflop(node) && node.hand.engine === 'monte_carlo' && !node.hand.args?.subtree;
/** A decision after the flop of a Monte Carlo hand, whose ranges are given per combo on a board. */
const onBoard = (node) => wholeHandPostflop(node) || calcPostflop(node);
/** Preflop, or after the flop of a Monte Carlo hand: ranges can be set (after the flop on a board). */
const editableRange = (ctx) => editable(ctx) && (isPreflop(nodeOf(ctx)) || onBoard(nodeOf(ctx)));
/** Lock / Unlock: also after the flop of any Monte Carlo hand, where the action is locked as it is played. */
const lockable = (ctx) => editable(ctx) && (isPreflop(nodeOf(ctx)) || handOf(ctx)?.engine === 'monte_carlo');

/** The board a range after the flop is given on: the hand's board up to the decision's street. */
function boardFor(node) {
  const needed = (node.decision.street ?? 0) + 2;
  const fixed = node.hand.args?.subtree?.board || '';
  const cards = parseCards(node.hand.board || fixed);
  if (cards.length < needed && fixed) {
    throw new Error(`This decision of the postflop calculation is on the ${STREETS?.[node.decision.street]?.toLowerCase?.() || 'next street'}: add ${needed - cards.length === 1 ? 'the card' : 'the cards'} after ${parseCards(fixed).join(' ')} in the range panel first (Choose board...).`);
  }
  if (cards.length < needed) {
    throw new Error(`A range after the flop is given on a board: choose ${needed === 3 ? 'a flop' : needed === 4 ? 'a flop and a turn card' : 'all five board cards'} in the range panel first (Choose board...).`);
  }
  return cards.slice(0, needed).join('');
}
const monteCarlo = (ctx) => handOf(ctx)?.engine === 'monte_carlo';
const enumerated = (ctx) => handOf(ctx)?.engine === 'enumerated';

function nameOf(node) {
  const info = describeEntry(node.entry, node.hand.args.big_blind);
  return `${seatsOf(node.hand)[node.decision.player]} ${info.word}${info.amountBb != null ? ` ${plain(info.amountBb, 2)}` : ''}`;
}

/** The clipboard's text; where the browser keeps it to itself, a dialog to paste into. */
async function clipboardText(given, title) {
  if (given != null && given !== '') return given;
  try {
    const text = await navigator.clipboard.readText();
    if (text && text.trim()) return text;
  } catch { /* asked below */ }
  const area = h('textarea', { rows: 5, spellcheck: false, class: 'mono', 'aria-label': 'Text to paste' });
  return openModal({
    title, width: 560,
    body: h('div', null, h('p', { class: 'hint' }, 'The browser did not hand over the clipboard. Paste the text here (Ctrl+V).'), area),
    buttons: [{ label: 'Cancel', value: null }, { label: 'Use', primary: true, onClick: () => area.value }],
  }).result;
}

// ---- strategies as text ----

const STRATEGY_HEAD = 'HRC strategy';

/** A whole decision as text: one line per action, "label: range". */
function strategyText(node) {
  return [`${STRATEGY_HEAD} ${node.decision.path}`, ...node.decision.actions.map((a) => `${a.action}: ${a.range || ''}`)].join('\n');
}

/** Reads strategyText() back: [{ label, range }] or null if the text is something else. */
function parseStrategy(text) {
  const lines = String(text).split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  if (!lines.length || !lines[0].startsWith(STRATEGY_HEAD)) return null;
  return lines.slice(1).map((line) => {
    const at = line.indexOf(':');
    return { label: line.slice(0, at).trim(), range: line.slice(at + 1).trim() };
  });
}

// ---- choosing an action of the tree (HRC's node selection dialogs) ----

function pickAction(hand, { title, hint, start, allow = () => true, okLabel = 'Select' }) {
  const model = handTree(hand);
  const bb = hand.args.big_blind || 0;
  let chosen = null;
  const note = h('p', { class: 'hint', role: 'status' });
  const tree = createTree({
    label: title,
    key: (entry) => entry.key,
    children: (entry) => entry.children().filter((child) => (child.decision.street ?? 0) === 0),
    columns: [
      { title: 'Action', render: (entry) => { const info = describeEntry(entry, bb); return `${info.word}${info.amountBb != null ? ` ${plain(info.amountBb, 2)}` : ''}`; } },
      { title: 'Player', render: (entry) => seatsOf(hand)[entry.decision.player] },
      { title: 'Range', class: 'numeric', render: (entry) => `${((entry.action.frequency ?? 0) * 100).toFixed(1)}%` },
    ],
    rowClass: (entry) => (allow(entry) ? '' : 'tree-unused'),
    onSelect(entry) {
      chosen = entry;
      note.textContent = allow(entry) ? `${seatsOf(hand)[entry.decision.player]} at ${entry.decision.path}` : 'This action cannot be used here (the first action of a decision has no EVs).';
    },
  });
  tree.setRoots(model.roots);
  if (start) {
    tree.select(start.key, { ancestors: model.ancestorKeys(start.decision.path) });
    chosen = start;
  }
  return openModal({
    title, width: 560,
    body: h('div', null, hint ? h('p', { class: 'hint' }, hint) : null, h('div', { class: 'tree-scroll short' }, tree.el), note),
    buttons: [{ label: 'Cancel', value: null }, {
      label: okLabel, primary: true,
      onClick(modal) {
        if (!chosen || !allow(chosen)) {
          modal.showError('Select an action that is not the first of its decision.');
          return false;
        }
        return chosen;
      },
    }],
  }).result;
}

// ---- dialogs ----

async function frequencyLockDialog(node) {
  const { hand, decision } = node;
  const unit = unitOf(hand);
  const factor = unit?.factor || 1;
  const lock = decision.frequency_lock;
  const view = buildView(hand, decision, node.action);
  const rows = decision.actions.map((a, i) => {
    const target = h('input', { type: 'number', min: 0, max: 100, step: 'any', placeholder: 'Auto', value: lock?.targets?.[i] != null ? Number((lock.targets[i] * 100).toFixed(3)) : '', 'aria-label': `Target frequency of ${a.action} in percent` });
    const edge = h('input', { type: 'number', step: 'any', value: lock?.edge?.[i] ? Number(lock.edge[i].toFixed(6)) : 0, 'aria-label': `Edge of ${a.action}` });
    const sync = () => { edge.disabled = target.value.trim() !== ''; };
    target.addEventListener('input', sync);
    sync();
    return { target, edge, name: view ? `${view.actions[i].word}${view.actions[i].amountText}` : a.action, now: a.frequency };
  });
  const body = h('div', null,
    h('p', { class: 'hint' }, 'The player takes each action with the target frequency over all hands and chooses the hands himself. Leave a target empty for "Auto"; an action without a target can have an edge instead, a bonus on its value',
      unit ? ` in ${unit.symbol === '%' ? `percent of ${unit.title || 'equity'}` : unit.symbol || 'chips'}` : '', '. The decision starts learning anew.'),
    h('table', { class: 'data' },
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Action'), h('th', { scope: 'col', class: 'numeric' }, 'Now'), h('th', { scope: 'col' }, 'Target frequency %'), h('th', { scope: 'col' }, `Edge${unit?.symbol ? ` [${unit.symbol}]` : ''}`))),
      h('tbody', null, rows.map((r) => h('tr', null, h('th', { scope: 'row' }, r.name), h('td', { class: 'numeric' }, `${((r.now ?? 0) * 100).toFixed(1)}%`), h('td', null, r.target), h('td', null, r.edge))))));
  const read = (modal) => {
    const targets = [];
    const edges = [];
    for (const r of rows) {
      const text = r.target.value.trim();
      const t = text === '' ? null : Number(text);
      if (t != null && (!Number.isFinite(t) || t < 0 || t > 100)) {
        modal.showError('A target frequency is a number from 0 to 100.');
        return null;
      }
      const e = t == null ? Number(r.edge.value || 0) : 0;
      if (!Number.isFinite(e)) {
        modal.showError('An edge is a number.');
        return null;
      }
      targets.push(t == null ? -1 : t / 100);
      // HRC shows the edge negated and in the display unit; the engine takes it in the model's unit.
      edges.push(e === 0 ? 0 : -e / factor);
    }
    const sum = targets.filter((t) => t >= 0).reduce((a, b) => a + b, 0);
    if (sum > 1 + 1e-9) {
      modal.showError('The target frequencies add up to more than 100%.');
      return null;
    }
    if (targets.every((t) => t >= 0)) {
      modal.showError('Leave at least one action without a target.');
      return null;
    }
    return { targets, edge: edges };
  };
  return openModal({
    title: `Configure target frequencies: ${seatsOf(hand)[decision.player]} at ${decision.path}`, body, width: 620,
    buttons: [
      { label: 'Cancel', value: null },
      { label: 'Reset', onClick() { for (const r of rows) { r.target.value = ''; r.edge.value = 0; r.edge.disabled = false; } return false; } },
      { label: 'Apply', primary: true, onClick: (modal) => read(modal) ?? false },
    ],
  }).result;
}

async function setStrategyDialog(node, board = null) {
  const { hand, decision } = node;
  const view = buildView(hand, decision, node.action) || { unit: unitOf(hand), actions: decision.actions.map((a) => ({ word: a.action, amountText: '', ev: null })) };
  const lock = h('input', { type: 'checkbox', checked: true });
  const rows = decision.actions.map((a, i) => {
    const input = h('textarea', { rows: 2, spellcheck: false, class: 'mono', value: a.range || '', 'aria-label': `Range of ${a.action}` });
    const edit = h('button', { type: 'button', class: 'small', onclick: async () => {
      const edited = await editRange({ title: `Range of ${view.actions[i].word}${view.actions[i].amountText}`, range: input.value, ev: view.actions[i].ev, unit: view.unit });
      if (edited) input.value = edited.range;
    } }, 'Edit...');
    return { input, name: `${view.actions[i].word}${view.actions[i].amountText}`, edit, was: a.range || '' };
  });
  const body = h('div', null,
    h('p', { class: 'hint' }, 'One range per action: how often each hand takes it. The frequencies of a hand should add up to 1. An action whose text is left as it is stays untouched.'),
    board && calcPostflop(node) ? h('p', { class: 'note' }, `On ${parseCards(board).join(' ')}, per combo (AhKh:0.5) or per class (every combo of the class). This decision keeps a strategy per hand: each hand of the range takes its weight, a hand not named 0.`)
      : board ? h('p', { class: 'note' }, `After the flop: on ${parseCards(board).join(' ')}, per combo (AhKh:0.5) or per class. Each bucket of the card abstraction that combos of this board fall into gets the mean of their weights; the other buckets keep their frequency.`) : null,
    rows.map((r) => h('div', { class: 'field' }, h('label', { for: (r.input.id = uid('f')) }, r.name), h('div', { class: 'slider-row' }, r.input, r.edit))),
    field('Lock the actions set here', lock, 'Without the lock the next calculation moves them again.'));
  return openModal({
    title: `Set strategy: ${seatsOf(hand)[decision.player]} at ${decision.path}`, body, width: 640,
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Set', primary: true,
      onClick(modal) {
        const ranges = rows.map((r) => (r.input.value.trim() === r.was.trim() ? null : r.input.value.trim()));
        if (ranges.every((r) => r == null)) {
          modal.showError('No range was changed.');
          return false;
        }
        return { ranges, lock: lock.checked };
      },
    }],
  }).result;
}

/** Per combo on the board: [{ hand, cls, reach, strategy }] of one action, from the range export. */
async function combosOnBoard(node, action, board) {
  const { hand, decision } = node;
  const result = await queryHand(hand, { export: { format: 'csv', node: decision.path, action, board, detail: 'combo' } }, { label: 'Reading the strategy on the board...' });
  const content = result.export?.content ?? '';
  return content.split('\n').slice(1).filter(Boolean).map((line) => {
    const [name, cls, reach, strategy] = line.split(',');
    return { hand: name, cls, reach: Number(reach), strategy: Number(strategy) };
  });
}

const comboText = (combos) => combos.filter((c) => c.strategy > 0)
  .map((c) => (c.strategy >= 0.99995 ? c.hand : `${c.hand}:${Number(c.strategy.toFixed(4))}`)).join(', ');

/**
 * Edit Range on a decision after the flop of a whole hand: a range per combo or per class on
 * the board shown (the grid button edits it by class), which the server maps onto the
 * decision's buckets. Returns { range, board, lock, changed } or null.
 */
async function postflopRangeDialog(node, { title, locked }) {
  const board = boardFor(node);
  const combos = await combosOnBoard(node, node.action, board);
  const start = comboText(combos);
  const text = h('textarea', { rows: 8, spellcheck: false, class: 'mono', style: 'flex: 1; width: 100%', value: start, 'aria-label': 'Range per combo or per class' });
  const lock = h('input', { type: 'checkbox', checked: true });
  const street = STREETS?.[node.decision.street] || 'this street';
  const grid = h('button', { type: 'button', class: 'small', onclick: async () => {
    // The grid edits by class: each class starts at the mean of its combos on the board.
    const sums = new Float64Array(169);
    const counts = new Float64Array(169);
    for (const c of combos) {
      const i = CLASS_INDEX.get?.(c.cls) ?? CLASS_NAMES.indexOf(c.cls);
      if (i >= 0) { sums[i] += c.strategy; counts[i] += 1; }
    }
    const classes = CLASS_NAMES.map((name, i) => (counts[i] && sums[i] > 0 ? (sums[i] / counts[i] >= 0.99995 ? name : `${name}:${Number((sums[i] / counts[i]).toFixed(4))}`) : null)).filter(Boolean).join(', ');
    const edited = await editRange({ title: `${title} (by class)`, range: text.value === start ? classes : text.value, hint: `By class: every combo of a class on ${parseCards(board).join(' ')} gets the class's weight.` });
    if (edited) text.value = edited.range;
  } }, 'Edit as grid...');
  const body = h('div', null,
    h('p', { class: 'hint' }, `On ${parseCards(board).join(' ')} (${street}): how often each combo takes the action. Combos (AhKh:0.5) and hand classes (AKs, TT+:0.5) can be mixed.`),
    h('div', { style: 'display: flex; gap: 8px; align-items: flex-start; margin: 8px 0' }, text, grid),
    calcPostflop(node)
      ? h('p', { class: 'note' }, 'This decision of the postflop calculation keeps one strategy per hand: each hand of the range takes its weight, a hand not named 0.')
      : h('p', { class: 'note' }, 'This decision keeps one strategy per bucket of the card abstraction, and a bucket holds combos of other boards too. '
        + 'Each bucket that combos of this board fall into is set to the mean of their weights; the other buckets keep their current frequency. The lock holds on every board where those buckets appear.'),
    field('Lock the action', lock, 'Without the lock the next calculation moves it again.'));
  return openModal({
    title, body, width: 640,
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'OK', primary: true,
      onClick(modal) {
        const range = text.value.trim();
        if (!range) {
          modal.showError(calcPostflop(node) ? 'Give a range (an empty one would set every hand to 0).' : 'Give a range (an empty one would set every bucket of the board to 0).');
          return false;
        }
        return { range, board, lock: lock.checked, changed: range !== start.trim(), locked };
      },
    }],
  }).result;
}

// ---- export ----

async function exportContent(node, format, title) {
  const { hand, decision, action } = node;
  const display = displayUnit() === 'regular_prizes' ? 'regular_prizes' : 'table_equity';
  const spec = { format, node: hand.engine === 'monte_carlo' ? decision.path : decision.path.slice(1, -1), action, display, ...(title ? { title } : {}) };
  if ((decision.street ?? 0) > 0) {
    if (hand.engine !== 'monte_carlo') throw new Error('Decisions after the flop belong to Monte Carlo hands.');
    spec.board = hand.board;
    if (format === 'csv') spec.detail = 'class';
  }
  const result = await queryHand(hand, { export: spec }, { label: 'Exporting the range...' });
  const content = result.export?.content ?? (typeof result.export === 'string' ? result.export : null);
  if (content == null) throw new Error('The export came back empty.');
  return content;
}

async function exportGrid(node) {
  const { hand } = node;
  const shown = rangeViewOf(hand);
  const name = h('input', { type: 'text', value: nameOf(node), spellcheck: false });
  const formats = [['png', 'PNG image', 'The grid as it is shown now, drawn by the browser'], ['html', 'HTML Chart', 'HRC\'s page with the 13x13 table (frequency, hand, EV against folding)'], ['csv', 'CSV', 'Hand,Played,EV']];
  let format = 'png';
  const group = uid('export');
  const where = [['download', 'Download through the browser'], ['server', 'Save to a file on the server\'s machine...']];
  let target = 'download';
  const group2 = uid('export-to');
  const body = h('div', null, field('Range name', name),
    h('fieldset', { class: 'choices' }, h('legend', null, 'Format'), formats.map(([id, label, hint]) => {
      const input = h('input', { type: 'radio', name: group, id: uid('x'), checked: id === format, onchange: () => { format = id; } });
      return h('div', { class: 'field check' }, input, h('label', { for: input.id }, label), h('p', { class: 'hint' }, hint));
    })),
    h('fieldset', { class: 'choices' }, h('legend', null, 'Where'), where.map(([id, label]) => {
      const input = h('input', { type: 'radio', name: group2, id: uid('x'), checked: id === target, onchange: () => { target = id; } });
      return h('div', { class: 'field check' }, input, h('label', { for: input.id }, label));
    })));
  const ok = await openModal({ title: 'Export Grid', body, width: 520, buttons: [{ label: 'Cancel', value: null }, { label: 'Export', primary: true, value: true }] }).result;
  if (!ok) return;
  const title = name.value.trim() || nameOf(node);
  const fileName = `${title.replace(/[\\/:*?"<>|]+/g, '_')}.${format}`;
  let content;
  if (format === 'png') {
    if (!shown?.usable) throw new Error('The grid shows nothing to export yet.');
    content = await gridPng(shown.cellOf, { title: `${title} (${shown.mode.title})` });
  } else {
    content = await exportContent(node, format, title);
  }
  if (target === 'download') {
    saveBlob(content, fileName, format === 'png' ? 'image/png' : format === 'html' ? 'text/html' : 'text/csv');
    toast(`Exported ${fileName}`);
    return;
  }
  const path = await pickFile({ mode: 'save', title: 'Export Grid', filters: [{ label: format.toUpperCase(), ext: [format] }], name: fileName });
  if (!path) return;
  await fs.write(path, content, true);
  setStatus(`Exported ${path}`);
  toast(`Exported to ${path}`);
}

// ---- plots ----

async function plot(node, spec, subtitle) {
  const { hand } = node;
  const result = await queryHand(hand, { plots: [spec] }, { label: 'Calculating the plot...' });
  const made = result.plots?.[0];
  if (!made) throw new Error('The plot came back empty.');
  openPlot(hand, made, { subtitle, unit: result.unit || unitOf(hand) });
}

const notFirst = (entry) => entry.index > 0;

// ---- registration ----

export function registerNodeCommands() {
  const preflopNode = (ctx) => !!nodeOf(ctx) && isPreflop(nodeOf(ctx));

  // Clipboard
  registerCommand({
    id: 'node.copyRange', title: 'Copy Range', menu: 'node', group: 1, order: 10, localKeys: 'Ctrl+C', bar: true,
    description: 'The action\'s range to the clipboard: the hands that take it, counting how often each gets here',
    enabled: (ctx) => !!nodeOf(ctx)?.entry.action.range,
    async run(ctx) {
      const { entry } = nodeOf(ctx);
      const text = entry.action.range_reached ?? entry.action.range;
      toast((await copyText(text)) ? 'Range copied' : 'The browser refused access to the clipboard', 'info');
    },
  });
  registerCommand({
    id: 'node.pasteRange', title: 'Paste Range', menu: 'node', group: 1, order: 20, localKeys: 'Ctrl+V', bar: true,
    description: 'Set the action\'s range from the clipboard and lock it; each weight is divided by how often the hand gets here',
    enabled: editablePreflop,
    async run(ctx) {
      const node = nodeOf(ctx);
      const text = await clipboardText(ctx.text, 'Paste Range');
      if (!text || !text.trim()) return;
      if (parseStrategy(text)) throw new Error('The clipboard holds a whole strategy: use Paste Strategy.');
      await applySteps(node.hand, [{ lock: { node: nodeRef(node.decision), action: node.action, range: text.trim(), of: 'range' } }], { label: 'Pasting the range...' });
      toast(`Range of ${nameOf(node)} set and locked`);
    },
  });
  registerCommand({
    id: 'node.copyStrategy', title: 'Copy Strategy', menu: 'node', group: 1, order: 30, localKeys: 'Ctrl+Shift+C',
    description: 'The whole decision, every action with its range, to the clipboard',
    enabled: preflopNode,
    async run(ctx) {
      toast((await copyText(strategyText(nodeOf(ctx)))) ? 'Strategy copied' : 'The browser refused access to the clipboard', 'info');
    },
  });
  registerCommand({
    id: 'node.pasteStrategy', title: 'Paste Strategy', menu: 'node', group: 1, order: 40, localKeys: 'Ctrl+Shift+V',
    description: 'Replace the decision\'s strategy from the clipboard: a copied strategy sets every action, a single range sets the selected action; they are locked',
    enabled: editablePreflop,
    async run(ctx) {
      const node = nodeOf(ctx);
      const text = await clipboardText(ctx.text, 'Paste Strategy');
      if (!text || !text.trim()) return;
      const whole = parseStrategy(text);
      if (whole) {
        if (whole.length !== node.decision.actions.length) throw new Error(`The copied strategy has ${whole.length} actions, this decision has ${node.decision.actions.length}.`);
        await applySteps(node.hand, [{ set_strategy: { node: nodeRef(node.decision), ranges: whole.map((a) => a.range) } }], { label: 'Pasting the strategy...' });
        toast(`Strategy of ${seatsOf(node.hand)[node.decision.player]} at ${node.decision.path} set and locked`);
      } else {
        await applySteps(node.hand, [{ lock: { node: nodeRef(node.decision), action: node.action, range: text.trim() } }], { label: 'Pasting the strategy...' });
        toast(`Strategy of ${nameOf(node)} set and locked`);
      }
    },
  });

  // Ranges and locks
  registerCommand({
    id: 'node.editRange', title: 'Edit Range...', menu: 'node', group: 2, order: 10, keys: 'Alt+E', bar: true,
    description: 'Open the range editor on the action; OK writes the range back. After the flop of a Monte Carlo hand: per combo or class on the board shown, mapped onto the buckets',
    enabled: editableRange,
    async run(ctx) {
      const node = nodeOf(ctx);
      const { hand, decision, action } = node;
      if (onBoard(node)) {
        const locked = !!decision.actions[action].locked;
        const edited = await postflopRangeDialog(node, { title: `Edit Range: ${nameOf(node)}`, locked });
        if (!edited) return;
        const ref = nodeRef(decision);
        if (!edited.changed) {
          if (edited.lock === locked) return;
          await applySteps(hand, [edited.lock ? { lock: { node: ref, action, range: 'current' } } : { unlock: { node: ref, action } }], { label: edited.lock ? 'Locking the range...' : 'Unlocking the range...' });
          return;
        }
        const steps = [{ lock: { node: ref, action, range: edited.range, board: edited.board } }];
        if (!edited.lock) steps.push({ unlock: { node: ref, action } });
        await applySteps(hand, steps, { label: 'Setting the range...' });
        toast(`Range of ${nameOf(node)} set on ${parseCards(edited.board).join(' ')}${edited.lock ? ' and locked' : ''}`);
        return;
      }
      const view = buildView(hand, decision, action);
      const current = view.actions[action];
      const edited = await editRange({ title: `Edit Range: ${nameOf(node)}`, range: decision.actions[action].range || '', ev: current.ev, unit: view.unit, locked: current.locked, withLock: true });
      if (!edited) return;
      const ref = nodeRef(decision);
      if (!edited.changed) {
        if (edited.lock === current.locked) return;
        await applySteps(hand, [edited.lock ? { lock: { node: ref, action, range: hand.engine === 'monte_carlo' ? 'current' : decision.actions[action].range || '' } } : { unlock: { node: ref, action } }], { label: edited.lock ? 'Locking the range...' : 'Unlocking the range...' });
        return;
      }
      const steps = [{ lock: { node: ref, action, range: edited.range } }];
      if (!edited.lock) steps.push({ unlock: { node: ref, action } });
      await applySteps(hand, steps, { label: 'Setting the range...' });
      toast(`Range of ${nameOf(node)} set${edited.lock ? ' and locked' : ''}`);
    },
  });
  registerCommand({
    id: 'node.lock', title: 'Lock / Unlock Range', menu: 'node', group: 2, order: 20, keys: 'Alt+L', bar: true, barTitle: 'Lock / Unlock',
    description: 'Keep the range fixed during further calculations, or release it (after the flop: as it is played now)',
    enabled: lockable,
    async run(ctx) {
      const node = nodeOf(ctx);
      const { hand, decision, action } = node;
      const ref = nodeRef(decision);
      if (decision.actions[action].locked) {
        await applySteps(hand, [{ unlock: { node: ref, action } }], { label: 'Unlocking the range...' });
        toast(`${nameOf(node)} unlocked`);
      } else {
        await applySteps(hand, [{ lock: { node: ref, action, range: hand.engine === 'monte_carlo' ? 'current' : decision.actions[action].range || '' } }], { label: 'Locking the range...' });
        toast(`${nameOf(node)} locked`);
      }
    },
  });
  registerCommand({
    id: 'node.setStrategy', title: 'Set Strategy of the Decision...', menu: 'node', group: 2, order: 30,
    description: 'Type or edit one range per action of the decision (after the flop of a Monte Carlo hand: on the board shown, mapped onto the buckets)',
    enabled: editableRange,
    async run(ctx) {
      const node = nodeOf(ctx);
      const board = onBoard(node) ? boardFor(node) : null;
      const made = await setStrategyDialog(node, board);
      if (!made) return;
      await applySteps(node.hand, [{ set_strategy: { node: nodeRef(node.decision), ranges: made.ranges, lock: made.lock, ...(board ? { board } : {}) } }], { label: 'Setting the strategy...' });
    },
  });
  registerCommand({
    id: 'node.frequencyLock', title: 'Frequency Lock...', menu: 'node', group: 2, order: 40,
    description: 'Monte Carlo: make the player take the actions of this decision with given overall frequencies',
    enabled: (ctx) => editableRange(ctx) && monteCarlo(ctx),
    async run(ctx) {
      const node = nodeOf(ctx);
      const made = await frequencyLockDialog(node);
      if (!made) return;
      await applySteps(node.hand, [{ frequency_lock: { node: nodeRef(node.decision), targets: made.targets, edge: made.edge } }], { label: 'Setting the frequency lock...' });
      toast('Frequency lock set; run the calculation to reach the targets');
    },
  });
  registerCommand({
    id: 'node.bestResponse', title: 'Best Response', menu: 'node', group: 2, order: 50, keys: 'Alt+B',
    description: 'Set the range to the hands whose EV is not below the first action\'s, and lock it',
    enabled: (ctx) => editablePreflop(ctx) && (monteCarlo(ctx) || nodeOf(ctx).action > 0),
    async run(ctx) {
      const node = nodeOf(ctx);
      await applySteps(node.hand, [{ best_response: { node: nodeRef(node.decision), action: node.action } }], { label: 'Calculating the best response...' });
      toast(`${nameOf(node)} set to the best response and locked`);
    },
  });

  // The tree
  registerCommand({
    id: 'node.prune', title: 'Prune Action', menu: 'node', group: 3, order: 10, keys: 'Ctrl+D',
    description: 'Monte Carlo: remove the selected action and everything below it',
    enabled: (ctx) => editable(ctx) && monteCarlo(ctx) && nodeOf(ctx).decision.actions.length > 1,
    async run(ctx) {
      const node = nodeOf(ctx);
      const { hand, decision } = node;
      if (!(await confirmDialog([`Remove "${nameOf(node)}" at ${decision.path} and everything below it?`, 'This cannot be undone; the hand\'s file changes only when you save.'], { title: 'Prune Action', okLabel: 'Prune', danger: true }))) return;
      await applySteps(hand, [{ prune: { node: nodeRef(decision), action: node.action } }], { label: 'Pruning the action...' });
      const tree = handTree(hand);
      if (!tree.byPath.has(hand.selection.path)) selectNode(hand, tree.first?.path ?? '[]', 0);
      toast('Action pruned');
    },
  });
  registerCommand({
    id: 'node.pruneChildren', title: 'Prune Children', menu: 'node', group: 3, order: 20, keys: 'Ctrl+Shift+D',
    description: 'Monte Carlo, preflop: remove what follows the selected action; the action is locked as it is played',
    enabled: (ctx) => editablePreflop(ctx) && monteCarlo(ctx) && !!nodeOf(ctx).entry.next,
    async run(ctx) {
      const node = nodeOf(ctx);
      if (!(await confirmDialog([`Remove everything that follows "${nameOf(node)}" at ${node.decision.path}?`, 'The hand then ends there the way the first action of every decision below leads to. This cannot be undone.'], { title: 'Prune Children', okLabel: 'Prune', danger: true }))) return;
      await applySteps(node.hand, [{ prune_children: { node: nodeRef(node.decision), action: node.action } }], { label: 'Pruning the children...' });
      toast('Children pruned');
    },
  });
  for (const [id, kind, title, text] of [
    ['node.resetStrategies', 'sums', 'Reset Strategies', 'Forget the average strategies of every decision? The EVs stay.'],
    ['node.resetRegret', 'all', 'Reset Regret', 'Reset every decision completely: strategies and regrets?'],
  ]) {
    registerCommand({
      id, title, menu: 'node', group: 3, order: kind === 'sums' ? 30 : 40,
      description: 'Monte Carlo: on every decision of the hand, before more sampling',
      enabled: (ctx) => editable(ctx) && monteCarlo(ctx),
      async run(ctx) {
        const hand = handOf(ctx);
        if (!(await confirmDialog(text, { title, okLabel: title, danger: true }))) return;
        await applySteps(hand, [{ reset: kind }], { label: `${title}...` });
        toast(`${title}: done`);
      },
    });
  }

  // Plots (enumerated hands, as in HRC)
  const plottable = (ctx) => !!nodeOf(ctx) && enumerated(ctx) && !handOf(ctx).run && (handOf(ctx).result?.iterations > 0 || (handOf(ctx).session?.steps.length ?? 0) > 0);
  registerCommand({
    id: 'node.plotHotCold', title: 'Plot: Hot/Cold Equity Distribution', menu: 'node', group: 4, order: 10,
    description: 'Enumerated hands: each player\'s range after the action by hot/cold equity; needs two or more players in the pot',
    enabled: plottable,
    run: (ctx) => { const node = nodeOf(ctx); return plot(node, { type: 'hot_cold', node: nodeRef(node.decision), action: node.action }, `after ${nameOf(node)} at ${node.decision.path}`); },
  });
  registerCommand({
    id: 'node.plotPlayers', title: 'Plot: Range vs Player Equities', menu: 'node', group: 4, order: 20,
    description: 'Enumerated hands: every player\'s equity against the width of the selected range',
    enabled: (ctx) => plottable(ctx) && nodeOf(ctx).action > 0,
    run: (ctx) => { const node = nodeOf(ctx); return plot(node, { type: 'range_vs_players', node: nodeRef(node.decision), action: node.action }, `range of ${nameOf(node)} at ${node.decision.path}`); },
  });
  registerCommand({
    id: 'node.plotHands', title: 'Plot: Range vs Hand Equities...', menu: 'node', group: 4, order: 30,
    description: 'Enumerated hands: the EV of up to 20 hands at another action along the width of the selected range',
    enabled: (ctx) => plottable(ctx) && nodeOf(ctx).action > 0,
    async run(ctx) {
      const node = nodeOf(ctx);
      const { hand } = node;
      const equity = await pickAction(hand, { title: 'Range vs Hand Equities: the equity range', hint: `The hands' EVs are taken at this action, while the range of ${nameOf(node)} is rebuilt hand by hand.`, start: node.entry.next ? handTree(hand).entryOf(node.entry.childPath, 1) || node.entry : node.entry, allow: notFirst, okLabel: 'Next' });
      if (!equity) return;
      const text = await promptDialog({ title: 'Range vs Hand Equities: the hands', label: 'Up to 20 hands', value: 'AA, TT, 55, 22, AKs, AJo, A5s, KQs, KTo, QJs, T9s, 76s, 72o', okLabel: 'Plot', hint: 'Hand classes or a range in HRC notation; the first 20 hands are plotted.' });
      if (!text) return;
      const parsed = await callOp('range', { range: text });
      const names = Object.entries(parsed.hands || {}).filter(([, w]) => w > 0).map(([name]) => name);
      const order = (name) => CLASS_NAMES.indexOf(name);
      const hands = names.sort((a, b) => order(b) - order(a)).slice(0, 20);
      if (!hands.length) throw new Error('No hand was named.');
      await plot(node, { type: 'range_vs_hands', node: nodeRef(node.decision), action: node.action, equity_node: nodeRef(equity.decision), equity_action: equity.index, hands },
        `range of ${nameOf(node)} at ${node.decision.path}, EVs at ${seatsOf(hand)[equity.decision.player]} ${equity.decision.path} #${equity.index + 1}`);
    },
  });
  registerCommand({
    id: 'node.plotBestResponse', title: 'Plot: Range vs Best Response...', menu: 'node', group: 4, order: 40,
    description: 'Enumerated hands: the best response range and both players\' EV against the width of the selected range',
    enabled: (ctx) => plottable(ctx) && nodeOf(ctx).action > 0,
    async run(ctx) {
      const node = nodeOf(ctx);
      const { hand } = node;
      const response = await pickAction(hand, { title: 'Range vs Best Response: the responding range', hint: `The decision that answers ${nameOf(node)}: the range's own, one above it or one below it.`, start: node.entry.next ? handTree(hand).entryOf(node.entry.childPath, 1) || node.entry : node.entry, allow: notFirst, okLabel: 'Plot' });
      if (!response) return;
      await plot(node, { type: 'range_vs_best_response', node: nodeRef(node.decision), action: node.action, response_node: nodeRef(response.decision), response_action: response.index },
        `range of ${nameOf(node)} at ${node.decision.path}, response of ${seatsOf(hand)[response.decision.player]} at ${response.decision.path}`);
    },
  });

  // Export
  registerCommand({
    id: 'node.copyCsv', title: 'Copy as CSV', menu: 'node', group: 5, order: 10, bar: true,
    description: 'Copy "Hand,Played,EV" of the action to the clipboard',
    enabled: (ctx) => !!nodeOf(ctx) && !handOf(ctx).run && (nodeOf(ctx).action > 0 || monteCarlo(ctx)) && (enumerated(ctx) || !!sourceOf(handOf(ctx))),
    async run(ctx) {
      const content = await exportContent(nodeOf(ctx), 'csv');
      toast((await copyText(content)) ? `Copied ${content.trim().split('\n').length - 1} hands as CSV` : 'The browser refused access to the clipboard', 'info');
    },
  });
  registerCommand({
    id: 'node.exportGrid', title: 'Export Grid...', menu: 'node', group: 5, order: 20, bar: true,
    description: 'Save the range as a PNG image, as HRC\'s HTML chart or as CSV',
    enabled: (ctx) => !!nodeOf(ctx) && !handOf(ctx).run,
    run: (ctx) => exportGrid(nodeOf(ctx)),
  });

  // The display unit, for every hand (HRC's "Equity Display" preference).
  registerCommand({
    id: 'hand.displayUnit', title: 'Display unit', menu: 'Hand', group: 4, order: 30, enabled: (ctx) => !!ctx.hand,
    description: 'The unit of equities and EVs of every hand: the Equity Display preference, or the base unit',
    items: () => DISPLAY_UNITS.map((unit) => ({ label: unit.title, title: unit.hint, checked: displayUnit() === unit.id, onSelect: () => setDisplayUnit(unit.id) })),
  });

  // Moving about
  registerCommand({
    id: 'node.next', title: 'Go to Next Decision', menu: 'node', group: 6, order: 10,
    enabled: (ctx) => !!nodeOf(ctx)?.entry.next,
    run: (ctx) => { const node = nodeOf(ctx); selectNode(node.hand, node.entry.childPath, 0); },
  });
}

