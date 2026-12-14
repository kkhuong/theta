// Viewer mode: a hand opened read-only ("View Hand"), usually a viewer save
// (.hrcv), which holds the strategies of its first street and the tree one
// street further.
//
//   viewerHasStrategies(decision)      whether the file has a strategy for the decision
//   loadViewerCombos(hand, decision)   the per-combo strategies of a decision after the flop
//                                      (the first street of a postflop calculation's viewer save)
//   Hand > Viewer Mode...              what is and is not available on the viewed hand

import { run as callOp, splitPath } from '../api.js';
import { getCommand, isEnabled, registerCommand, runCommand } from '../commands.js';
import { h } from '../dom.js';
import { classOfCombo } from '../hand.js';
import { loadHand } from '../files.js';
import { parseCards } from '../widgets/cards.js';
import { openModal } from '../widgets/modal.js';
import { nodeArg } from './hm-common.js';

export const isViewerSave = (hand) => !!hand.viewer && splitPath(hand.file?.path || '').ext === 'hrcv';

/** A viewer save lists the decisions one street past its first without their strategies. */
export const viewerHasStrategies = (decision) => (decision.actions || []).some((a) => a.frequency != null);

/**
 * Per-combo strategies of a decision after the flop of a viewer save, read through HRC's
 * "Export to JSON" of that one decision (the range export does not read viewer saves):
 * [{ hand, cls, reach, strategy: [per action], ev: [per action] }].
 */
export async function loadViewerCombos(hand, decision) {
  const args = { path: hand.file.path, scope: 'selected', nodes: [nodeArg(decision.path)] };
  const own = hand.args.subtree?.board || '';
  if (hand.board && parseCards(hand.board).length > parseCards(own).length) args.board = hand.board;
  else if (!own && hand.board) args.board = hand.board;
  const exported = await callOp('json_export', args);
  const text = exported.files?.['nodes/0.json'];
  if (!text) throw new Error('The viewer save has no strategies for this decision.');
  const node = JSON.parse(text);
  const combos = Object.entries(node.hands || {}).filter(([name]) => name.length === 4);
  if (!combos.length) throw new Error('The viewer save holds the tree here, but not the strategies. Load the complete save (.hrcz) to see this decision.');
  return combos.map(([name, v]) => ({ hand: name, cls: classOfCombo(name), reach: v.weight, strategy: v.played, ev: v.evs }));
}

const AVAILABLE = [
  ['Decision tree, strategy table, range grid with its EV modes, lock markers, display units, Players, Table, Hand Settings', 'for the first street of the file; the tree is shown one street further'],
  ['Per-combo strategies after the flop', 'for the first street of a postflop calculation\'s viewer save'],
  ['Node Details > Bunching', 'hand.nodeDetails'],
  ['Create Postflop Calculation', 'hand.createPostflop'],
  ['Export Strategies (JSON archive or text)', 'hand.exportStrategies'],
  ['Export Range (HTML / CSV)', 'hand.exportRange'],
  ['Export Selected Node to Pio', 'hand.pioExport'],
  ['Show Bubble Factors', 'hand.bubbleFactors'],
  ['Start New Calculation, Duplicate, Save As (viewer save or hand config)', null],
];
const UNAVAILABLE = [
  ['Run Nash Calculation, Solve Selected Branch, Add or Replace Action', 'a viewed hand is read-only'],
  ['Node Details > Line EV Sampling, Generate Self-Play Histories', 'they play hands through the whole tree'],
  ['Change Postflop Abstraction, Add Postflop Strategy Data', 'they change the hand'],
  ['Strategies beyond the first street', 'a viewer save does not hold them'],
];

function viewerInfo(hand) {
  const complete = !isViewerSave(hand);
  const ctx = { hand };
  const row = ([what, about]) => {
    const command = about && getCommand(about);
    return h('tr', null, h('th', { scope: 'row' }, what), h('td', null, command
      ? h('button', { type: 'button', class: 'small', disabled: !isEnabled(command, ctx), onclick: () => { modal.close(null); runCommand(command.id); } }, 'Open')
      : about || ''));
  };
  const body = h('div', null,
    h('p', { class: 'hint' }, complete
      ? 'This is a complete save opened for viewing: everything is shown, nothing can be changed. Load it to calculate further.'
      : 'This is a viewer save: small, read-only, with the strategies of its first street and the tree one street further.'),
    h('div', { class: 'table-wrap' }, h('table', { class: 'data hm-wrap' }, h('caption', null, 'Available'), h('tbody', null, AVAILABLE.map(row)))),
    h('div', { class: 'table-wrap' }, h('table', { class: 'data hm-wrap' }, h('caption', null, complete ? 'Not available while viewing' : 'Not available on a viewer save'),
      h('tbody', null, UNAVAILABLE.slice(0, complete ? 1 : UNAVAILABLE.length).map(row)))));
  const buttons = [{ label: 'Close', primary: !complete, value: null }];
  if (complete) buttons.push({ label: 'Load for calculation', primary: true, onClick: async () => { await loadHand(hand.file.path); } });
  const modal = openModal({ title: `Viewer Mode: ${hand.name}`, body, width: 720, buttons });
  return modal.result;
}

export function registerViewer() {
  registerCommand({
    id: 'hand.viewerInfo', title: 'Viewer Mode...', menu: 'Hand', group: 5, order: 20,
    description: 'What is and is not available on a hand opened for viewing',
    enabled: (c) => !!c.hand?.viewer, run: ({ hand }) => viewerInfo(hand),
  });
}
