// theta app: work on one branch of a full-tree (Monte Carlo) hand, ported from Classic:
//   solveBranch(ctx)  HRC's "Selected Subtree": sample only deals that reach this decision and
//                     update the tree from it down          (live run { solve_branch }, after a
//                     live result { check_branch } that warns of rarely reached lines)
//   addBranch(ctx)    give this decision one more action, or replace one, with a tree below it
//                     built by its own rules                          (live run { add_branch })

import { live } from './api.js';
import { amountIn } from './typed.js';
import { h, field, num, select, text, toast, fmt } from './ui.js';
import { decisionOf, nodeRef, lineText, subtreeOf, workDialog, liveRun, ensureSession, STREET_NAMES } from './handkit.js';
import { checked, markUnread } from './refusals.js';
import { settings } from './settings.js';

const warningText = (w) => (typeof w === 'string' ? w : w?.text || w?.message || JSON.stringify(w));

// ---------- Solve selected branch ----------

export async function solveBranch(ctx) {
  const d = decisionOf(ctx);
  const isFirst = ctx.path === ctx.last.root;
  const problem = isFirst ? 'This is the first decision: solve the whole tree instead (Continue / Solve).'
    : subtreeOf(ctx) ? 'Sampling a selected subtree is not available in a postflop calculation.'
      : d.street > 1 ? 'A selected subtree starts at a decision that follows one before the flop, as in HRC.' : null;
  const samples = num(1, { min: 0.001, step: 'any', label: 'Samples (millions)' });
  const reset = select([['none', 'Keep everything: add samples'], ['sums', 'Reset strategies: forget the average strategies, keep the regrets'], ['all', 'Reset regrets: start this branch over']], 'none', null, { label: 'Before sampling' });
  const sampling = select([['pruned', 'Pruned sampling (HRC 4.0 default)'], ['explore', 'Exploring sampling'], ['plain', 'Plain sampling']], 'pruned', null, { label: 'Sampling' });
  const threads = num(settings.get('threads') || 0, { min: 0, step: 1, label: 'Threads' });
  return workDialog({
    title: 'Solve selected branch', width: 620,
    body: [h('p', { class: 'small muted' }, `${ctx.seats[d.node.player] || ''} to act at ${lineText(ctx)}, ${STREET_NAMES[d.street]}${d.node.visits != null ? `, reached by ${fmt.num(d.node.visits, 0)} samples` : ''}`),
      problem ? h('p', { class: 'small warn' }, problem) : h('p', { class: 'small muted' }, 'Only deals that reach this decision are sampled, every player holding the range that gets there, and the tree is updated from here down. The hand\'s EVs stay those of the last run over the whole tree.'),
      h('div', { class: 'grid2' }, field('Samples below the decision (millions)', samples), field('Before sampling, from here down', reset)),
      h('div', { class: 'grid2' }, field('Sampling', sampling), field('Threads', threads, '0 uses every core'))],
    buttons: [['Cancel', null], ['Run', async (close, err) => {
      if (problem) throw new Error(problem);
      const mio = Number(samples.value);
      const workers = Number(threads.value);
      if (!(mio > 0)) throw new Error('Samples: a number above 0.');
      if (!Number.isInteger(workers) || workers < 0) throw new Error('Threads: a whole number, 0 for every core.');
      const node = nodeRef(ctx.path);
      const id = await ensureSession(ctx);
      const check = (await live.result(id, { check_branch: node, nodes: { open: [], depth: 0 } })).result;
      for (const w of check.warnings || []) {
        const go = await workDialog({ title: 'Selected subtree', width: 480, body: [h('p', null, warningText(w)), h('p', null, 'Sample the selected subtree anyway?')], buttons: [['Cancel', null], ['Sample anyway', (c) => c(true), 'primary']] });
        if (!go) return;
      }
      close(true);
      const answer = await liveRun(ctx, { iterations: 0, threads: workers, sampling: sampling.value, solve_branch: { node, iterations: Math.max(1, Math.round(mio * 1e6)), reset: reset.value } }, 'Sampling the selected subtree…');
      toast(`Selected subtree ${answer.last?.cancelled || answer.result?.cancelled ? 'stopped' : 'sampled'}`);
      await ctx.refresh();
    }, 'primary']],
  });
}

// ---------- Add or replace action ----------

const SIZINGS = 'Write big blinds (2.5bb), a multiple of the bet (3x), a share of the pot (75%), all-in, or chips.';
/** HRC's sizing syntax for a raise here: "2.5bb", "3x", "75%", "all-in" or chips -> total chips. */
function sizingToChips(textValue, { bb, top, call, pot, allIn }) {
  const t = String(textValue).trim().toLowerCase();
  if (!t) return null;
  if (/^all-?in$/.test(t)) return allIn;
  const unit = /(bb|x|%)?$/.exec(t)[0];
  const n = amountIn(t.slice(0, t.length - unit.length)) ?? NaN;
  if (!(n >= 0)) return NaN;
  if (unit === 'bb') return n * bb;
  if (unit === 'x') return n * (top > 0 ? top : bb);
  return unit === '%' ? top + (n / 100) * (pot + call) : n;
}

export async function addBranch(ctx) {
  const d = decisionOf(ctx);
  const me = d.node.player;
  const table = d.tree.tableAt(ctx.path);
  const bb = ctx.spot.args.big_blind || 1;
  const top = table?.bet || 0;
  const call = table?.to_call || 0;
  const facing = call > 0;
  const raise = table?.raise;
  const allIn = raise?.all_in || 0;
  /** The total the engine makes of a raise to `total`. */
  const made = (total) => (raise ? Math.min(Math.max(total, raise.least), raise.all_in) : total);
  const existing = d.node.actions.map((a, i) => ({ token: a.action.split(',')[0].trim(), label: d.acts[i].label }));
  const type = select([['F', 'Fold'], ['X', 'Check'], ['C', 'Call'], ['R', d.street > 0 && !facing ? 'Bet' : 'Raise']], raise ? 'R' : facing ? 'C' : 'X', null, { label: 'Action type' });
  for (const o of type.options) { if (o.value === 'X') o.disabled = facing; if (o.value === 'C') o.disabled = !facing; if (o.value === 'R') o.disabled = !raise; }
  /** The sizing typed, as total chips. @param {string} typed */
  const totalOf = (typed) => sizingToChips(typed, { bb, top, call, pot: table?.pot || 0, allIn });
  const sizing = checked(text('', { placeholder: '2.5bb, 3x, 75%, all-in', label: 'Sizing', mono: true }), (typed) => (Number.isNaN(totalOf(typed)) ? SIZINGS : null));
  const chips = num('', { min: 0, step: 'any', label: 'Chips (total raised to on this street)' });
  const inBb = h('p', { class: 'small muted', role: 'status' });
  const note = h('p', { class: 'small' });
  // (An all-in may be named by the whole stack.)
  const same = (e, amount) => e.token[0] === type.value && (type.value !== 'R' || (amount > 0 && made(Number(e.token.slice(1))) === made(amount)));
  const sync = () => {
    chips.disabled = sizing.disabled = type.value !== 'R';
    inBb.textContent = note.textContent = ''; // (Nothing is said of an amount that is refused.)
    const typed = type.value === 'R' ? chips.value : '';
    const amount = Number(typed);
    inBb.textContent = !raise ? 'No raise is possible here.' : typed !== '' ? `= ${fmt.num(amount / bb, 2)} bb in total on this street (all-in is ${fmt.num(allIn, 0)} chips, ${fmt.num(allIn / bb, 2)} bb)` : `All-in is ${fmt.num(allIn, 0)} chips (${fmt.num(allIn / bb, 2)} bb).`;
    const old = existing.find((e) => same(e, amount));
    const moved = amount > 0 && made(amount) !== amount ? `The raise becomes ${fmt.num(made(amount), 0)} chips${made(amount) === allIn ? ', all-in' : ', the least he can raise to'}. ` : '';
    note.textContent = moved + (old ? `This replaces the existing ${old.label} with everything below it.` : 'The action is added to the decision, with a tree below it built by the rules below.');
  };
  sizing.addEventListener('input', () => {
    const total = totalOf(sizing.value);
    if (total == null) return;
    chips.value = Number.isNaN(total) ? '' : String(Math.min(allIn, Math.round(total * 100) / 100)); // (No chips of an earlier key beside a sizing that is not read.)
    sync();
  });
  chips.addEventListener('input', () => { sizing.value = ''; markUnread(sizing, null); sync(); });
  type.addEventListener('change', sync);
  sync();
  // The rules of the tree below: the hand's own (its tree and postflop settings), push or fold,
  // or the nash arguments typed as JSON (tree, postflop, max_active, check_nodes).
  const own = { tree: ctx.spot.args.tree || { type: 'push_fold' }, ...(ctx.spot.args.postflop ? { postflop: ctx.spot.args.postflop } : {}), ...(ctx.spot.args.max_active != null ? { max_active: ctx.spot.args.max_active } : {}), ...(ctx.spot.args.check_nodes ? { check_nodes: ctx.spot.args.check_nodes } : {}) };
  const rules = select([['hand', 'As the hand (its tree and postflop settings)'], ['push_fold', 'Push or fold below the action'], ['custom', 'Custom (nash arguments as JSON)']], 'hand', null, { label: 'Branch setup' });
  const custom = h('textarea', { rows: 6, class: 'mono', spellcheck: 'false', 'aria-label': 'Branch setup as JSON' });
  custom.value = JSON.stringify(own, null, 1);
  const fCustom = field('tree, postflop, max_active, check_nodes (JSON)', custom);
  const syncRules = () => { fCustom.hidden = rules.value !== 'custom'; };
  rules.addEventListener('change', syncRules);
  syncRules();
  const after = num(0, { min: 0, step: 'any', label: 'Samples afterwards (millions)' });
  return workDialog({
    title: 'Add or replace action', width: 760,
    body: [h('p', { class: 'small muted' }, `${ctx.seats[me] || ''} to act at ${lineText(ctx)}, ${STREET_NAMES[d.street]}. Actions now: ${existing.map((e) => e.label).join(', ')}.`),
      h('div', { class: 'grid3' }, field('Action type', type), field('Sizing', sizing, 'Fills the chips'), field('Chips (total on this street)', chips, 'A raise is moved into the legal range')),
      inBb, note,
      field('Branch setup', rules, 'The action and everything below it start empty. The decision keeps its locks and what it learned about its other actions, and so does the rest of the tree. An action that ends the hand cannot be added.'), fCustom,
      field('Samples over the whole tree afterwards (millions)', after, '0: only build the branch')],
    buttons: [['Cancel', null], ['Create branch', async (close) => {
      const add = { node: nodeRef(ctx.path), action: type.value };
      if (type.value === 'R') {
        const amount = Number(chips.value);
        if (chips.value === '' || !Number.isFinite(amount) || amount <= 0) throw new Error('Enter the raise: the total in chips.');
        add.action = `R${amount}`;
      }
      let setup = own;
      if (rules.value === 'push_fold') setup = { tree: { type: 'push_fold' } };
      if (rules.value === 'custom') { try { setup = JSON.parse(custom.value); } catch (e) { throw new Error(`Branch setup: not JSON (${e.message}).`); } }
      Object.assign(add, { tree: setup.tree || { type: 'push_fold' } }, setup.postflop ? { postflop: setup.postflop } : {}, setup.max_active != null ? { max_active: setup.max_active } : {}, setup.check_nodes ? { check_nodes: setup.check_nodes } : {});
      const mio = Number(after.value);
      if (!Number.isFinite(mio) || mio < 0) throw new Error('Samples: a number, 0 for none.');
      if (mio > 0) add.iterations = Math.round(mio * 1e6);
      close(true);
      await liveRun(ctx, { add_branch: add }, `Creating the branch for ${ctx.seats[me] || 'the player'}…`);
      toast('Branch created. The decision starts learning anew: continue the solve to solve it.');
      await ctx.refresh();
    }, 'primary']],
  });
}
