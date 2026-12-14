// Work on one branch of a solved Monte Carlo hand:
//   Solve Selected Branch   HRC's "Selected Subtree" sampling (`solve_branch` of load)
//   Add or Replace Action   HRC's wizard of that name (`add_branch` of load): an action for the
//                           selected decision, with a tree below it built by rules of its own

import { h, field, plain, showError } from '../dom.js';
import { handTree, seatsOf } from '../hand.js';
import { dealsOf } from '../jobs.js';
import { prefs, selectNode, setStatus, updateHand } from '../state.js';
import { openModal } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';
import { ensureStyles, entryText, isComplete, lineText, nodeArg, registerHandCommand, runHandLive, selectionOf, streetOf, warningText, confirmBranch } from './hm-common.js';
import { createBettingPage } from './wizard-betting.js';

const select = (options, attrs = {}) => h('select', attrs, options.map(([value, label]) => h('option', { value }, label)));
const number = (attrs) => h('input', { type: 'number', ...attrs });

// ---- Solve Selected Branch ----

export async function solveBranchDialog(hand) {
  const sel = selectionOf(hand);
  if (!sel) throw new Error('Select a decision in the tree first.');
  const { decision, tree } = sel;
  const parent = tree.parentOf(decision.path);
  const parentDecision = parent && tree.byPath.get(parent.path);
  const problem = !parent ? 'This is the first decision: run the whole tree instead (Run Nash Calculation).'
    : (parentDecision.street ?? 0) > 0 ? 'Sampling a selected subtree is available for a decision that follows a decision before the flop, as in HRC.'
      : hand.args.subtree ? 'Sampling a selected subtree is not available in a postflop calculation.' : null;
  const samples = number({ min: 0.001, step: 'any', value: prefs.get('samples') });
  const reset = select([['none', 'Keep everything: add samples'], ['sums', 'Reset Strategies: forget the average strategies, keep the EVs'], ['all', 'Reset Regret: full reset']]);
  const sampling = select([['pruned', 'HRC 4.0 (default): pruned sampling'], ['explore', 'Exploring sampling'], ['plain', 'Plain sampling']]);
  const threads = number({ min: 0, step: 1, value: prefs.get('threads') });
  const body = h('div', null,
    h('p', { class: 'hint' }, `Decision: ${lineText(hand, decision.path)} · ${seatsOf(hand)[decision.player]} to act · ${streetOf(decision)}${decision.visits != null ? ` · reached by ${plain(decision.visits, 0)} samples` : ''}`),
    problem ? h('p', { class: 'note warn' }, problem)
      : h('p', { class: 'hint' }, 'Only deals that reach this decision are sampled, every player holding the range that gets there, and the tree is updated from this decision down. The hand\'s sampled EVs stay those of the last run over the whole tree.'),
    h('div', { class: 'field-row two' }, field('Samples (mio.) below the decision', samples), field('Before sampling, from the decision down', reset)),
    h('div', { class: 'field-row two' }, field('CFR algorithm', sampling), field('Worker threads', threads, '0 uses every core.')));
  const options = await openModal({
    title: 'Solve Selected Branch', body, width: 640,
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Run', primary: true,
      onClick(modal) {
        if (problem) { modal.showError(problem); return false; }
        const mio = Number(samples.value);
        const workers = Number(threads.value);
        if (!Number.isFinite(mio) || mio <= 0) { modal.showError('Samples: enter a number above 0.'); return false; }
        if (!Number.isInteger(workers) || workers < 0) { modal.showError('Worker threads: enter a whole number, 0 for every core.'); return false; }
        return { deals: Math.max(1, Math.round(mio * 1e6)), reset: reset.value, sampling: sampling.value, threads: workers };
      },
    }],
  }).result;
  if (!options) return;
  if (!(await confirmBranch(hand, nodeArg(decision.path)))) return;
  const result = await runHandLive(hand, {
    iterations: 0, threads: options.threads, sampling: options.sampling,
    solve_branch: { node: nodeArg(decision.path), iterations: options.deals, reset: options.reset },
  }, 'Sampling the selected subtree...');
  updateHand(hand, { result, dirty: true });
  setStatus(`${hand.name}: selected subtree ${result.cancelled ? 'stopped' : 'sampled'}`);
}

// ---- Add or Replace Action ----

export async function addBranchDialog(hand, schema) {
  ensureStyles();
  const sel = selectionOf(hand);
  if (!sel) throw new Error('Select a decision in the tree first.');
  const { decision, tree } = sel;
  const seats = seatsOf(hand);
  const state = tree.stateOf(decision.path);
  const bb = hand.args.big_blind || 1;
  const me = decision.player;
  const top = Math.max(...state.bets);
  const facing = top > state.bets[me];
  const allIn = state.bets[me] + state.stacks[me];

  const existing = decision.actions.map((a, i) => ({ token: a.action.split(',')[0].trim(), text: entryText(hand, tree.entryOf(decision.path, i)) }));
  const type = select([['F', 'Fold'], ['X', 'Check'], ['C', 'Call'], ['R', (decision.street ?? 0) > 0 && !facing ? 'Bet' : 'Raise']], { 'aria-label': 'Action Type' });
  type.value = 'R';
  for (const option of type.options) {
    if (option.value === 'X') option.disabled = facing;
    if (option.value === 'C') option.disabled = !facing;
  }
  const chips = number({ min: 0, step: 'any', value: '' });
  const inBb = h('span', { class: 'hint' });
  const status = h('p', { class: 'note' });
  const token = () => (type.value === 'R' ? `R${Number(chips.value)}` : type.value);
  const sync = () => {
    chips.disabled = type.value !== 'R';
    const amount = Number(chips.value);
    inBb.textContent = type.value === 'R' && chips.value !== '' && Number.isFinite(amount) ? `= ${plain(amount / bb, 2)} BB in total on this street (all-in is ${plain(allIn, 2)} chips, ${plain(allIn / bb, 2)} BB)` : `All-in is ${plain(allIn, 2)} chips (${plain(allIn / bb, 2)} BB).`;
    const same = existing.find((e) => e.token === token() || (type.value !== 'R' && e.token[0] === type.value));
    status.textContent = same ? `Selected an existing branch (${same.text}). It is replaced with everything below it.` : 'The action is added to the decision; configure the branch following it below.';
  };
  // HRC's "Sizing": a size in its sizing syntax instead of the chips. It is turned into chips here,
  // for the table as it is at this decision.
  const sizing = h('input', { type: 'text', spellcheck: false, autocomplete: 'off', placeholder: '2.5bb, 3.0x, 75%, all-in', 'data-no-submit': '' });
  const fromSizing = () => {
    const text = sizing.value.trim().toLowerCase();
    if (!text) return;
    const n = parseFloat(text);
    const call = top - state.bets[me];
    let total = null;
    if (/^all-?in$/.test(text)) total = allIn;
    else if (/^[\d.]+\s*bb$/.test(text)) total = n * bb;
    else if (/^[\d.]+\s*x$/.test(text)) total = n * (top > 0 ? top : bb);
    else if (/^[\d.]+\s*%$/.test(text)) total = top + (n / 100) * (state.pot + call);
    else if (/^[\d.]+$/.test(text)) total = n;
    if (total == null || !Number.isFinite(total)) {
      inBb.textContent = 'Sizing: a size in big blinds (2.5bb), a multiple of the bet to raise (3.0x), a share of the pot (75%), all-in, or chips.';
      return;
    }
    chips.value = String(Math.min(allIn, Math.round(total)));
    sync();
  };
  sizing.addEventListener('input', fromSizing);
  type.addEventListener('change', () => { sizing.disabled = type.value !== 'R'; sync(); });
  chips.addEventListener('input', () => { sizing.value = ''; sync(); });

  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const model = { name: hand.name, args: { ...structuredClone(hand.args), engine: 'monte_carlo' } };
  delete model.args.subtree;
  const betting = createBettingPage({ model, schema, setBusy: () => {}, showError: (message) => showError(error, message) });
  betting.show(model);
  betting.el.hidden = false;
  betting.el.classList.add('hm-embedded-betting');
  const after = number({ min: 0, step: 'any', value: 0 });
  sync();

  const body = h('div', { class: 'hm-add-branch' },
    h('p', { class: 'hint' }, `Decision: ${lineText(hand, decision.path)} · ${seats[me]} to act · ${streetOf(decision)}. Its actions now: ${existing.map((e) => e.text.replace(`${seats[me]} `, '')).join(', ')}.`),
    h('div', { class: 'field-row four' }, field('Player', h('input', { type: 'text', value: seats[me], disabled: true })), field('Action Type', type),
      field('Sizing', sizing, 'HRC\'s sizing syntax; fills the chips.'),
      field('Chips (total raised to on this street)', chips, 'A raise is moved into the legal range.')),
    inBb, status,
    h('h3', null, 'Branch Setup'),
    h('p', { class: 'hint' }, 'The rules by which the tree below the action is built; they start as the hand\'s own. The decision itself starts learning anew (its locks are dropped), the new nodes are empty, and the rest of the tree keeps what it has learned. An action that ends the hand cannot be added.'),
    betting.el,
    field('Samples (mio.) over the whole tree afterwards', after, '0: only build the branch.'),
    error);

  const request = await openModal({
    title: 'Add or Replace Action', body, width: 1040, className: 'hm-wide',
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Create branch', primary: true,
      onClick(modal) {
        showError(error, '');
        const add = { node: nodeArg(decision.path), action: type.value };
        if (type.value === 'R') {
          const amount = Number(chips.value);
          if (chips.value.trim() === '' || !Number.isFinite(amount) || amount <= 0) { modal.showError('Enter a valid raise size: the total in chips.'); return false; }
          add.action = `R${amount}`;
        }
        const args = {};
        try {
          betting.leave({ args });
        } catch (e) {
          modal.showError(e.message);
          return false;
        }
        add.tree = args.tree || { type: 'push_fold' };
        if (args.postflop) add.postflop = args.postflop;
        if (args.max_active != null) add.max_active = args.max_active;
        if (args.check_nodes) add.check_nodes = args.check_nodes;
        const mio = Number(after.value);
        if (!Number.isFinite(mio) || mio < 0) { modal.showError('Samples: enter a number, 0 for none.'); return false; }
        if (mio > 0) add.iterations = Math.round(mio * 1e6);
        return add;
      },
    }],
  }).result;
  if (!request) return;
  const before = dealsOf(hand.result);
  const result = await runHandLive(hand, { add_branch: request }, `Creating branch for ${seats[me]}...`);
  updateHand(hand, { result, dirty: true });
  // The decision is selected again with the new action, if the tree still has it.
  const now = handTree(hand).byPath.get(decision.path);
  if (now) {
    const index = now.actions.findIndex((a) => a.action.split(',')[0].trim()[0] === request.action[0] && (request.action[0] !== 'R' || !existing.some((e) => e.token === a.action.split(',')[0].trim())));
    selectNode(hand, decision.path, Math.max(0, index));
  }
  setStatus(`${hand.name}: branch created${dealsOf(result) > before ? ', sampled further' : ''}`);
  toast('Branch created. The decision starts learning anew: run the calculation to solve it.');
}

export function registerHandBranch(operations) {
  const schema = operations.find((op) => op.name === 'nash')?.input_schema;
  const ready = (c) => isComplete(c.hand) && !c.hand.run;
  registerHandCommand({
    id: 'hand.solveBranch', title: 'Solve Selected Branch...', group: 8, order: 20,
    description: 'Sample only deals that reach the selected decision and update the tree from there down',
    enabled: (c) => ready(c) && dealsOf(c.hand.result) > 0,
    run: ({ hand }) => solveBranchDialog(hand),
  }, { group: 4, order: 20 });
  registerHandCommand({
    id: 'hand.addBranch', title: 'Add or Replace Action...', group: 8, order: 30, keys: 'Alt+Shift+A',
    description: 'Give the selected decision one more action, or replace one, with a newly built tree below it',
    enabled: ready,
    run: ({ hand }) => addBranchDialog(hand, schema),
  }, { group: 4, order: 30 });
}
