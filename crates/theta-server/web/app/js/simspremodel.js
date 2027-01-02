// theta app: the preflop Sims screen's model (the redesign's Study / StudyIcm boards, preflop): a decision of a
// preflop solve (solve.js view, handdata.js actionsOf) as the Sims screen's node (simsmodel.js postflopNode's shape
// with street 'preflop' and no board), the strip of a preflop line, the ICM pressure matrix and the units. No DOM; it
// imports only simsmodel.js, so tests run it in plain node (crates/theta-server/tests/sims_preflop.rs).
//
//   preflopLabel({ kind, amount })          "Raise 2.3bb", "All-in 40bb", "Call 2.3bb", "Check", "Fold"
//   preflopNode(d)                          the node (decision): actor by position, pot, stacks behind, ordered
//                                           actions, 169 cells (strategy, EV in bb, EQ), values
//   preflopEnd(d)                           the node after the last action (type terminal): who wins, a showdown,
//                                           or the flop with the pot and the players still in
//   preflopStrip(line, { cur, names, stacks })   one seat card per decision, the end card, the players still to act
//   pressureRows({ seats, stacksBb, bf, rp, actor })   the ICM pressure matrix: risk premium and bubble factor
//                                                     between every two players, heat 0..1, the actor's row marked
//   pressureColor(t)                        light cream to the raise red, 0..1

import { CLASS_NAMES, RANKS } from './range.js';
import { bb, orderActions } from './simsmodel.js';

/** @typedef {import('./simsmodel.js').Num} Num */
/** The table at a decision, chips (`table` of nash). @typedef {{ stacks: number[], bets: number[], folded: boolean[], pot: number, to_call: number, still_to_act: number[], raise?: { least: number, all_in: number } | null, then?: string }} TableState */
/** @typedef {{ token: string, kind: string, amount?: number | null, frequency?: number, strategy?: number[], ev?: Num[], evAvg?: Num, locked?: unknown }} PreflopAct */
/**
 * What a preflop decision is drawn from.
 * @typedef {{ path: string, seats: string[], actor: number, names?: string[] | null, bb?: number, state: TableState, acts: PreflopAct[], reach?: number[] | null, eq?: Num[] | null, eqr?: Num[] | null,
 *   icmUnits?: { chips_in_play: number, prizes_left: number, cste_bb_per_ev: number } | null, unit?: string, shown?: { quality?: { about_equal_ev: number | null } | null }, locked?: unknown, reachedText?: string, unsolved?: Weights | null }} PreflopInput
 * @typedef {ReturnType<typeof preflopNode> | ReturnType<typeof preflopEnd>} PreflopNode
 */
/** A seat's weights by class. @typedef {ArrayLike<number>} Weights */

/** The two cards (rank * 4 + suit) of every combo of the classes, read from the class's name: one order for both. */
const COMBOS = CLASS_NAMES.map((name) => {
  const [hi, lo] = [RANKS.indexOf(name[0]), RANKS.indexOf(name[1])];
  /** @type {Array<[number, number]>} */
  const out = [];
  for (let a = 0; a < 4; a++) for (let b = 0; b < 4; b++) if (hi === lo ? a < b : (name[2] === 's') === (a === b)) out.push([hi * 4 + a, lo * 4 + b]);
  return out;
});
/** @param {number} k */
const combosOf = (k) => COMBOS[k].length;

/** A preflop action as the strip and the panels write it (sizes in bb, the raise-to amount). @param {{ kind: string, amount?: number | null }} options */
export function preflopLabel({ kind, amount }) {
  if (kind === 'fold') return 'Fold';
  if (kind === 'check') return 'Check';
  if (kind === 'call') return amount != null && amount > 0 ? `Call ${bb(amount)}` : 'Call';
  if (kind === 'allin') return `All-in ${bb(amount)}`;
  return `Raise ${bb(amount)}`;
}

/** What the EVs of a decision are called, their unit, and what it means. Under a payout ladder they are chip-scaled tournament equity; a satellite
 *  with a target stack has none, and its EVs stay in the unit of the answer ($ or %).
 *  @param {PreflopInput['icmUnits']} icmUnits @param {string | undefined} unit @param {number} bigBlind */
function evWordsOf(icmUnits, unit, bigBlind) {
  if (!icmUnits) return { label: 'EV', unit: !unit || unit === 'BB' ? 'bb' : unit, tip: null };
  return { label: 'CSTE', unit: 'bb', tip: `Chip-scaled tournament equity: EV × chips in play (${bb(icmUnits.chips_in_play / bigBlind)}) ÷ prizes left. Bounties are in the EV, not in the prizes` };
}

/**
 * A preflop decision as the Sims screen's node.
 * d: { path, seats: [pos], actor (seat index), names: [name] (optional), bb: chips in a big blind,
 *      state: the table at the decision, in chips (detail "table" of nash),
 *      acts: [{ token, kind: allin|raise|call|check|fold, amount (bb, raise-to), frequency, strategy[169] (server
 *              order), ev[169] (the solve's unit) }],
 *      reach[169], eq[169] | null, eqr[169] | null, icmUnits (nash's `icm_units`: what writes the EVs as CSTE in bb; without it they stay in `unit`, the
 *      symbol of nash's `unit`), locked, reachedText,
 *      unsolved[169] | null: 1 for a hand without a strategy here }
 * @param {PreflopInput} d
 */
export function preflopNode(d) {
  const st = d.state;
  const chip = d.bb || 1;
  const actor = d.actor;
  const pos = d.seats;
  /** @type {Record<string, number>} */
  const behind = {};
  pos.forEach((p, i) => { behind[p] = st.stacks[i] / chip; });
  const toCall = (st.to_call || 0) / chip;
  const live = pos.map((_, k) => (actor + k) % pos.length).filter((i) => !st.folded[i]);
  const scale = d.icmUnits?.cste_bb_per_ev ?? 1;
  const actions = orderActions(d.acts.map((a) => ({
    kind: a.kind, size: a.kind === 'allin' ? 1e9 : a.amount ?? 0, token: a.token,
    label: preflopLabel(a), short: preflopLabel(a).replace(/ .*/, ''), freq: a.frequency ?? null,
    ev: a.evAvg != null ? a.evAvg * scale : null, locked: !!a.locked,
  })));
  /** @type {Record<string, import('./simsmodel.js').Cell>} */
  const cells = {};
  for (let k = 0; k < 169; k++) {
    const w = Array.isArray(d.reach) ? d.reach[k] : 1;
    if (!(w > 0)) continue;
    const strategy = d.acts.map((a) => a.strategy?.[k] ?? 0);
    const actionEv = d.acts.map((a) => { const x = a.ev?.[k]; return x != null && Number.isFinite(x) ? x * scale : null; });
    const ev = actionEv.some((x) => x != null) ? strategy.reduce((sum, s, i) => sum + s * (actionEv[i] ?? 0), 0) : null;
    const cls = CLASS_NAMES[k];
    cells[cls] = { cls, combos: w * combosOf(k), share: w, strategy, ev, equity: d.eq?.[k] ?? null, eqr: d.eqr?.[k] ?? null, actionEv, ...(d.unsolved?.[k] ? { unsolved: true } : {}) };
  }
  const combos = Object.values(cells).reduce((s, c) => s + c.combos, 0);
  return {
    type: /** @type {const} */ ('decision'), path: d.path, street: 'preflop', board: [],
    shown: d.shown ?? null, aboutEqual: d.shown?.quality?.about_equal_ev != null ? d.shown.quality.about_equal_ev * scale : null,
    actorKey: pos[actor], actor: pos[actor], actorIndex: actor, other: null, name: d.names?.[actor] || '',
    pot: st.pot / chip, potStart: st.pot / chip, toCall, behind,
    stacks: live.map((i) => [pos[i], st.stacks[i] / chip]), spr: null,
    actions, cells, hands: [], values: {}, combos,
    evWords: evWordsOf(d.icmUnits, d.unit, chip), locked: !!d.locked, reachedText: d.reachedText || '',
    // The players still to act after this decision (the dashed cards of the strip).
    pending: st.still_to_act.map((i) => pos[i]),
    seats: pos, state: st,
  };
}

/**
 * The hand after an action that ends the preflop: d = { path, seats, bb, state (after the action), street (0
 * preflop, 1+ a flop follows) }. Returns { type: 'terminal', path, end: 'win'|'showdown'|'flop', text, pot, live }.
 * @param {Pick<PreflopInput, 'path' | 'seats' | 'bb' | 'state'>} d
 */
export function preflopEnd(d) {
  const st = d.state;
  const chip = d.bb || 1;
  const live = d.seats.map((p, i) => i).filter((i) => !st.folded[i]);
  const pot = st.pot / chip;
  const out = { type: /** @type {const} */ ('terminal'), path: d.path, street: 'preflop', board: [], pot, live: live.map((i) => d.seats[i]), seats: d.seats, state: st, actions: [], cells: {}, evWords: evWordsOf(null, undefined, chip) };
  if (st.then === 'win') {
    // (What nobody called goes back.)
    const uncalled = Math.max(0, (st.bets?.[live[0]] ?? 0) - Math.max(0, ...(st.bets ?? []).filter((_, i) => i !== live[0])));
    return { ...out, end: 'win', text: `${d.seats[live[0]]} wins ${bb(pot - uncalled / chip)}` };
  }
  if (st.then === 'showdown') return { ...out, end: 'showdown', text: `All-in, pot ${bb(pot)}` };
  return { ...out, end: 'flop', text: `${live.map((i) => d.seats[i]).join(' vs ')}, pot ${bb(pot)}` };
}

/**
 * The strip of a preflop line: line [{ node, token }] (token = the step taken at that node, null at the last).
 * opts: { cur, names: { pos: name }, stacks: { pos: bb at the start of the hand } }.
 * Cards: { kind: 'seat', index, status, pos, stack, name, acts: [{ label, freq, color, token, chosen }] },
 * { kind: 'street', street: 'FLOP', pot, cards: [], empty, index, status } (a flop follows),
 * { kind: 'end', index, status, text }, and { kind: 'next', status: 'next', text: pos } for each player still to act.
 * @param {Array<{ node: PreflopNode, token?: string | null }>} line @param {{ cur?: number, names?: Record<string, string>, stacks?: Record<string, number> }} [options]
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
 *  them, less those with the one card and those with the other; the hand itself was taken off twice.
 *  @param {Weights} range */
export function combosLeft(range) {
  const total = COMBOS.reduce((sum, list, k) => sum + range[k] * list.length, 0);
  // Per card: every suit of a rank is in as many combos of a class.
  const withCard = new Float64Array(13);
  COMBOS.forEach((list, k) => { for (const c of list[0]) withCard[c >> 2] += (range[k] * list.length) / 4; });
  return COMBOS.map(([[x, y]], k) => total - withCard[x >> 2] - withCard[y >> 2] + range[k]);
}

/** How often each class is dealt against the ranges of all the others at once (`ranges`, 169 weights each): the product of what each leaves.
 *  Exact with one; the others' hands do not make room for one another here, which moves an average EV by up to 0.003 bb with three or
 *  four players and 0.01 bb with six (results/preflop_averages_2026-12-26).
 *  @param {Weights[]} ranges */
export const dealtAgainst = (ranges) => ranges.map(combosLeft).reduce((a, b) => a.map((x, k) => x * b[k]));

/** The EV of an action over the classes that take it: per class its reach, how often it takes the action, its combos, and `left` (dealtAgainst;
 *  null where the ranges are not known: by reach alone). null: nobody takes it.
 *  @param {{ ev: ArrayLike<Num>, strategy: Weights, reach?: Weights | null, left?: Weights | null }} options */
export function actionEv({ ev, strategy, reach = null, left = null }) {
  let sum = 0;
  let w = 0;
  for (let k = 0; k < 169; k++) {
    const value = ev[k];
    if (value == null || !Number.isFinite(value)) continue;
    const x = (reach ? reach[k] : 1) * strategy[k] * COMBOS[k].length * (left ? left[k] : 1);
    sum += x * value; w += x;
  }
  return w > 0 ? sum / w : null;
}

/** The nodelock of a preflop decision: '' none, else what it holds ("Raise 40%, the others free"; a range: "Raise by hand"). `labels`: its
 *  actions' names. A frequency lock is on the decision, a nodelocked range on an action.
 *  @param {{ actions?: Array<{ action?: string, locked?: unknown }>, frequency_lock?: { targets: Array<number | null> } | null }} node @param {string[]} [labels] */
export function nodelockText(node, labels = []) {
  /** @param {number} i */
  const name = (i) => labels[i] || node.actions?.[i]?.action || '';
  const hands = (node?.actions || []).map((a, i) => (a.locked ? `${name(i)} by hand` : '')).filter(Boolean);
  const targets = node?.frequency_lock?.targets || [];
  const want = targets.map((t, i) => (t == null ? '' : `${name(i)} ${Math.round(t * 1000) / 10}%`)).filter(Boolean);
  const free = want.length && want.length < targets.length ? ['the others free'] : [];
  return [...hands, ...want, ...free].join(', ');
}

/** The pressure colour: 0 cream (no pressure) .. 1 the raise red (risk premium 25% and more). @param {number} t */
export function pressureColor(t) {
  const x = Math.max(0, Math.min(1, t));
  const a = [246, 243, 236], b = [218, 144, 131];
  return `rgb(${a.map((v, k) => Math.round(v + (b[k] - v) * x)).join(',')})`;
}

/**
 * The ICM pressure matrix of a table: rows = the player calling, columns = the player all-in (HRC's bubble factor grid).
 * { seats, stacksBb, bf: [[]], rp: [[]] (percent), actor (seat index or null) } →
 * [{ pos, stack, actor, cells: [null | { rp, bf, text, sub, heat, tip }] }].
 * @param {{ seats: string[], stacksBb?: number[], bf?: Array<Num[]>, rp?: Array<Num[]>, actor?: number | null }} options
 */
export function pressureRows({ seats, stacksBb = [], bf = [], rp = [], actor = null }) {
  return seats.map((p, i) => ({
    pos: p, stack: stacksBb[i], actor: i === actor,
    cells: seats.map((q, j) => {
      const r = rp[i]?.[j];
      const f = bf[i]?.[j];
      if (i === j || f == null) return null;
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
 * @param {{ has(path: string): boolean }} nodes @param {string[]} prefixes @param {string} path
 */
export function lastEdge(nodes, prefixes, path) {
  const parent = prefixes.slice(0, -1).reverse().find((p) => nodes.has(p));
  if (!parent) return null;
  return { parent, action: path.slice(parent === '[]' ? 1 : parent.length + 1, -1) };
}
