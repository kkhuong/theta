// The hand editor: one open hand. The frame here holds the head (name,
// summary, commands, progress of a running calculation) and a dock (hand-dock.js)
// with the views of the hand: the decision tree on the left, the selected decision
// on the right and the detail panels below, until the user moves, hides or resizes
// them (Window menu). The parts are modules of their own and register themselves:
//
//   registerHandPanel({ id: 'players', title: 'Players', order: 10,
//                       create: (ctx) => ({ el, update(reason) {} }) });
//
// ctx = { hand, tree(): handTree(hand), selected(): { decision, entry, path, action } }.
// update(reason) is called when the panel is visible and something changed:
// 'result' (new strategies; also the first call), 'select' (another node or
// action, or another board), 'hand' (name, file, run state). A panel that is
// not visible is updated when it is shown.

import { fs, run as callOp } from '../api.js';
import { getCommand, isEnabled, registerCommand, runCommand } from '../commands.js';
import { h, clear, duration, pct, plain } from '../dom.js';
import { confirmClose, disposeHand } from '../files.js';
import { describeEntry, handSummary, handTree, seatsOf, STREETS } from '../hand.js';
import { cancelRun, dealsOf } from '../jobs.js';
import { isMcLive, mcView } from '../mclive.js';
import { isPartial } from '../visible.js';
import { bus, hands, selectNode, updateHand } from '../state.js';
import { boardEl, parseCards, pickBoard } from '../widgets/cards.js';
import { activeTab, registerView } from '../workspace.js';
import { registerGraphs } from './hand-graph.js';
import { registerHistoryPanel } from './hand-history.js';
import { createDock, registerHandDock } from './hand-dock.js';
import { registerCorePanels } from './hand-panels.js';
import { createRangePanel } from './hand-range.js';
import { createTreePanel, frequencyLockText } from './hand-tree.js';

const panels = [];

/** Adds a tab to the strip of detail panels of every hand editor opened afterwards. */
export function registerHandPanel(panel) {
  panels.push({ order: 100, ...panel });
  panels.sort((a, b) => a.order - b.order);
}

/** Whether the hand has decisions after the flop. */
export const hasPostflop = (hand) => !!hand.args.subtree || (isPartial(hand.result)
  ? (hand.result.memory?.streets?.flop?.decisions ?? 0) > 0
  : (hand.result?.nodes || []).some((n) => (n.street ?? 0) > 0));

/** The selected decision is not in the hand's part of the tree yet, and has not been found missing. */
const waiting = (hand) => isPartial(hand.result) && !!hand.selection?.path && !hand.result._missing?.has(hand.selection.path);

/** Asks for the board of the postflop rows. A postflop calculation has its own, which can only be extended. */
export async function chooseBoard(hand) {
  const fixed = hand.args.subtree?.board || '';
  const board = await pickBoard({
    title: 'Board for the postflop decisions', min: 0, max: 5, value: hand.board || fixed, fixed,
    hint: fixed ? 'This is a postflop calculation: its board is fixed, later cards can be added.' : 'Decisions after the flop are shown for the hands on this board.',
  });
  if (board == null) return;
  if (fixed && hand.work && board !== (hand.board || fixed)) {
    // Later streets of a postflop calculation are returned per hand for a runout.
    const runout = parseCards(board).slice(parseCards(fixed).length).join(' ');
    const result = isMcLive(hand)
      ? await mcView(hand, runout ? { runout } : {})
      : await callOp('load', runout ? { path: hand.work, runout } : { path: hand.work });
    hand.board = board;
    updateHand(hand, { result });
    return;
  }
  hand.board = board;
  bus.emit('select', hand);
}

function createEditor(tab) {
  const hand = hands.get(tab.params.handId);
  if (!hand) return { el: h('div', { class: 'panel placeholder' }, h('p', null, 'This hand is no longer open.')) };
  hand.board ||= hand.args.subtree?.board || '';

  const ctx = {
    hand,
    tree: () => handTree(hand),
    selected() {
      const tree = handTree(hand);
      let decision = tree.byPath.get(hand.selection.path);
      if (!decision && tree.first && waiting(hand)) {
        // A part of the tree (visible.js): the selected decision is being read; the first stands in.
        const first = tree.first;
        return { decision: first, entry: tree.entryOf(first.path, 0), path: first.path, action: 0, pending: true };
      }
      if (!decision && tree.first) {
        hand.selection = { path: tree.first.path, action: 0 };
        decision = tree.first;
      }
      if (!decision) return { decision: null, entry: null, path: null, action: 0 };
      const action = Math.min(hand.selection.action, decision.actions.length - 1);
      return { decision, entry: tree.entryOf(decision.path, action), path: decision.path, action };
    },
  };

  const title = h('h1', { class: 'hand-title' });
  const summary = h('p', { class: 'hand-summary' });
  const notes = h('div', { class: 'hand-notes' });
  const buttons = h('div', { class: 'hand-buttons' });
  const progress = h('div', { class: 'run-banner', hidden: true });
  const treePanel = createTreePanel(ctx);
  const rangePanel = createRangePanel(ctx);
  const shown = new Map();
  // The dock shows its first views while it is being made, before `dock` is assigned.
  let dock = null;
  let selectStamp = 0;
  dock = createDock({
    label: 'Views of the hand',
    views: [
      { id: 'tree', title: 'Decision Tree', area: 'left', create: () => treePanel.el },
      { id: 'range', title: 'Range View', area: 'right', create: () => rangePanel.el },
      ...panels.map((panel) => ({
        id: panel.id, title: panel.title, area: 'bottom', padded: true,
        create() {
          const made = panel.create(ctx);
          shown.set(panel.id, { made, version: -1, stamp: -1 });
          return made.el;
        },
        onShow: () => refreshPanel(panel.id, 'result'),
      })),
    ],
  });

  function refreshPanel(id, reason) {
    const entry = shown.get(id);
    if (!entry || (dock && !dock.isShown(id))) return undefined;
    const stale = entry.version !== hand.version;
    if (reason === 'hand' && !stale) return entry.made.update?.('hand');
    if (!stale && entry.stamp === selectStamp && reason !== 'result') return undefined;
    entry.made.update?.(stale ? 'result' : 'select');
    entry.version = hand.version;
    entry.stamp = selectStamp;
    return undefined;
  }

  function drawHead() {
    title.textContent = hand.name;
    const deals = dealsOf(hand.result);
    const state = [];
    if (hand.viewer) state.push('viewing (read-only)');
    if (hand.engine === 'monte_carlo' && hand.result) state.push(`${plain(deals / 1e6, 2)} mio. samples`);
    if (hand.engine === 'enumerated' && hand.result) state.push(`${hand.result.iterations} iterations${hand.result.cancelled ? ' (stopped)' : ''}`);
    if (hand.ci != null) state.push(`CI ${plain(hand.ci, 2)}`);
    if (hand.file) state.push(hand.file.path);
    else state.push('not saved');
    summary.textContent = [handSummary(hand), ...state].join(' · ');
    clear(notes);
    for (const note of hand.notes || []) notes.append(h('p', { class: 'note' }, note));
    if (hand.loadError) notes.append(h('p', { class: 'note warn' }, `The results of this hand could not be read again: ${hand.loadError}`));

    clear(buttons);
    const ctxNow = { tab, hand };
    for (const id of ['hand.run', 'file.save', 'file.saveAs', 'hand.startNew']) {
      const command = getCommand(id);
      if (!command) continue;
      buttons.append(h('button', { type: 'button', class: id === 'hand.run' ? 'primary' : '', disabled: !isEnabled(command, ctxNow), title: command.keys || null, onclick: () => runCommand(id) }, command.title));
    }
    if (hasPostflop(hand)) {
      const cards = parseCards(hand.board);
      buttons.append(h('button', { type: 'button', class: 'board-button', onclick: () => chooseBoard(hand).catch((e) => bus.emit('error', e.message)), title: 'Choose the board that decisions after the flop are shown on' },
        'Board: ', cards.length ? boardEl(cards) : '?'));
    }
  }

  function drawRun() {
    const run = hand.run;
    progress.hidden = !run;
    if (!run) return;
    const fraction = run.fraction == null ? null : Math.max(0, Math.min(1, run.fraction));
    const bar = h('div', { class: 'progress' + (fraction == null ? ' indeterminate' : ''), role: 'progressbar', 'aria-label': 'Progress of the calculation', 'aria-valuemin': 0, 'aria-valuemax': 100, 'aria-valuenow': fraction == null ? null : Math.round(fraction * 100) }, h('span'));
    bar.firstChild.style.width = `${(fraction ?? 0) * 100}%`;
    const facts = [];
    if (fraction != null) facts.push(`${Math.round(fraction * 100)}%`);
    if (run.ci != null) facts.push(`CI ${plain(run.ci, 2)}${run.targetCi != null ? ` (target ${plain(run.targetCi, 2)})` : ''}`);
    if (run.elapsedMs != null) facts.push(`${duration(run.elapsedMs)} elapsed`);
    if (run.timeLeftMs != null) facts.push(`${duration(run.timeLeftMs)} left`);
    if (run.eta) facts.push(`ETA ${run.eta}`);
    clear(progress).append(
      h('div', { class: 'run-line' }, h('strong', null, run.quiet ? 'Working' : run.state === 'cancelling' ? 'Stopping' : 'Calculating'), h('span', { class: 'run-status', role: 'status' }, run.status || ''),
        run.quiet ? null : h('button', { type: 'button', disabled: run.state === 'cancelling', onclick: () => cancelRun(hand), title: 'Stop; what has been sampled is kept' }, 'Cancel')),
      bar, h('div', { class: 'run-facts' }, facts.join(' · ')));
  }

  /** HRC's status line: the selected range as text, and what is to be said about the selected node. */
  function drawSelection() {
    if (activeTab()?.id !== tab.id) return;
    const { decision, entry, action } = ctx.selected();
    if (!decision || !entry) {
      bus.emit('selection', '');
      return;
    }
    const info = describeEntry(entry, hand.args.big_blind);
    const street = decision.street ?? 0;
    const chosen = decision.actions[action];
    const range = street > 0 ? `${pct(chosen.frequency ?? 0)} on ${STREETS[street].toUpperCase()}` : (chosen.range_text || '').trim() || `${pct(chosen.frequency ?? 0)}${chosen.range ? `, ${chosen.range}` : ''}`;
    const remarks = [];
    if (decision.reached === false) remarks.push('Line not reached');
    const lock = frequencyLockText(decision, action);
    if (lock) remarks.push(lock);
    else if (chosen.locked) remarks.push('locked');
    const need = street > 0 ? street + 2 : 0;
    const have = parseCards(hand.board).length;
    if (need > have) remarks.push(`Specify ${have < 3 ? 'flop cards' : have === 3 ? 'turn card' : 'river card'} (Board)`);
    if (entry.cut) remarks.push('the viewer save ends below this action');
    if (hand.engine === 'monte_carlo' && !hand.viewer && decision.visits === 0 && dealsOf(hand.result) > 0) remarks.push('no sample has reached this decision');
    bus.emit('selection', `${seatsOf(hand)[decision.player]} ${info.word}${info.amountBb != null ? ` ${plain(info.amountBb, 2)}` : ''}: ${range}${remarks.length ? `  ·  ${remarks.join('  ·  ')}` : ''}`);
  }

  function onResult() {
    drawSelection();
    drawHead();
    treePanel.update('result');
    rangePanel.update('result');
    for (const id of shown.keys()) refreshPanel(id, 'result');
  }

  let seen = hand.version;
  const off = [
    bus.on('hand', (changed) => {
      if (changed !== hand) return;
      if (hand.version !== seen) {
        seen = hand.version;
        onResult();
      } else {
        drawHead();
        for (const id of shown.keys()) refreshPanel(id, 'hand');
      }
      drawRun();
    }),
    bus.on('select', (changed) => {
      if (changed !== hand) return;
      selectStamp += 1;
      drawSelection();
      drawHead();
      treePanel.update('select');
      rangePanel.update('select');
      for (const id of shown.keys()) refreshPanel(id, 'select');
    }),
    bus.on('run', (changed) => { if (changed === hand) drawRun(); }),
  ];

  const el = h('div', { class: 'hand-editor' },
    h('div', { class: 'hand-head panel' }, h('div', { class: 'hand-head-text' }, title, summary, notes), buttons),
    progress,
    dock.el);
  onResult();
  drawRun();

  return {
    el,
    onShow() {
      if (hand.version !== seen) {
        seen = hand.version;
        onResult();
      }
      drawSelection();
    },
    canClose: () => confirmClose(hand),
    dispose() {
      off.forEach((fn) => fn());
      dock.dispose();
      treePanel.dispose?.();
      rangePanel.dispose?.();
      for (const { made } of shown.values()) made.dispose?.();
      disposeHand(hand);
    },
  };
}

export function registerHandEditor() {
  registerHandDock();
  registerCorePanels(registerHandPanel);
  registerGraphs(registerHandPanel);
  registerHistoryPanel(registerHandPanel);
  registerView('hand', {
    title: (params) => hands.get(params.handId)?.name || 'Hand',
    create: createEditor,
    // A hand whose tab was never shown (restored with the session, opened in the background) has no editor to ask.
    canClose: (tab) => { const hand = hands.get(tab.params.handId); return hand ? confirmClose(hand) : true; },
    dispose: (tab) => { const hand = hands.get(tab.params.handId); if (hand) disposeHand(hand); },
  });
  registerCommand({
    id: 'hand.board', title: 'Choose Board...', menu: 'Hand', group: 4, order: 10, enabled: (c) => !!c.hand && hasPostflop(c.hand),
    description: 'The board that decisions after the flop are shown on', run: ({ hand }) => chooseBoard(hand),
  });
  registerCommand({
    id: 'hand.root', title: 'Go to First Decision', menu: 'Hand', group: 4, order: 20, enabled: (c) => !!c.hand?.result,
    run: ({ hand }) => selectNode(hand, handTree(hand).first?.path ?? '[]', 0),
  });
  registerCommand({
    id: 'hand.showFile', title: 'Show File Location', menu: 'Hand', group: 5, order: 10, enabled: (c) => !!c.hand,
    async run({ hand }) {
      const info = await fs.info();
      bus.emit('status', hand.file ? hand.file.path : hand.work ? `Not saved yet; working copy: ${hand.work}` : `Not saved; unsaved Monte Carlo hands are kept in ${info.work}`);
    },
  });
}
