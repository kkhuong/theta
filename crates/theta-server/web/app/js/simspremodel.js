// theta app: the preflop Sims screen's model (the redesign's Study / StudyIcm boards, preflop): a decision of a
// preflop solve (solve.js view, handdata.js actionsOf) as the Sims screen's node (simsmodel.js postflopNode's shape
// with street 'preflop' and no board), the strip of a preflop line, the ICM pressure matrix and the units. No DOM; it
// imports only simsmodel.js, so tests run it in plain node (crates/theta-server/tests/sims_preflop.rs).
//
//   preflopLabel({ kind, amount })          "Raise 2.3bb", "All-in 40bb", "Call 2.3bb", "Check", "Fold"
//   evScale(stacksBb, startEquity)          bb per unit of the solve's EVs: chip EV 1; ICM: CSTE, the equity scaled to
//                                           the table's chips (the stacks' sum ÷ the equities' sum)
//   preflopNode(d)                          the node (decision): actor by position, pot, stacks behind, ordered
//                                           actions, 169 cells (strategy, EV in bb, EQ), values
//   preflopEnd(d)                           the node after the last action (type terminal): who wins, a showdown,
//                                           or the flop with the pot and the players still in
//   preflopStrip(line, { cur, names, stacks })   one seat card per decision, the end card, the players still to act
//   pressureRows({ seats, stacksBb, bf, rp, actor })   the ICM pressure matrix: risk premium and bubble factor
//                                                     between every two players, heat 0..1, the actor's row marked
//   pressureColor(t)                        light cream to the raise red, 0..1

import { bb, orderActions } from './simsmodel.js';

/** The server's class order (range.js): 22 is 0, AA 168; a suited hand at 13*hi+lo, an offsuit one at 13*lo+hi. */
const R = '23456789TJQKA';
export const SERVER_CLASSES = Array.from({ length: 169 }, (_, k) => {
  const a = Math.floor(k / 13);
  const b = k % 13;
  if (a === b) return R[a] + R[a];
  return a > b ? `${R[a]}${R[b]}s` : `${R[b]}${R[a]}o`;
});
/** The two cards (rank * 4 + suit) of every combo of the classes, read from the class's name: one order for both. */
const COMBOS = SERVER_CLASSES.map((name) => {
  const [hi, lo] = [R.indexOf(name[0]), R.indexOf(name[1])];
  const out = [];
  for (let a = 0; a < 4; a++) for (let b = 0; b < 4; b++) if (hi === lo ? a < b : (name[2] === 's') === (a === b)) out.push([hi * 4 + a, lo * 4 + b]);
  return out;
});
const combosOf = (k) => COMBOS[k].length;

/** A preflop action as the strip and the panels write it (sizes in bb, the raise-to amount). */
export function preflopLabel({ kind, amount }) {
  if (kind === 'fold') return 'Fold';
  if (kind === 'check') return 'Check';
  if (kind === 'call') return amount > 0 ? `Call ${bb(amount)}` : 'Call';
  if (kind === 'allin') return `All-in ${bb(amount)}`;
  return `Raise ${bb(amount)}`;
}

/** bb per unit of the EVs: Σ stacks (bb) ÷ Σ the players' equity before the hand, in the solve's unit. Chip EV in bb
 * gives 1; an ICM solve in $ or in % gives CSTE (chip-scaled tournament equity, GTO Wizard's ICM EV in bb). */
export function evScale(stacksBb, startEquity) {
  const chips = (stacksBb || []).reduce((a, b) => a + b, 0);
  const eq = (startEquity || []).reduce((a, b) => a + (Number.isFinite(b) ? b : 0), 0);
  return chips > 0 && eq > 0 ? chips / eq : 1;
}

/** Seats in action order after `from` (wrapping), those not folded. */
function after(from, n, folded) {
  const out = [];
  for (let k = 1; k < n; k++) { const i = (from + k) % n; if (!folded[i]) out.push(i); }
  return out;
}

/**
 * A preflop decision as the Sims screen's node.
 * d: { path, seats: [pos], actor (seat index), names: [name] (optional), bb: chips in a big blind,
 *      state: { stacks, bets, folded, allIn, pot } in chips (hand.js stateOf at the decision),
 *      acts: [{ token, kind: allin|raise|call|check|fold, amount (bb, raise-to), frequency, strategy[169] (server
 *              order), ev[169] (the solve's unit) }],
 *      reach[169], eq[169] | null, eqr[169] | null, scale (bb per EV unit), locked, reachedText }
 */
export function preflopNode(d) {
  const n = d.seats.length;
  const st = d.state;
  const chip = d.bb || 1;
  const actor = d.actor;
  const pos = d.seats;
  const behind = {};
  pos.forEach((p, i) => { behind[p] = st.stacks[i] / chip; });
  const toCall = Math.max(0, Math.max(...st.bets) - st.bets[actor]) / chip;
  const live = [actor, ...after(actor, n, st.folded)];
  const scale = d.scale ?? 1;
  const actions = orderActions(d.acts.map((a) => ({
    kind: a.kind, size: a.kind === 'allin' ? 1e9 : a.amount ?? 0, token: a.token,
    label: preflopLabel(a), short: preflopLabel(a).replace(/ .*/, ''), freq: a.frequency ?? 0,
    ev: a.evAvg != null ? a.evAvg * scale : null, locked: !!a.locked,
  })));
  const cells = {};
  for (let k = 0; k < 169; k++) {
    const w = Array.isArray(d.reach) ? d.reach[k] : 1;
    if (!(w > 0)) continue;
    const strategy = d.acts.map((a) => a.strategy?.[k] ?? 0);
    const actionEv = d.acts.map((a) => (a.ev?.[k] != null && Number.isFinite(a.ev[k]) ? a.ev[k] * scale : null));
    let ev = null;
    if (actionEv.some((x) => x != null)) { ev = 0; strategy.forEach((s, i) => { ev += s * (actionEv[i] ?? 0); }); }
    const cls = SERVER_CLASSES[k];
    cells[cls] = { cls, combos: w * combosOf(k), share: w, strategy, ev, equity: d.eq?.[k] ?? null, eqr: d.eqr?.[k] ?? null, actionEv };
  }
  const combos = Object.values(cells).reduce((s, c) => s + c.combos, 0);
  return {
    type: 'decision', path: d.path, street: 'preflop', board: [],
    actorKey: pos[actor], actor: pos[actor], actorIndex: actor, other: null, name: d.names?.[actor] || '',
    pot: st.pot / chip, potStart: st.pot / chip, toCall, behind,
    stacks: live.map((i) => [pos[i], st.stacks[i] / chip]), spr: null,
    actions, cells, hands: [], values: {}, combos,
    locked: !!d.locked, reachedText: d.reachedText || '',
    // The players still to act after this decision (the dashed cards of the strip).
    pending: after(actor, n, st.folded).filter((i) => !st.allIn?.[i] && (st.bets[i] < Math.max(...st.bets) || st.bets[i] === 0 || i > actor)).map((i) => pos[i]),
    seats: pos, state: st,
  };
}

/**
 * The hand after an action that ends the preflop: d = { path, seats, bb, state (after the action), street (0
 * preflop, 1+ a flop follows) }. Returns { type: 'terminal', path, end: 'win'|'showdown'|'flop', text, pot, live }.
 */
export function preflopEnd(d) {
  const st = d.state;
  const chip = d.bb || 1;
  const live = d.seats.map((p, i) => i).filter((i) => !st.folded[i]);
  const pot = st.pot / chip;
  const out = { type: 'terminal', path: d.path, street: 'preflop', board: [], pot, live: live.map((i) => d.seats[i]), seats: d.seats, state: st, actions: [], cells: {} };
  if (live.length === 1) return { ...out, end: 'win', text: `${d.seats[live[0]]} wins ${bb(pot)}` };
  const canBet = live.filter((i) => !st.allIn[i] && st.stacks[i] > 0).length;
  if (canBet <= 1) return { ...out, end: 'showdown', text: `All-in, pot ${bb(pot)}` };
  return { ...out, end: 'flop', text: `${live.map((i) => d.seats[i]).join(' vs ')}, pot ${bb(pot)}` };
}

/**
 * The strip of a preflop line: line [{ node, token }] (token = the step taken at that node, null at the last).
 * opts: { cur, names: { pos: name }, stacks: { pos: bb at the start of the hand } }.
 * Cards: { kind: 'seat', index, status, pos, stack, name, acts: [{ label, freq, color, token, chosen }] },
 * { kind: 'street', street: 'FLOP', pot, cards: [], empty, index, status } (a flop follows),
 * { kind: 'end', index, status, text }, and { kind: 'next', status: 'next', text: pos } for each player still to act.
 */
export function preflopStrip(line, { cur = line.length - 1, names = {}, stacks = {} } = {}) {
  const cards = [];
  line.forEach((step, i) => {
    const n = step.node;
    const status = i < cur ? 'past' : i === cur ? 'cur' : 'next';
    if (n.type === 'terminal') {
      if (n.end === 'flop') cards.push({ kind: 'street', street: 'FLOP', pot: n.pot, cards: [], empty: true, index: i, status, first: true, live: n.live });
      else cards.push({ kind: 'end', index: i, status, text: n.text });
      return;
    }
    cards.push({
      kind: 'seat', index: i, status, pos: n.actor, stack: stacks[n.actor] ?? n.behind[n.actor], name: names[n.actor] || '', path: n.path, ...(n.locked ? { locked: true } : {}),
      acts: n.actions.map((a) => ({ label: a.label, freq: a.freq, color: a.color, token: a.token, chosen: step.token === a.token })),
    });
  });
  const last = line[line.length - 1]?.node;
  if (last && cur === line.length - 1 && last.type === 'decision') {
    for (const p of last.pending || []) cards.push({ kind: 'next', status: 'next', text: p });
  }
  return cards;
}

// ---------- averages of EVs before the flop ----------
/** How many combos of a range (169 weights) one hand of each class leaves: with one opponent, how often the class is dealt against it. All of
 *  them, less those with the one card and those with the other; the hand itself was taken off twice. */
export function combosLeft(range) {
  const total = COMBOS.reduce((sum, list, k) => sum + range[k] * list.length, 0);
  // Per card: every suit of a rank is in as many combos of a class.
  const withCard = new Float64Array(13);
  COMBOS.forEach((list, k) => { for (const c of list[0]) withCard[c >> 2] += (range[k] * list.length) / 4; });
  return COMBOS.map(([[x, y]], k) => total - withCard[x >> 2] - withCard[y >> 2] + range[k]);
}

/** How often each class is dealt against the ranges of all the others at once (`ranges`, 169 weights each): the product of what each leaves.
 *  Exact with one; the others' hands do not make room for one another here, which moves an average EV by up to 0.003 bb with three or
 *  four players and 0.01 bb with six (results/preflop_averages_2026-12-26). */
export const dealtAgainst = (ranges) => ranges.map(combosLeft).reduce((a, b) => a.map((x, k) => x * b[k]));

/** The EV of an action over the classes that take it: per class its reach, how often it takes the action, its combos, and `left` (dealtAgainst;
 *  null where the ranges are not known: by reach alone). null: nobody takes it. */
export function actionEv({ ev, strategy, reach = null, left = null }) {
  let sum = 0;
  let w = 0;
  for (let k = 0; k < 169; k++) {
    if (ev[k] == null || !Number.isFinite(ev[k])) continue;
    const x = (reach ? reach[k] : 1) * strategy[k] * COMBOS[k].length * (left ? left[k] : 1);
    sum += x * ev[k]; w += x;
  }
  return w > 0 ? sum / w : null;
}

/** The nodelock of a preflop decision: '' none, else what it holds ("Raise 40%, the others free"; a range: "Raise by hand"). `labels`: its
 *  actions' names. A frequency lock is on the decision, a nodelocked range on an action. */
export function nodelockText(node, labels = []) {
  const name = (i) => labels[i] || node.actions[i]?.action || '';
  const hands = (node?.actions || []).map((a, i) => (a.locked ? `${name(i)} by hand` : '')).filter(Boolean);
  const want = (node?.frequency_lock?.targets || []).map((t, i) => (t == null ? '' : `${name(i)} ${Math.round(t * 1000) / 10}%`)).filter(Boolean);
  const free = want.length && want.length < node.frequency_lock.targets.length ? ['the others free'] : [];
  return [...hands, ...want, ...free].join(', ');
}

/** The pressure colour: 0 cream (no pressure) .. 1 the raise red (risk premium 25% and more). */
export function pressureColor(t) {
  const x = Math.max(0, Math.min(1, t));
  const a = [246, 243, 236], b = [218, 144, 131];
  return `rgb(${a.map((v, k) => Math.round(v + (b[k] - v) * x)).join(',')})`;
}

/**
 * The ICM pressure matrix of a table: rows = the player calling, columns = the player all-in (HRC's bubble factor grid).
 * { seats, stacksBb, bf: [[]], rp: [[]] (percent), actor (seat index or null) } →
 * [{ pos, stack, actor, cells: [null | { rp, bf, text, sub, heat, tip }] }].
 */
export function pressureRows({ seats, stacksBb = [], bf = [], rp = [], actor = null }) {
  return seats.map((p, i) => ({
    pos: p, stack: stacksBb[i], actor: i === actor,
    cells: seats.map((q, j) => {
      if (i === j || bf[i]?.[j] == null) return null;
      const r = rp[i]?.[j];
      const f = bf[i][j];
      return {
        rp: r, bf: f, heat: r != null ? Math.min(1, Math.max(0, r / 25)) : 0,
        text: r != null ? `${r >= 0 ? '+' : '−'}${Math.abs(r).toFixed(1)}%` : '–', sub: f.toFixed(2),
        tip: `${p} calling ${q}'s all-in: risk premium ${r != null ? `${r.toFixed(1)}%` : '–'}, bubble factor ${f.toFixed(2)}`,
      };
    }),
  }));
}

/**
 * The decision above `path` and the action taken there. An edge's label may hold a comma ("C120, X": the call that ends the
 * street), so not every prefix is a node: the parent is the longest of `prefixes` (shortest first, `path` last) that is one of
 * `nodes` (a Map by path). null: none is.
 */
export function lastEdge(nodes, prefixes, path) {
  const parent = prefixes.slice(0, -1).reverse().find((p) => nodes.has(p));
  if (!parent) return null;
  return { parent, action: path.slice(parent === '[]' ? 1 : parent.length + 1, -1) };
}
