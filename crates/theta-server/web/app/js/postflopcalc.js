// theta app: the postflop part of a full-tree (Monte Carlo) hand, ported from Classic:
//   createPostflopCalc(ctx)  a new calculation from a street after the flop, on a board, with the
//                            ranges that reach it here (every player, folded ones kept for card
//                            bunching): board, rounding, betting and abstraction per street, the
//                            ranges (editable), then it is solved on this page      (subtree_from)
//   changeAbstraction(ctx)   other bucket counts for flop / turn / river; changed streets reset
//                                                                                (change_abstraction)
//   addPostflopData(ctx)     averaged strategies per bucket for decisions after the flop
//                                                                              (add_postflop_data)
//   averagesWarning(ctx)     a note element when the hand's postflop decisions lack averages, or null
//
// The 2-way exact "Flop after Call" of the preflop page stays the quick way to a flop; this is
// HRC's Monte Carlo way (multiway, bunching).

import { SOLVER } from './defaults.js';
import { run as call } from './api.js';
import { h, clear, field, num, select, text, toast, runJob, progressBar, fmt } from './ui.js';
import { decisionOf, defaultAction, actionSelect, handPathOf, nodeRef, lineText, nameOf, subtreeOf, boardField, STREET_NAMES, workDialog, busyNote, flushWork, reopen, isMc } from './handkit.js';
import { boardCards } from './boardtext.js';
import { joinPath as childPath } from './hand.js';
import * as solver from './solve.js';
import { rangeCombos } from './range.js';

const KINDS = { strict: 'Strict (HQ+)', balanced: 'Balanced (HQ)', relaxed: 'Relaxed (MQ)', ir: 'IR 16k (LQ, no EVs)', perfect: 'Perfect (every combo by itself)' };
const KIND_NOTES = [
  ['Strict', 'Hands exactly as they are, with suit isomorphisms only: no loss of accuracy, the most memory.'],
  ['Balanced', 'Flop: single blockers to backdoor flush draws ignored. Turn: missed backdoor-flush blocker suits merged. River: blockers of flush draws that missed discounted.'],
  ['Relaxed', 'As Balanced, and backdoor flush-draw suits not told apart on the flop, only the suits that still matter on the turn, one-card flush blockers discounted on the river.'],
  ['IR 16k', 'HRC\'s precomputed imperfect-recall abstraction (16384 buckets) for the turn and river of a flop start; needs HRC\'s abstraction files; no EVs per hand.'],
];
const DEFAULT_KINDS = { 1: ['strict', 'balanced', 'relaxed'], 2: ['strict', 'strict', 'balanced'], 3: ['strict', 'strict', 'strict'] };

/** True for a whole hand (not a postflop calculation) with betting after the flop. */
export const hasPostflop = (ctx) => isMc(ctx) && !subtreeOf(ctx) && !!ctx.spot?.args?.postflop && ctx.spot.args.postflop.type !== 'off';

/**
 * The first decision after the flop that an action leads to: the action's own decision if it is
 * after the flop; for a preflop action the first postflop decision reached when every player still
 * to act checks or folds. Reads the tree one step at a time (solve.js view). null if none.
 */
async function postflopTarget(ctx, action) {
  const d = decisionOf(ctx);
  if (d.street > 0) return d.node;
  let path = childPath(ctx.path, d.acts[action].token);
  for (let guard = 0; guard < 24; guard++) {
    const v = await solver.view(path);
    const node = v.nodes.get(path);
    if (!node) return null;
    if ((node.street ?? 0) > 0) return node;
    const tokens = node.actions.map((a) => a.action.split(',')[0].trim()[0]);
    const i = tokens.includes('X') ? tokens.indexOf('X') : tokens.indexOf('F');
    if (i < 0) return null;
    path = childPath(path, node.actions[i].action);
  }
  return null;
}

// ---------- Create postflop calculation ----------

export async function createPostflopCalc(ctx) {
  const d = decisionOf(ctx);
  const actSel = actionSelect(d.acts, defaultAction(ctx, d.acts), { label: 'The action that leads to the flop' });
  const where = h('p', { class: 'small muted', role: 'status' });
  const name = text('', { label: 'Name of the new calculation' });
  const board = boardField({ value: '', label: 'Board' });
  const round = select([1, 2, 3, 4, 5].map((n) => [n, `${n} digit${n > 1 ? 's' : ''}`]), 2, null, { label: 'Round range weights' });
  const base = ctx.spot.args;
  const geo = base.postflop?.postflop_geo?.[0]?.[0] || SOLVER.geo;
  const betting = select([['basic', 'Simple: one size a street (% of the pot)'], ['hand', 'As the hand (its postflop settings)']], base.postflop && base.postflop.type !== 'off' ? 'hand' : 'basic', null, { label: 'Postflop betting' });
  const size = num(geo, { min: 10, max: 300, step: 1, label: 'Bet size % of the pot' });
  const fSize = field('Bet size (% of the pot)', size);
  const kinds = [1, 2, 3].map((s) => select(Object.entries(KINDS), 'strict', null, { label: `${STREET_NAMES[s]} abstraction` }));
  const fKinds = kinds.map((k, i) => field(STREET_NAMES[i + 1][0].toUpperCase() + STREET_NAMES[i + 1].slice(1), k));
  const samples = num(1, { min: 0.01, step: 'any', label: 'Samples (millions)' });
  const rangeBox = h('div', { class: 'ht-ranges' });
  const status = busyNote();
  let target = null;
  let derived = null;
  let areas = [];

  let located = 0; // the newest choice: an older one that is answered later says nothing
  async function locate() {
    const mine = ++located;
    target = null; // (Nothing is made from the action before while this one is looked up.)
    let found = null;
    try { found = await postflopTarget(ctx, Number(actSel.value)); } catch (e) { if (mine === located) throw e; }
    if (mine !== located) return;
    target = found;
    if (!target) {
      where.textContent = 'This action does not lead to a postflop pot when the players still to act check or fold: choose the last call or check before the flop, or any action after it.';
      return;
    }
    const street = target.street;
    const fixed = boardCards(subtreeOf(ctx)?.board || '').slice(0, street + 2).join('');
    if (board.input.dataset.unread === undefined && boardCards(board.input.value).length !== street + 2) board.set(fixed || boardCards(ctx.board).slice(0, street + 2).join(''));
    name.value ||= `${nameOf(ctx)} ${STREET_NAMES[street]}`.slice(0, 100);
    kinds.forEach((k, i) => { k.value = i + 1 < street ? 'strict' : DEFAULT_KINDS[street][i]; fKinds[i].hidden = i + 1 < street; for (const o of k.options) o.disabled = o.value === 'ir' && !(street === 1 && i > 0); });
    where.textContent = `Starts on the ${STREET_NAMES[street]} after ${lineText(ctx, target.path)} (${STREET_NAMES[street]} board: ${street + 2} cards).`;
    derived = null;
    clear(rangeBox);
  }
  actSel.addEventListener('change', () => locate().catch((e) => { where.textContent = e.message; }));
  const syncBetting = () => { fSize.hidden = betting.value !== 'basic'; };
  betting.addEventListener('change', syncBetting);
  syncBetting();

  function settings() {
    const args = structuredClone(base);
    delete args.subtree;
    args.engine = 'monte_carlo';
    args.tree = args.tree || { type: 'push_fold' };
    if (betting.value === 'basic' || !args.postflop || args.postflop.type === 'off') args.postflop = { type: 'basic', postflop_geo: [[Number(size.value) || SOLVER.geo], [Number(size.value) || SOLVER.geo]] };
    args.abstraction = kinds.map((k) => k.value).join(',');
    return args;
  }
  function checkBoard() {
    if (!target) throw new Error('Choose an action that leads to a postflop pot first.');
    const need = target.street + 2;
    const cards = boardCards(board.get());
    if (cards.length !== need || new Set(cards).size !== need) throw new Error(`Enter a ${STREET_NAMES[target.street]} board of exactly ${need} different cards.`);
    return cards.join('');
  }
  async function derive() {
    const cards = checkBoard();
    const args = settings();
    status.textContent = 'Copying the ranges that reach this board…';
    try {
      const req = { path: handPathOf(ctx), node: nodeRef(target.path), board: cards, round: Number(round.value), iterations: 0, tree: args.tree, postflop: args.postflop, abstraction: args.abstraction };
      if (args.check_nodes) req.check_nodes = args.check_nodes;
      if (args.max_active != null) req.max_active = args.max_active;
      const r = await call('subtree_from', req);
      derived = { board: r.board, start: r.start, ranges: r.ranges };
      areas = r.ranges.map((range, seat) => {
        const area = h('textarea', { rows: 3, class: 'mono', spellcheck: 'false', 'aria-label': `Range of ${ctx.seats[seat] || `seat ${seat + 1}`}` });
        area.value = range || '';
        const count = h('span', { class: 'small muted' });
        const warn = h('span', { class: 'small warn' });
        let asked = 0;
        const sync = async () => {
          const mine = ++asked;
          const t = area.value.trim();
          if (!t) { count.textContent = 'any two cards'; warn.textContent = ''; return; }
          const res = await call('range', { range: t }).catch((e) => ({ error: e.message }));
          if (mine !== asked) return;
          if (res.error) { warn.textContent = res.error; return; }
          count.textContent = `${fmt.combos(res.combos ?? (res.weights ? rangeCombos(res.weights) : null))} combos`;
          warn.textContent = (res.range_warnings || res.warnings || []).map((w) => (typeof w === 'string' ? w : w.text || w.message)).join('; ');
        };
        area.addEventListener('input', sync);
        sync();
        const reset = h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { area.value = derived.ranges[seat] || ''; sync(); } }, 'Reset');
        return { area, el: h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, ctx.seats[seat] || `Seat ${seat + 1}`), area, h('div', { class: 'row' }, count, warn, h('span', { style: { flex: 1 } }), reset)) };
      });
      clear(rangeBox, h('p', { class: 'small muted' }, `Board ${boardCards(derived.board).join(' ')}. Actions before the ${STREET_NAMES[target.street]}: ${derived.start || 'none'}. Each player's range with the weights rounded; players who folded keep the range they folded (their cards are dealt too). Edit as combos with weights ("AsKs, AhKh:0.5") or classes ("TT+, AKs:0.5"); empty is any two cards.`),
        areas.map((a) => a.el));
    } finally { status.textContent = ''; }
  }
  const done = workDialog({
    title: 'Create postflop calculation', width: 860,
    body: [field('Start from', actSel), where,
      h('div', { class: 'grid2' }, field('Name', name), field('Round range weights', round, '2 or 3 recommended: 0.01234 becomes 0.01 with 2 digits and is dropped with 1.')),
      field('Board', board.el),
      h('div', { class: 'grid2' }, field('Postflop betting', betting), fSize),
      h('div', { class: 'grid3' }, fKinds), h('details', { class: 'small' }, h('summary', null, 'The abstractions'), h('dl', { class: 'kv' }, KIND_NOTES.flatMap(([t, x]) => [h('dt', null, t), h('dd', null, x)]))),
      status, rangeBox, field('Samples (millions) when it is created', samples, 'Solved on this page; the current hand is replaced (save it first if you want to keep it).')],
    buttons: [['Cancel', null], ['Show ranges', () => derive()], ['Create and solve', async (close) => {
      const cards = checkBoard();
      if (!derived || derived.board !== cards) await derive();
      const args = settings();
      args.subtree = { board: derived.board, start: derived.start, ranges: areas.map((a) => a.area.value.trim()) };
      const mio = Number(samples.value);
      if (!(mio > 0)) throw new Error('Samples: a number above 0.');
      const spot = { ...ctx.spot, name: name.value.trim() || `${nameOf(ctx)} postflop`, args, engine: 'monte_carlo', iterations: Math.round(mio * 1e6), open: null, file: null, work: null, memoryChecked: false };
      spot.summary = `Postflop calculation on ${derived.board} after ${derived.start || 'the start'} (from ${nameOf(ctx)})`;
      close(true);
      toast(`Postflop calculation on ${derived.board}: building and solving`);
      solver.solve(spot);
    }, 'primary']],
  });
  await locate().catch((e) => { where.textContent = e.message; });
  return done;
}

// ---------- Change postflop abstraction ----------

export async function changeAbstraction(ctx) {
  const status = busyNote();
  const work = await flushWork(ctx);
  const info = await call('change_abstraction', { path: work });
  const names = ['flop', 'turn', 'river'];
  const controls = names.map((s, i) => select(info.available[s].map((b) => [b, `${fmt.num(b, 0)}${b === info.current[i].buckets ? ' (now)' : ''}`]), info.current[i].buckets, null, { label: `${s} buckets` }));
  const effect = h('div', { class: 'ht-exportout' });
  let seq = 0;
  async function check() {
    const mine = ++seq;
    const wanted = controls.map((c) => Number(c.value));
    if (wanted.every((b, i) => b === info.current[i].buckets)) { clear(effect, h('p', { class: 'small muted' }, 'Nothing to do yet: choose another bucket count for a street.')); return null; }
    const r = await call('change_abstraction', { path: work, abstraction: wanted.join(','), check: true });
    if (mine !== seq) return null;
    const before = names.reduce((s, n) => s + info.values[n], 0);
    const after = names.reduce((s, n) => s + r.values_after[n], 0);
    clear(effect, h('table', { class: 'tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Street'), h('th', { class: 'num' }, 'Buckets'), h('th', { class: 'num' }, 'Decisions reset'), h('th', { class: 'num' }, 'Numbers stored'), h('th', { class: 'num' }, 'After'))),
      h('tbody', null, names.map((s, i) => h('tr', null, h('td', null, s), h('td', { class: 'num' }, r.changed[s] ? `${info.current[i].buckets} → ${r.new[i].buckets}` : String(info.current[i].buckets)),
        h('td', { class: 'num' }, fmt.num(r.reset_nodes[s], 0)), h('td', { class: 'num' }, fmt.num(info.values[s], 0)), h('td', { class: 'num' }, fmt.num(r.values_after[s], 0)))))),
    h('p', { class: 'small warn' }, after <= before ? `Frees about ${fmt.num((1 - after / before) * 100, 0)}% of the postflop data.` : `Needs about ${fmt.num((after / before - 1) * 100, 0)}% more postflop data.`, ' The decisions of every changed street start from nothing again.'));
    return wanted;
  }
  controls.forEach((c) => c.addEventListener('change', () => check().catch((e) => toast(e, 'error'))));
  const done = workDialog({
    title: 'Change postflop abstraction', width: 620,
    body: [h('p', { class: 'small muted' }, 'More buckets tell more hands apart after the flop and need more memory and samples. The streets whose abstraction changes are reset; the rest of the hand keeps what it learned.'),
      h('div', { class: 'grid3' }, names.map((s, i) => field(`${s[0].toUpperCase()}${s.slice(1)} buckets`, controls[i]))), effect, status],
    buttons: [['Cancel', null], ['Reset and apply', async (close) => {
      const wanted = await check();
      if (!wanted) throw new Error('Nothing to do: choose another bucket count.');
      const abstraction = wanted.join(',');
      status.textContent = 'Changing the abstraction…';
      await call('change_abstraction', { path: work, abstraction, save: work, overwrite: true });
      ctx.spot.args = { ...ctx.spot.args, abstraction };
      status.textContent = 'Reading the hand again…';
      await reopen(ctx, work);
      toast(`Postflop abstraction is now ${abstraction}`);
      close(true);
    }, 'danger']],
  });
  check().catch(() => {});
  return done;
}

// ---------- Add postflop strategy data ----------

export async function addPostflopData(ctx) {
  const report = await call('add_postflop_data', { path: handPathOf(ctx), check: true });
  if (!report.without_averages) {
    return workDialog({ title: 'Add postflop strategy data', width: 460, body: h('p', null, 'Nothing to do: this hand has no postflop decisions without averaged strategies.'), buttons: [['Close', null, 'primary']] });
  }
  const needed = (report.added_values || 0) * 8;
  const server = await fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json()).catch(() => null);
  const available = server?.memory?.available;
  const short = available != null && needed > available;
  const gb = (b) => (b >= 1e9 ? `${fmt.num(b / 1e9, 1)} GB` : `${fmt.num(b / 1e6, 0)} MB`);
  const pb = progressBar();
  pb.el.hidden = true;
  return workDialog({
    title: 'Add postflop strategy data', width: 560,
    body: [h('p', null, `${fmt.num(report.without_averages, 0)} of ${fmt.num(report.postflop_decisions, 0)} decisions after the flop store one averaged strategy for the node only. Converting gives them averages per bucket, starting from the current strategies, for a better display of mixed strategies.`),
      h('p', { class: short ? 'small err' : 'small muted' }, `The hand grows by ${fmt.num(report.added_values, 0)} stored numbers, at most ${gb(needed)}${available != null ? `; the server's machine has ${gb(available)} free` : ''}.${short ? ' That is more than is free: the conversion may become very slow or fail.' : ''}`), pb.el],
    buttons: [['Cancel', null], [short ? 'Convert anyway' : 'Convert', async (close) => {
      const work = await flushWork(ctx);
      pb.el.hidden = false;
      pb.set(null, 'Adding postflop strategy data…');
      await runJob('add_postflop_data', { path: work, save: work, overwrite: true }, (p) => pb.set(p.fraction ?? null, p.status || 'Adding postflop strategy data…')).promise;
      pb.set(null, 'Reading the hand again…');
      await reopen(ctx, work);
      toast('Postflop strategy data added');
      close(true);
    }, short ? 'danger' : 'primary']],
  });
}

/**
 * HRC's warning when the hand's decisions after the flop store no averaged strategies (they may
 * show poor mixes): a note element with "Add postflop strategy data…", or null. The preflop page
 * may place it near the grid at a postflop decision.
 */
export async function averagesWarning(ctx) {
  if (!hasPostflop(ctx)) return null;
  let report;
  try { report = await call('add_postflop_data', { path: handPathOf(ctx), check: true }); } catch { return null; }
  if (!report.without_averages) return null;
  return h('div', { class: 'ht-note small', role: 'note' }, `${fmt.num(report.without_averages, 0)} of ${fmt.num(report.postflop_decisions, 0)} postflop decisions store no averaged strategy per bucket and may show poor mixes. `,
    h('button', { type: 'button', class: 'btn ghost sm', onclick: () => addPostflopData(ctx).catch((e) => toast(e, 'error')) }, 'Add postflop strategy data…'));
}
