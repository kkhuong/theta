// What the Hand menu does to the postflop part of a Monte Carlo hand:
//   Create Postflop Calculation  the wizard behind `subtree_from`: node, board, rounding of the
//                                range weights, betting and abstractions, then the ranges each
//                                player starts with (shown, editable) and the new hand
//   Change Postflop Abstraction  `change_abstraction`
//   Add Postflop Strategy Data   `add_postflop_data`

import { run as callOp } from '../api.js';
import { h, bytes, clear, debounce, field, plain, showError } from '../dom.js';
import { createFromWizard, nameProblem } from '../files.js';
import { parseRange, seatsOf, STREETS } from '../hand.js';
import { serverStatus } from '../memory.js';
import { hands, setStatus } from '../state.js';
import { parseCards } from '../widgets/cards.js';
import { confirmDialog, messageDialog, openModal } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';
import { createRangeWarnings } from '../widgets/rangewarn.js';
import { closeTab, openTab, registerView } from '../workspace.js';
import { boardField, ensureStyles, isComplete, isSolved, lineText, nodeArg, registerHandCommand, reloadHand, runHandJob, selectionOf, sourceOf } from './hm-common.js';
import { runHand } from './run-dialog.js';
import { hasPostflop } from './hand-editor.js';
import { handPath, isMcLive, mcSave } from '../mclive.js';
import { createBettingPage } from './wizard-betting.js';

const select = (options, attrs = {}) => h('select', attrs, options.map(([value, label]) => h('option', { value }, label)));

const NOT_ELIGIBLE = [
  'The selected action needs to result in a postflop pot if all remaining players fold.',
  'For preflop nodes: select the last call or check preflop. Players who are still to act preflop will be folded.',
  'For postflop nodes: select any postflop action. The new calculation starts at the beginning of that action\'s street.',
  'The preflop ranges of all players will be used in the new calculation for card bunching purposes.',
];

/**
 * The decision after the flop that a selected action stands for: the action's own decision if it
 * is after the flop; for a preflop action the first postflop decision reached when every player
 * still to act checks or folds. null when the hand ends before a flop is dealt with a decision.
 */
export function postflopTarget(sel) {
  const { decision, entry, tree } = sel;
  if ((decision.street ?? 0) > 0) return decision;
  let at = entry;
  for (let guard = 0; at && guard < 24; guard++) {
    if (!at.next) return null;
    if ((at.next.street ?? 0) > 0) return at.next;
    const actions = at.next.actions.map((a) => a.action.split(',')[0].trim()[0]);
    const index = actions.includes('X') ? actions.indexOf('X') : actions.indexOf('F');
    if (index < 0) return null;
    at = tree.entryOf(at.childPath, index);
  }
  return null;
}

const KINDS = {
  strict: 'Strict [HQ+]', balanced: 'Balanced [HQ]', relaxed: 'Relaxed [MQ]', ir: 'IR 16k [LQ][no EV]', perfect: 'Perfect (every combo by itself)',
};
const KIND_NOTES = [
  ['Strict [HQ+]', 'Maintains hands exactly as they are, leveraging suit isomorphisms for simplification without losing accuracy.'],
  ['Balanced [HQ]', 'Flop: ignores single blockers to backdoor flush draws. Turn: merges missed flop backdoor-flush-draw blocker suits. River: discounts blockers of backdoor flush draws that did not come in.'],
  ['Relaxed [MQ]', 'As Balanced, and also: flop, no difference between the suits of backdoor flush draws; turn, only the suits that still matter are tracked; river, one-card flush draw blockers are discounted and rivers that completed no flush are merged.'],
  ['IR 16k [LQ][no EV]', 'HRC\'s precomputed imperfect-recall abstraction with 16384 buckets, for the turn and river of a calculation that starts on the flop. Needs HRC\'s abstraction files; no EVs per hand.'],
];
const DEFAULT_KINDS = { 1: ['strict', 'balanced', 'ir'], 2: ['strict', 'strict', 'balanced'], 3: ['strict', 'strict', 'strict'] };

const comboCount = (text) => {
  const parsed = parseRange(text);
  return { combos: parsed.combos.filter((c) => c.weight > 0).length, classes: parsed.classes.filter((w) => w > 0).length };
};

function createPostflopWizard(tab, schema) {
  ensureStyles();
  const parent = hands.get(tab.params.fromHand);
  if (!parent) return { el: h('div', { class: 'panel placeholder' }, h('p', null, 'The hand this postflop calculation was to start from is no longer open.')) };
  const { node, street } = tab.params;
  const needed = street + 2;
  const seats = seatsOf(parent);
  const parentBoard = parent.args.subtree?.board || '';
  const fixed = parseCards(parentBoard).slice(0, needed).join('');
  const known = parseCards(parent.board || parentBoard).slice(0, needed).join('');

  // ---- page 1: board and rounding ----
  const board = boardField({ value: known, fixed, min: needed, max: needed });
  const round = select([1, 2, 3, 4, 5].map((n) => [String(n), `${n} Digits`]));
  round.value = '2';
  const name = h('input', { type: 'text', spellcheck: false, value: tab.params.name });
  const pageBoard = h('div', { class: 'panel' },
    h('h2', null, 'Board Selection'),
    h('p', { class: 'hint' }, `The new calculation starts on the ${STREETS[street].toLowerCase()} after: ${tab.params.line}. Select a ${STREETS[street].toLowerCase()} board with exactly ${needed} cards and configure the settings for the new calculation.`),
    field('Name of the new hand', name),
    h('div', { class: 'field' }, h('label', { for: board.input.id }, `Board (${needed} cards)`), board.el,
      h('p', { class: 'hint' }, fixed ? `The first ${fixed.length / 2} cards are those of the calculation this one starts from.` : 'Type the cards (Ts5h2c) or pick them. Ranks: A K Q J T 9-2; suits: s h d c.')),
    field('Round Range Weights', round, 'Ranges for reaching the selected board are copied over from the calculation. Weights are rounded to this many digits to clean out low weight combos; 2 to 3 are recommended. A combo with weight 0.01234 becomes 0.01 with 2 digits, 0.012 with 3, and is dropped with 1.'));

  // ---- page 2: betting and abstractions ----
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const busy = h('span', { class: 'status', role: 'status' });
  const base = structuredClone(parent.args);
  delete base.subtree;
  const model = { name: tab.params.name, args: { ...base, engine: 'monte_carlo' } };
  if (!model.args.postflop || model.args.postflop.type === 'off') model.args.postflop = { type: 'basic' };
  const betting = createBettingPage({ model, schema, setBusy: (text) => { busy.textContent = text || ''; }, showError: (message) => showError(error, message) });
  betting.show(model);
  betting.el.hidden = false;
  betting.el.classList.add('hm-embedded-betting');
  const kinds = [1, 2, 3].map((s) => {
    const options = Object.entries(KINDS).filter(([kind]) => kind !== 'ir' || (street === 1 && s > 1));
    const control = select(options, { 'aria-label': `${STREETS[s]} abstraction` });
    control.value = DEFAULT_KINDS[street][s - 1];
    return control;
  });
  const pageSetup = h('div', { hidden: true },
    h('div', { class: 'panel' }, h('h2', null, 'Postflop Hand Setup'),
      h('p', { class: 'hint' }, 'The betting after the flop of the new calculation. The actions before its street are fixed, so of the preflop settings only a tree script matters (it decides the postflop betting as well).')),
    betting.el,
    h('div', { class: 'panel' }, h('h2', null, 'Postflop Abstraction Details'),
      h('div', { class: 'field-row' }, [1, 2, 3].map((s) => { const f = field(STREETS[s], kinds[s - 1]); f.hidden = s < street; return f; })),
      h('dl', { class: 'hm-kinds' }, KIND_NOTES.flatMap(([term, text]) => [h('dt', null, term), h('dd', null, text)]))));

  // ---- page 3: ranges ----
  const rangeBox = h('div', { class: 'hm-ranges' });
  const startText = h('p', { class: 'hint' });
  const pageRanges = h('div', { class: 'panel', hidden: true }, h('h2', null, 'Ranges'),
    h('p', { class: 'hint' }, 'The range with which each player reaches the decision on this board in the calculation it starts from, with the weights rounded. Players who folded keep the range they folded (their cards are dealt too). The ranges can be edited before the calculation is created: combos with optional weights ("AsKs, AhKh:0.5"), hand classes ("TT+, AKs:0.5"), or both; empty means any two cards.'),
    startText, rangeBox);
  let derived = null;
  let areas = [];

  function settings() {
    const args = structuredClone(model.args);
    betting.leave({ args });
    args.engine = 'monte_carlo';
    args.abstraction = kinds.map((k, i) => (i + 1 < street ? 'strict' : k.value)).join(',');
    if (!args.tree) args.tree = { type: 'push_fold' };
    if (!args.postflop && args.tree.type !== 'script') throw new Error('Choose a postflop betting (Simple or Advanced): a postflop calculation with the betting off has no decisions.');
    return args;
  }

  function checkBoard() {
    const cards = parseCards(board.get());
    if (cards.length !== needed || new Set(cards).size !== needed) throw new Error(`Specify a ${STREETS[street].toLowerCase()} board with exactly ${needed} different cards.`);
    return cards.join('');
  }

  async function derive() {
    const cards = checkBoard();
    const args = settings();
    busy.textContent = 'Copying the ranges that reach this board...';
    try {
      const request = {
        path: await handPath(parent), node, board: cards, round: Number(round.value), iterations: 0,
        tree: args.tree, postflop: args.postflop || { type: 'off' }, abstraction: args.abstraction, check_nodes: args.check_nodes,
      };
      if (args.max_active != null) request.max_active = args.max_active;
      const result = await callOp('subtree_from', request);
      derived = { board: result.board, start: result.start, ranges: result.ranges, key: JSON.stringify([cards, round.value]) };
      drawRanges();
    } finally {
      busy.textContent = '';
    }
  }

  function drawRanges() {
    startText.textContent = `Board ${parseCards(derived.board).join(' ')} · actions before the ${STREETS[street].toLowerCase()}: ${derived.start || 'none'}`;
    areas = derived.ranges.map((range, seat) => {
      const area = h('textarea', { rows: 4, spellcheck: false, value: range || '' });
      const count = h('span', { class: 'hint' });
      const sync = () => {
        const c = comboCount(area.value);
        count.textContent = area.value.trim() === '' ? 'any two cards' : `${c.combos} combos${c.classes ? `, ${c.classes} hand classes` : ''}`;
      };
      // What the range parser would ignore in the hand classes of the text.
      const warnings = createRangeWarnings();
      let asked = 0;
      const check = debounce(async () => {
        const mine = ++asked;
        const text = area.value.trim();
        const result = text ? await callOp('range', { range: text }).catch(() => null) : null;
        if (mine === asked) warnings.show(result);
      }, 300);
      area.addEventListener('input', () => { sync(); check(); });
      sync();
      check();
      const reset = h('button', { type: 'button', class: 'small', onclick: () => { area.value = derived.ranges[seat] || ''; sync(); check(); } }, 'Reset');
      const f = field(seats[seat] ?? `Seat ${seat + 1}`, area);
      f.append(warnings.el, h('div', { class: 'tool-row' }, count, h('span', { class: 'spacer' }), reset));
      return { area, el: f };
    });
    clear(rangeBox).append(...areas.map((a) => a.el));
  }

  // ---- frame ----
  const pages = [
    { title: 'Board Selection', el: pageBoard, leave: () => { checkBoard(); if (nameProblem(name.value)) throw new Error(nameProblem(name.value)); } },
    { title: 'Postflop Hand Setup', el: pageSetup, leave: () => { settings(); } },
    { title: 'Ranges', el: pageRanges, async enter() { if (!derived || derived.key !== JSON.stringify([checkBoard(), round.value])) await derive(); } },
  ];
  let current = 0;
  const steps = h('ol', { class: 'wizard-steps' });
  const back = h('button', { type: 'button', onclick: () => go(current - 1) }, 'Back');
  const next = h('button', { type: 'button', class: 'primary', onclick: () => go(current + 1) }, 'Next');
  const finish = h('button', { type: 'button', onclick: () => done(false), title: 'Create the postflop calculation and open it' }, 'Finish');
  const finishRun = h('button', { type: 'button', class: 'primary', onclick: () => done(true) }, 'Finish and run...');
  const cancel = h('button', { type: 'button', onclick: () => closeTab(tab.id, { force: true }) }, 'Cancel');

  function draw() {
    clear(steps).append(...pages.map((page, i) => h('li', { class: i === current ? 'current' : '', 'aria-current': i === current ? 'step' : null },
      h('button', { type: 'button', class: 'link', onclick: () => go(i) }, `${i + 1}. ${page.title}`))));
    pages.forEach((page, i) => { page.el.hidden = i !== current; });
    back.disabled = current === 0;
    next.hidden = current === pages.length - 1;
    finishRun.hidden = finish.hidden = current !== pages.length - 1;
  }

  async function go(to) {
    if (to < 0 || to >= pages.length || to === current) return;
    showError(error, '');
    try {
      for (let i = current; i < to; i++) {
        await pages[i].leave?.();
        await pages[i + 1].enter?.();
      }
      current = to;
      draw();
      if (current === 1) betting.el.querySelectorAll('[role="tab"]')[1]?.click();
    } catch (e) {
      showError(error, e.message);
    }
  }

  async function done(andRun) {
    showError(error, '');
    for (const button of [finish, finishRun, back]) button.disabled = true;
    busy.textContent = `Creating postflop calculation from ${parent.name}...`;
    try {
      const args = settings();
      args.subtree = { board: derived.board, start: derived.start, ranges: areas.map((a) => a.area.value.trim()) };
      const hand = await createFromWizard({ name: name.value.trim(), engine: 'monte_carlo', args });
      setStatus(`${hand.name}: postflop calculation on ${derived.board} created`);
      await closeTab(tab.id, { force: true });
      if (andRun) runHand(hand).catch((e) => toast(e.message, 'error'));
    } catch (e) {
      // "This node is never reached. Check ranges for player .." comes from here.
      showError(error, e.message);
      for (const button of [finish, finishRun, back]) button.disabled = false;
    } finally {
      busy.textContent = '';
    }
  }

  draw();
  const el = h('div', { class: 'wizard hm-postflop-wizard' },
    h('div', { class: 'panel wizard-head' }, h('h1', null, 'Create Postflop Calculation'), h('p', { class: 'hand-summary' }, `From ${parent.name}`), steps),
    h('div', { class: 'wizard-page' }, pageBoard, pageSetup, pageRanges),
    h('div', { class: 'panel wizard-foot' }, error, h('div', { class: 'submit-row' }, back, next, finish, finishRun, h('span', { class: 'spacer' }), busy, cancel)));
  return { el };
}

export async function createPostflopCalculation(hand) {
  const sel = selectionOf(hand);
  const target = sel && postflopTarget(sel);
  if (!target) {
    await messageDialog(NOT_ELIGIBLE, { title: 'Postflop Creation' });
    return;
  }
  const line = lineText(hand, target.path);
  openTab({
    kind: 'postflop-wizard', id: `postflop:${Date.now()}`, persist: false,
    params: { fromHand: hand.id, node: nodeArg(target.path), street: target.street, line, name: `${hand.name} ${STREETS[target.street].toLowerCase()}`.slice(0, 100) },
  });
}

// ---- Change Postflop Abstraction ----

/** The working file of a hand the server keeps, brought up to date for an operation that works on the file. */
async function flushed(hand) {
  if (isMcLive(hand)) await mcSave(hand);
  return hand.work;
}

export async function changeAbstractionDialog(hand) {
  ensureStyles();
  const info = await callOp('change_abstraction', { path: await flushed(hand) });
  const names = ['flop', 'turn', 'river'];
  const controls = names.map((street, i) => {
    const control = select(info.available[street].map((b) => [String(b), `${b}${b === info.current[i].buckets ? ' (current)' : ''}`]), { 'aria-label': `${street} buckets` });
    control.value = String(info.current[i].buckets);
    return control;
  });
  const effect = h('div', { class: 'hm-export-out' });
  let pending = 0;
  async function check() {
    const mine = ++pending;
    const wanted = controls.map((c) => Number(c.value));
    if (wanted.every((b, i) => b === info.current[i].buckets)) {
      clear(effect).append(h('p', { class: 'hint' }, 'Nothing to do: choose another bucket count for a street.'));
      return null;
    }
    const report = await callOp('change_abstraction', { path: hand.work, abstraction: wanted.join(','), check: true });
    if (mine !== pending) return null;
    const before = names.reduce((sum, s) => sum + info.values[s], 0);
    const after = names.reduce((sum, s) => sum + report.values_after[s], 0);
    clear(effect).append(h('table', { class: 'data' },
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Street'), h('th', { scope: 'col', class: 'numeric' }, 'Buckets'), h('th', { scope: 'col', class: 'numeric' }, 'Decisions reset'), h('th', { scope: 'col', class: 'numeric' }, 'Stored numbers'), h('th', { scope: 'col', class: 'numeric' }, 'after'))),
      h('tbody', null, names.map((s, i) => h('tr', null, h('th', { scope: 'row' }, s[0].toUpperCase() + s.slice(1)),
        h('td', { class: 'numeric' }, report.changed[s] ? `${info.current[i].buckets} → ${report.new[i].buckets}` : String(info.current[i].buckets)),
        h('td', { class: 'numeric' }, plain(report.reset_nodes[s], 0)), h('td', { class: 'numeric' }, plain(info.values[s], 0)), h('td', { class: 'numeric' }, plain(report.values_after[s], 0)))))),
      h('p', { class: 'note warn' }, after <= before
        ? `This change will free up about ${plain((1 - after / before) * 100, 0)}% of the postflop node data.`
        : `This change will require about ${plain((after / before - 1) * 100, 0)}% more postflop node data.`,
      ' Changing an abstraction will fully reset any Postflop nodes for that street!'));
    return wanted;
  }
  controls.forEach((c) => c.addEventListener('change', () => check().catch((e) => modal.showError(e.message))));
  const body = h('div', null,
    h('p', { class: 'hint' }, 'Other bucket counts for the hands after the flop: more buckets tell more hands apart and need more memory and samples. The decisions of every street whose abstraction changes start from nothing again; the rest of the hand keeps what it learned.'),
    h('div', { class: 'field-row' }, names.map((s, i) => field(`${s[0].toUpperCase()}${s.slice(1)} buckets`, controls[i]))),
    effect);
  const modal = openModal({
    title: 'Manage Postflop Abstractions', body, width: 640,
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Apply abstraction changes', primary: true,
      async onClick() {
        const wanted = await check();
        if (!wanted) { modal.showError('Nothing to do.'); return false; }
        if (!(await confirmDialog('This will reset all node data for the changed streets. Do you wish to proceed?', { title: 'Apply abstraction changes', okLabel: 'Reset and apply' }))) return false;
        return wanted;
      },
    }],
  });
  check().catch(() => {});
  const wanted = await modal.result;
  if (!wanted) return;
  const abstraction = wanted.join(',');
  setStatus(`${hand.name}: changing the postflop abstraction...`);
  await callOp('change_abstraction', { path: await flushed(hand), abstraction, save: hand.work });
  hand.args = { ...hand.args, abstraction };
  await reloadHand(hand);
  setStatus(`${hand.name}: postflop abstraction is now ${abstraction}`);
  toast(`Postflop abstraction changed to ${abstraction}`);
}

// ---- Add Postflop Strategy Data ----

export async function addPostflopData(hand) {
  const report = await callOp('add_postflop_data', { path: await handPath(hand), check: true });
  if (!report.without_averages) {
    await messageDialog('This hand either doesn\'t have postflop nodes or it was already converted.', { title: 'Nothing to do' });
    return;
  }
  // HRC checks its memory before converting; here it is the server's machine that must hold the larger hand.
  const needed = (report.added_values || 0) * 8;
  const available = (await serverStatus())?.memory?.available;
  const short = available != null && needed > available;
  const go = await confirmDialog([
    `${plain(report.without_averages, 0)} of ${plain(report.postflop_decisions, 0)} decisions after the flop store an averaged strategy for the node only. Converting gives them averages per bucket, starting from the current strategies, for a better display of mixed strategies.`,
    `The hand grows by ${plain(report.added_values, 0)} stored numbers, at most ${bytes(needed)} of memory${available != null ? `; the server's machine has ${bytes(available)} available` : ''}.`,
    ...(short ? ['That is more than the memory available: the conversion may become very slow or fail.'] : []),
  ], { title: 'Add Postflop Strategy Data', okLabel: short ? 'Convert anyway' : 'Convert', danger: short });
  if (!go) return;
  setStatus(`Adding postflop strategy data ${hand.name}...`);
  await flushed(hand);
  await runHandJob(hand, 'add_postflop_data', { path: hand.work, save: hand.work }, 'Adding postflop strategy data...');
  await reloadHand(hand);
  setStatus(`${hand.name}: postflop strategy data added`);
  toast('Postflop strategy data added');
}

export function registerHandPostflop(operations) {
  const schema = operations.find((op) => op.name === 'nash')?.input_schema;
  registerView('postflop-wizard', { title: (params) => `Postflop: ${params.name || 'new calculation'}`, create: (tab) => createPostflopWizard(tab, schema) });
  const whole = (c) => isComplete(c.hand) && !c.hand.run && !c.hand.args.subtree && hasPostflop(c.hand);
  registerHandCommand({
    id: 'hand.createPostflop', title: 'Create Postflop Calculation...', group: 8, order: 10,
    description: 'A new calculation from a street after the flop on, on a board, with the ranges that reach it in this hand',
    enabled: (c) => isSolved(c.hand) && !c.hand.run,
    run: ({ hand }) => createPostflopCalculation(hand),
  }, { group: 4, order: 10 });
  registerHandCommand({
    id: 'hand.changeAbstraction', title: 'Change Postflop Abstraction...', group: 9, order: 10,
    description: 'Other bucket counts for flop, turn or river; the changed streets are reset',
    enabled: whole, run: ({ hand }) => changeAbstractionDialog(hand),
  });
  registerHandCommand({
    id: 'hand.addPostflopData', title: 'Add Postflop Strategy Data', group: 9, order: 20,
    description: 'Give the decisions after the flop averaged strategies per bucket, for a better display of mixed strategies',
    enabled: whole, run: ({ hand }) => addPostflopData(hand),
  });
}
