// theta app: the Sims screen's model (the redesign's Study board: one screen for the whole hand). No DOM and no
// imports but problem.js, so tests run it in plain node (crates/theta-server/tests/sims_model.rs).
//
//   bb(x), pct(f), signed(x)              amounts with their unit and no space ("1.2bb", "0.125bb"), frequencies
//                                          ("43.5%", "<0.1%"), EVs with a sign ("−0.27bb")
//   orderActions(list)                     actions most aggressive first with their colours (actions.js)
//   postflopLabel(a, behind)               "Check", "Call 1.2bb", "b20 (1.2bb)", "r33 (4bb)", "All-in 37.7bb", "Fold"
//   postflopNode(raw, ctx)                 a postflop_node answer as the screen draws it (actor by position, pot, SPR,
//                                          every player's stack behind, ordered actions, 169 cells, combos)
//   postflopSteps(path)                    a Pio path ("r:0:c:b1.22:c:4h") as its steps
//   stripCards(line, { cur })              the decision strip: one card per decision or street of the line
//   groupFolds(cards)                      the seats that folded before the action as one card ("U8–CO · Fold ×5")
//   cellView(cell, actions, opts)          one grid cell: parts (vertical / horizontal), fill height, number, ink
//   CLASS_NAMES, classOf(combo)            the 169 hand classes (AA first) and a combo's class
//   unblocked(cls, board)                  combos of a class the board leaves
//   cardText(id)                           "K♠" with its four-colour suit
//   defaultAccuracyPct(board)              the accuracy target a blank form asks for: 0.05 on a flop, 0.5 later
//   defaultMaxIterations(board)            the iteration cap a blank form asks for: 2000 on a flop, 1200 later

import { SOLVER } from './defaults.js';
import { decorate, inkOn } from './actions.js';
import { boardCards } from './boardtext.js';
import { setView, viewNow } from './answerunit.js';
import { weakerSide } from './problem.js';
import { ruleWords } from './stoprule.js';

/** @import { Answers } from '#types/operations' */
/** A number of an answer; "–" stands for none. @typedef {number | null | undefined} Num */
/** A postflop_node answer. @typedef {Answers['postflop_node']} RawNode */
/** How a solve ended. @typedef {import('./problem.js').Accurate & { run?: { cancelled?: boolean, converged?: boolean | null, stopped_by?: string | null, target_exploitability_pct?: number | null, accuracy_of?: string, iterations?: number,
 *  settle?: { early?: boolean, settled?: boolean | null, movement_pp?: number | null, band_pp?: number | null, floor_pct?: number | null } | null } | null,
 *  accuracy?: (import('./problem.js').Accurate['accuracy'] & { target_pct?: number | null }) | null }} Solved */
/** The two seats of a 2-way pot. @typedef {'oop' | 'ip'} Side */
/** What each side is called: its position. @typedef {Record<Side, string>} Pos */
/** An action as an answer or a line has it. @typedef {{ action: string, allin?: boolean, amount?: number | null, to?: number | null, street_to?: number | null, pct_pot?: number | null, label?: string }} RawAction */
/**
 * What a cell or a combo of the grid holds: how often each action (by its place in the answer) and what the hand is worth.
 * @typedef {{ strategy: number[], ev?: Num, equity?: Num, eqr?: Num, actionEv: Num[] }} Played
 * @typedef {Played & { cls: string, combos: number, share: number, unsolved?: boolean }} Cell (unsolved: no strategy, rarespots.js)
 * @typedef {Played & { combo: string, cls: string, weight: number }} Combo
 */
/** An action of a decision as it is drawn. @typedef {{ kind: string, size: number, token: string, label: string, short: string, freq: Num, ev?: Num, raw?: object }} ShownAction */
/** @typedef {import('./actions.js').Decorated<ShownAction>} NodeAction */
/**
 * @typedef {{ path: string, board: string[], street: string, raw: any }} At (any: the answer it was made from, of a 2-way or a 3-way node)
 * @typedef {At & { type: 'decision', actorKey: Side, otherKey: Side, actor: string, other: string, pot: number, potStart: number, toCall: number, locked: boolean, aboutEqual: number | null,
 *   behind: Record<Side, number>, stacks: Array<[string, number]>, spr: Num, actions: NodeAction[], values: Record<Side, Record<string, Num>>,
 *   cells: Record<string, Cell>, hands: Combo[], combos: number, cards?: undefined }} DecisionNode
 * @typedef {At & { type: 'chance' | 'end', cards: string[], actions?: undefined }} OtherNode a card to come, or the end of the hand
 * @typedef {DecisionNode | OtherNode} PostNode
 */
/** A step of a line: the node, what was done there, the pot after it. @typedef {{ node: PostNode, token?: string | null, pot?: number | null, text?: string }} LineStep */
/**
 * The cards of the decision strip.
 * @typedef {{ index: number, status: string }} Placed
 * @typedef {Placed & { kind: 'street', street: string, cards: string[], pot: Num, empty?: boolean, first?: boolean }} StreetCard
 * @typedef {Placed & { kind: 'seat', pos: string, name?: string, stack: number | null, path: string, locked?: boolean, acts: Array<{ label: string, freq: Num, color: string, token: string, chosen: boolean }> }} SeatCard
 * @typedef {Placed & { kind: 'end', text: string }} EndCard
 * @typedef {{ kind: 'next', status: string, text: string }} NextCard
 * @typedef {Placed & { kind: 'folds', from: string, to: string, count: number, freq: number, cards: SeatCard[] }} FoldsCard
 * @typedef {StreetCard | SeatCard | EndCard | NextCard} StripCard
 */

export const RANKS = 'AKQJT98765432';
/** @type {Record<string, [string, string]>} */
export const SUITS = { s: ['♠', '#1F1F1F'], h: ['♥', '#C8102E'], d: ['♦', '#0057B8'], c: ['♣', '#00843D'] };

/** The 169 classes, row by row: AA AKs AQs ... (pairs on the diagonal, suited above, offsuit below). */
export const CLASS_NAMES = (() => {
  const out = [];
  for (let r = 0; r < 13; r++) for (let c = 0; c < 13; c++) {
    out.push(r === c ? RANKS[r] + RANKS[r] : r < c ? `${RANKS[r]}${RANKS[c]}s` : `${RANKS[c]}${RANKS[r]}o`);
  }
  return out;
})();

/** A combo's class: "AhKh" → "AKs", "7d7c" → "77". @param {string} combo */
export function classOf(combo) {
  const a = combo[0].toUpperCase(), b = combo[2].toUpperCase();
  if (a === b) return a + b;
  const [hi, lo] = RANKS.indexOf(a) < RANKS.indexOf(b) ? [a, b] : [b, a];
  return `${hi}${lo}${combo[1] === combo[3] ? 's' : 'o'}`;
}

/** Combos of a class the board leaves: AA on Ks7d2c 6, AKs 3, AKo 9 ... @param {string} cls @param {readonly string[]} [board] */
export function unblocked(cls, board = []) {
  const dead = new Set(board.map((c) => c[0].toUpperCase() + c[1].toLowerCase()));
  const S = 'shdc';
  const a = cls[0], b = cls[1];
  let n = 0;
  for (let x = 0; x < 4; x++) for (let y = 0; y < 4; y++) {
    if (cls.length === 2 && y <= x) continue;
    if (cls[2] === 's' && x !== y) continue;
    if (cls[2] === 'o' && x === y) continue;
    if (!dead.has(a + S[x]) && !dead.has(b + S[y])) n++;
  }
  return n;
}

/** @param {number} x @param {number} d */
const trim = (x, d) => {
  const s = (Math.round(x * 10 ** d) / 10 ** d).toFixed(d);
  return s.includes('.') ? s.replace(/0+$/, '').replace(/\.$/, '') : s;
};
// The unit of the amounts on screen: big blinds, or for a file solved in chips "chips" (2500 at a big blind of 100 is no 2500bb).
// Answers are in it when they come from api.js (answerunit.js).
export const setAmountUnit = (unit = 'bb', { big = 1, payouts = false } = {}) => setView({ unit, big, payouts });
export const amountUnit = () => viewNow().unit;
export const unitSuffix = () => (amountUnit() === 'bb' ? 'bb' : ` ${amountUnit()}`);
/** The number of such a text alone. @param {unknown} text */
export const bare = (text) => String(text).replace(/(bb| chips)$/, '');
/** How much a hand of postflop_node counts in an average of EVs or equities: how often it is dealt there, its reach x the opponent's combos it
 *  leaves. (A frequency's average goes by the reach, `weight`.)
 *  @param {{ ev_weight?: number | null, weight: number }} hand */
export const dealtOf = (hand) => hand.ev_weight ?? hand.weight;
/** The big blind of a saved request in chips, null for one in big blinds (or that does not say it).
 *  @param {{ big_blind?: unknown } | null | undefined} spot */
export const chipsABlind = (spot) => { const x = Number(spot?.big_blind); return x > 0 && x !== 1 ? x : null; };
/** An amount in big blinds, no space: 1.22 → "1.22bb", 37.7 → "37.7bb", 0.125 → "0.125bb", 40 → "40bb". @param {Num} x @param {string} [unit] */
export function bb(x, unit = unitSuffix()) {
  if (x == null || !Number.isFinite(x)) return '–';
  const a = Math.abs(x);
  return `${x < 0 ? '−' : ''}${trim(a, a > 0 && a < 1 ? 3 : 2)}${unit}`;
}
/** An EV with its sign: +1.37bb, −0.27bb, 0bb. @param {Num} x @param {number} [d] */
export function signed(x, d = 2) {
  if (x == null || !Number.isFinite(x)) return '–';
  const r = Math.round(x * 10 ** d) / 10 ** d;
  return `${r > 0 ? '+' : r < 0 ? '−' : ''}${Math.abs(r).toFixed(d)}${unitSuffix()}`;
}
/** A frequency 0..1 as the strip and the panels write it: "43.5%", "<0.1%", "0%". @param {Num} f @param {number} [d] */
export function pct(f, d = 1) {
  if (f == null || !Number.isFinite(f)) return '–';
  const p = f * 100;
  if (p > 0 && p < 0.05) return '<0.1%';
  return `${trim(p, d)}%`;
}

/** Dark and light ink of the Sims screen, on an action's colour. @type {[string, string]} */
const INK = ['#141414', '#FFFFFF'];
/** Actions most aggressive first, with their colours (actions.js), in the Sims screen's ink.
 *  @template {import('./actions.js').Act} A @param {readonly A[]} list */
export const orderActions = (list) => decorate(list, INK);

/**
 * A postflop action as theta writes it: bets bNN (amount), raises rNN (raise to, the street total `street_to`; NN = the raise as % of the pot
 * after calling, Pio's convention, which postflop_node's pct_pot already is), all-in with the chips behind.
 * @param {RawAction} a @param {Num} [behind]
 */
export function postflopLabel(a, behind = null) {
  if (a.action === 'fold') return 'Fold';
  if (a.action === 'check') return 'Check';
  if (a.action === 'call') return `Call ${bb(a.amount)}`;
  if (a.allin) return `All-in ${bb(behind ?? a.to ?? a.amount)}`;
  if (a.action === 'bet') return `b${Math.round(a.pct_pot ?? 0)} (${bb(a.amount)})`;
  if (a.action === 'raise') return `r${Math.round(a.pct_pot ?? 0)} (${bb(a.street_to ?? a.to ?? a.amount)})`;
  return a.label || a.action;
}
/** @type {Record<string, string>} */
const PASSIVE = { fold: 'Fold', check: 'Check', call: 'Call' };
/** The short form of the same label (the grid's legend chips, the combo table's columns): b20, r33, All-in. @param {RawAction} a */
export function postflopShort(a) {
  if (a.allin) return 'All-in';
  if (a.action === 'bet') return `b${Math.round(a.pct_pot ?? 0)}`;
  if (a.action === 'raise') return `r${Math.round(a.pct_pot ?? 0)}`;
  return PASSIVE[a.action] || a.action;
}

/** "r:0:c:b1.22:c:4h" → ['c', 'b1.22', 'c', '4h'] (the steps after the root). @param {string | null | undefined} path */
export function postflopSteps(path) {
  const t = String(path || 'r:0').split(':');
  return t[0] === 'r' ? t.slice(2) : t;
}
/** @param {string} tok */
export const isCard = (tok) => /^[2-9TJQKA][shdc]$/.test(tok);
/** @param {number} n */
export const streetOf = (n) => (n <= 3 ? 'flop' : n === 4 ? 'turn' : 'river');
/** @param {string} id */
export function cardText(id) {
  const r = id[0].toUpperCase();
  return { t: (r === 'T' ? '10' : r) + SUITS[id[1].toLowerCase()][0], color: SUITS[id[1].toLowerCase()][1] };
}

/** A number with at most `d` decimals, trailing zeros dropped (1 -> "1", 0.625 -> "0.63"). @param {Num} x @param {number} [d] */
const num = (x, d = 2) => (x == null || !Number.isFinite(x) ? '–' : String(Math.round(x * 10 ** d) / 10 ** d));

/** Default mode's iteration cap and accuracy target (% of the pot) where the form leaves them blank: the solver's.
 *  @param {string | null | undefined} board */
export function defaultMaxIterations(board) {
  return boardCards(board).length <= 3 ? SOLVER.flopIterations : SOLVER.laterIterations;
}
/** @param {string | null | undefined} board */
export function defaultAccuracyPct(board) {
  return boardCards(board).length <= 3 ? SOLVER.flopAccuracy : SOLVER.laterAccuracy;
}

/**
 * How a postflop_solve answer stopped, for the status: { label: 'Settled' | 'Target', tip, kind } or null (a limit,
 * a cancel, or an answer without a run: the Unsettled / Unstable badges and the accuracy text say those).
 * Settled: the early stop (settle "early", run.stopped_by "settled"): the street's first decisions stopped moving
 * with exploitability under the floor, before the target. Target: the accuracy target reached (kind 'moving' when
 * the early check saw the first decisions still move more than its band: shown amber). The tooltip has the numbers
 * only.
 * @param {Solved | null | undefined} r
 */
export function stopLabel(r) {
  const run = r?.run;
  if (!run || run.cancelled) return null;
  const by = run.stopped_by || r?.accuracy?.stopped_by || (run.converged ? 'target' : null);
  const st = run.settle || null;
  const reached = r?.exploitability_pct ?? r?.accuracy?.exploitability_pct ?? null;
  const target = run.target_exploitability_pct ?? r?.accuracy?.target_pct ?? null;
  const moved = st?.movement_pp != null ? `Moved ${num(st.movement_pp, 1)} pts\nBand ${num(st.band_pp, 1)} pts` : null;
  /** @param {Array<string | null | undefined>} xs */
  const parts = (xs) => xs.filter(Boolean).join('\n');
  if (by === 'settled') {
    return { label: 'Settled', kind: 'settled',
      tip: parts([moved, `${num(reached, 2)}% of the pot on average`, weakerSide(r)?.text, st?.floor_pct != null ? `Floor ${num(st.floor_pct)}%` : null, target != null ? `Target ${num(target)}%${ruleWords(run.accuracy_of)}` : null, `${num(run.iterations, 0)} it`]) };
  }
  if (by === 'target') {
    // Still moving: the early check ran and the first decisions moved more than its band at the target (amber).
    const moving = !!st?.early && st.settled === false && st.movement_pp != null && st.movement_pp > (st.band_pp ?? 0);
    return { label: 'Target', kind: moving ? 'moving' : 'target',
      tip: parts([`${num(reached, 2)}% of the pot on average`, weakerSide(r)?.text, target != null ? `Target ${num(target)}%${ruleWords(run.accuracy_of)}` : null, st?.early ? moved : null, `${num(run.iterations, 0)} it`]) };
  }
  return null;
}

/** An action of a postflop answer as the lists draw it. `behind`: the player's stack. @param {RawAction} a @param {Num} behind */
export const drawnAction = (a, behind) => ({ kind: a.allin ? 'allin' : a.action, size: a.to ?? a.amount ?? 0, label: postflopLabel(a, behind) });

/**
 * A postflop_node answer (with hands) as the screen draws it.
 * ctx: { pos: { oop: 'BB', ip: 'BTN' } (or OOP / IP) }.
 * Returns { type, path, actorKey, actor, other, board, street, pot, potStart, toCall, stacks: [[pos, behind]], spr,
 *           actions (ordered, with label, short, freq, ev, token, color), cells: { AKs: {...} }, hands, range values }.
 * @param {RawNode} raw @param {{ pos?: Pos }} ctx @returns {PostNode}
 */
export function postflopNode(raw, ctx) {
  const pos = ctx.pos || { oop: 'OOP', ip: 'IP' };
  const board = boardCards(raw.board);
  const at = { path: raw.path, board, street: streetOf(board.length), raw };
  if (raw.type !== 'decision') return { ...at, type: raw.type === 'chance' ? 'chance' : 'end', cards: raw.cards || [] };
  /** @type {Side} */
  const actorKey = raw.player === 'OOP' ? 'oop' : 'ip';
  /** @type {Side} */
  const otherKey = actorKey === 'oop' ? 'ip' : 'oop';
  const { behind, pot, pot_start: potStart, spr, players } = /** @type {Required<RawNode>} */ (raw); // (a decision has them all)
  const actions = orderActions((raw.actions || []).map((a) => ({
    ...drawnAction(a, behind[actorKey]), token: a.token, short: postflopShort(a), freq: a.frequency, ev: a.ev, raw: a,
  })));
  /** @param {Side} k */
  const valuesOf = (k) => ({ ...players?.[k]?.values, combos: players?.[k]?.combos });
  /** @type {Record<string, Cell>} */
  const cells = {};
  for (const [cls, c] of Object.entries(raw.grid || {})) {
    if (!(c.combos > 0)) continue;
    cells[cls] = { cls, combos: c.combos, strategy: c.strategy || [], ev: c.ev, equity: c.equity, eqr: c.eqr, actionEv: c.action_ev || [], share: c.combos / Math.max(1, unblocked(cls, board)) };
  }
  const hands = (raw.hands || []).filter((x) => x.weight > 0).map((x) => ({ combo: x.hand, cls: classOf(x.hand), weight: x.weight, strategy: x.strategy || [], ev: x.ev, equity: x.equity, eqr: x.eqr, actionEv: x.action_ev || [] }));
  return {
    ...at, type: 'decision', actorKey, otherKey, actor: pos[actorKey], other: pos[otherKey],
    pot, potStart, toCall: raw.to_call || 0, locked: !!raw.locked, aboutEqual: raw.quality?.about_equal_ev ?? null,
    behind, stacks: [[pos[actorKey], behind[actorKey]], [pos[otherKey], behind[otherKey]]], spr,
    actions, cells, hands, values: { oop: valuesOf('oop'), ip: valuesOf('ip') }, combos: Object.values(cells).reduce((s, c) => s + c.combos, 0),
  };
}

/** What the end of a line says: who wins the pot, or the pot that is shown down. `i`: the end's place on the line. @param {ReadonlyArray<{ node: any, token?: string | null }>} line (any: a node of either page, or its end) @param {number} i */
export function endText(line, i) {
  const own = line[i]?.node;
  if (own?.text) return String(own.text); // (A preflop line says its own: simspremodel.js preflopEnd.)
  const last = line.slice(0, i).reverse().find((s) => s.node.type === 'decision');
  if (!last) return 'Hand over';
  const { node } = last;
  const action = node.actions.find((/** @type {{ token: string }} */ a) => a.token === last.token);
  const left = node.stacks.map((/** @type {[string, number]} */ x) => x[0]).filter((/** @type {string} */ p) => p !== node.actor);
  if (action?.kind === 'fold' && left.length === 1) return `${left[0]} wins ${bb(node.pot - (node.toCall || 0))}`; // (What nobody called goes back.)
  return `Showdown for ${bb(node.pot + (action?.kind === 'call' || action?.kind === 'allin' ? Math.min(node.toCall || 0, node.behind?.[node.actorKey] ?? Infinity) : 0))}`;
}

/**
 * The decision strip of a line: `line` is the nodes along it ({ node, token }: token = the step taken from that node,
 * null at the last one). Returns cards { kind: 'street'|'seat'|'end', status: 'past'|'cur'|'next', ... } in order:
 * a street card (FLOP / TURN / RIVER: board, pot) before each street's first decision, one seat card per decision
 * (position, stack behind, every action with its frequency, the one taken marked), and after the current node a
 * dashed card for what comes next (the next street, or "to act").
 * @param {LineStep[]} line @param {{ cur?: number, pos?: Pos }} [options]
 */
export function stripCards(line, { cur = line.length - 1 } = {}) {
  /** @type {StripCard[]} */
  const cards = [];
  /** @type {string | null} */
  let street = null;
  line.forEach((step, i) => {
    const n = step.node;
    const status = i < cur ? 'past' : i === cur ? 'cur' : 'next';
    if (n.type === 'chance') {
      // A chance node: the street card of the next street, with the card dealt (the step) or an empty slot.
      const next = n.board.length === 3 ? 'TURN' : 'RIVER';
      const dealt = step.token && isCard(step.token) ? step.token : null;
      street = next;
      cards.push({ kind: 'street', street: next, cards: dealt ? [dealt] : [], empty: !dealt, pot: step.pot ?? null, index: i, status });
      return;
    }
    if (n.type !== 'decision') { cards.push({ kind: 'end', index: i, status, text: step.text || endText(line, i) }); return; }
    const s = n.street.toUpperCase();
    if (s !== street) {
      street = s;
      cards.push({ kind: 'street', street: s, cards: s === 'FLOP' ? n.board.slice(0, 3) : s === 'TURN' ? n.board.slice(0, 4) : n.board.slice(0, 5), pot: n.potStart, index: i, status: i <= cur ? 'past' : 'next', first: true });
    }
    cards.push({
      kind: 'seat', index: i, status, pos: n.actor, stack: n.behind[n.actorKey], path: n.path, ...(n.locked ? { locked: true } : {}),
      acts: n.actions.map((a) => ({ label: a.label, freq: a.freq, color: a.color, token: a.token, chosen: step.token === a.token })),
    });
  });
  const last = line[line.length - 1]?.node;
  if (last && cur === line.length - 1 && last.type === 'decision') {
    // What follows the current decision is not chosen yet.
    cards.push({ kind: 'next', status: 'next', text: 'next' });
  }
  return cards;
}

/**
 * The seats that folded one after another before the action, as one card (the owner 2026-12-20: an 8-max line fits at
 * 1280 px): two or more past seat cards in a row whose action taken is a fold become { kind: 'folds', status: 'past',
 * from, to (positions), count, freq (how often they all fold: the product), index (the first), cards (the seats) }.
 * `open` (a set of first indexes) keeps those runs as their seats.
 * @param {StripCard[]} cards @param {Set<number>} [open]
 */
export function groupFolds(cards, open = new Set()) {
  /** @type {Array<StripCard | FoldsCard>} */
  const out = [];
  /** @type {SeatCard[]} */
  let run = [];
  /** @type {(c: StripCard) => c is SeatCard} */
  const isFold = (c) => c.kind === 'seat' && c.status === 'past' && c.acts.some((a) => a.chosen && /^Fold/.test(a.label));
  const flush = () => {
    if (run.length >= 2 && !open.has(run[0].index)) {
      out.push({
        kind: 'folds', status: 'past', from: run[0].pos, to: run[run.length - 1].pos, count: run.length, index: run[0].index,
        freq: run.reduce((p, c) => p * (c.acts.find((a) => a.chosen)?.freq ?? 1), 1), cards: run,
      });
    } else out.push(...run);
    run = [];
  };
  for (const c of cards) {
    if (isFold(c)) run.push(c);
    else { flush(); out.push(c); }
  }
  flush();
  return out;
}

/** The heat colour of a number shown in the cells (EV, Equity, EQR views), 0..1 → light grey-green to green. @param {number} t */
export function heat(t) {
  const a = [234, 244, 236], b = [31, 120, 88];
  const x = Math.max(0, Math.min(1, t));
  return `rgb(${a.map((v, k) => Math.round(v + (b[k] - v) * x)).join(',')})`;
}

/**
 * One grid cell. cell: { strategy[], combos, share, ev, equity, eqr } (null when not in range); actions: the ordered
 * actions (index = the strategy's position). opts: { view: 'ev'|'equity'|'eqr'|'strategy', height: 'norm'|'range',
 * layout: 'vert'|'horiz', combos: [{ strategy[] }] for horizontal }.
 * Returns { inRange, parts: [{ color, flex }], bars: [[{ color, flex }]], fill (0..100), num, ink }.
 * @param {Pick<Cell, 'strategy' | 'ev' | 'equity' | 'eqr' | 'unsolved'> & { share?: number } | null | undefined} cell @param {ReadonlyArray<{ color: string, index: number }>} actions @param {{ view?: string, height?: string, layout?: string, combos?: Array<{ strategy: number[] }> }} [opts]
 */
export function cellView(cell, actions, opts = {}) {
  if (!cell) return { inRange: false, parts: [], /** @type {Array<Array<{ color: string, flex: number }>>} */ bars: [], fill: 0, num: '', ink: '#9A9A9A' };
  // No strategy (cell.unsolved): the page hatches the cell instead of drawing a mix.
  if (cell.unsolved) return { inRange: true, unsolved: true, parts: [], bars: [], fill: 100, num: '', ink: '#5C5C5C' };
  const parts = actions.map((a) => ({ color: a.color, flex: (cell.strategy[a.index] || 0) * 100 })).filter((p) => p.flex > 0.05);
  const bars = opts.layout === 'horiz' && opts.combos?.length
    ? opts.combos.map((c) => actions.map((a) => ({ color: a.color, flex: (c.strategy[a.index] || 0) * 100 })).filter((p) => p.flex > 0.05))
    : [];
  const fill = opts.height === 'range' ? Math.max(6, Math.min(100, (cell.share ?? 1) * 100)) : 100;
  const v = opts.view;
  const num = v === 'ev' ? (cell.ev == null ? '' : (Math.round(cell.ev * 100) / 100).toFixed(2).replace('-', '−').replace(/^−0\.00$/, '0.00'))
    : v === 'equity' ? (cell.equity == null ? '' : (cell.equity * 100).toFixed(1))
      : v === 'eqr' ? (cell.eqr == null || !((cell.equity ?? 0) > 0) ? '' : (cell.eqr * 100).toFixed(0))
        : '';
  // Dark ink on light fills; white on the darker aggressive colours when they fill most of the cell.
  const top = parts[0];
  const ink = top && top.flex > 50 && inkOn(top.color, INK) === INK[1] ? INK[1] : INK[0];
  return { inRange: true, parts, bars, fill, num, ink };
}
