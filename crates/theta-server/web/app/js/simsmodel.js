// theta app: the Sims screen's model (the redesign's Study board: one screen for the whole hand). No DOM and no
// imports but problem.js, so tests run it in plain node (crates/theta-server/tests/sims_model.rs).
//
//   bb(x), pct(f), signed(x)              amounts with their unit and no space ("1.2bb", "0.125bb"), frequencies
//                                          ("43.5%", "<0.1%"), EVs with a sign ("−0.27bb")
//   ACTION_COLORS, orderActions(list)      actions most aggressive first with their colours (the app's action palette)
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

import { setView, viewNow } from './answerunit.js';
import { weakerSide } from './problem.js';
import { ruleWords } from './stoprule.js';

export const RANKS = 'AKQJT98765432';
export const SUITS = { s: ['♠', '#1F1F1F'], h: ['♥', '#C8102E'], d: ['♦', '#0057B8'], c: ['♣', '#00843D'] };

/** The 169 classes, row by row: AA AKs AQs ... (pairs on the diagonal, suited above, offsuit below). */
export const CLASS_NAMES = (() => {
  const out = [];
  for (let r = 0; r < 13; r++) for (let c = 0; c < 13; c++) {
    out.push(r === c ? RANKS[r] + RANKS[r] : r < c ? `${RANKS[r]}${RANKS[c]}s` : `${RANKS[c]}${RANKS[r]}o`);
  }
  return out;
})();

/** A combo's class: "AhKh" → "AKs", "7d7c" → "77". */
export function classOf(combo) {
  const a = combo[0].toUpperCase(), b = combo[2].toUpperCase();
  if (a === b) return a + b;
  const [hi, lo] = RANKS.indexOf(a) < RANKS.indexOf(b) ? [a, b] : [b, a];
  return `${hi}${lo}${combo[1] === combo[3] ? 's' : 'o'}`;
}

/** Combos of a class the board leaves: AA on Ks7d2c 6, AKs 3, AKo 9 ... */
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

const trim = (x, d) => {
  const s = (Math.round(x * 10 ** d) / 10 ** d).toFixed(d);
  return s.includes('.') ? s.replace(/0+$/, '').replace(/\.$/, '') : s;
};
// The unit of the amounts on screen: big blinds, or for a file solved in chips "chips" (2500 at a big blind of 100 is no 2500bb).
// Answers are in it when they come from api.js (answerunit.js).
export const setAmountUnit = (unit = 'bb', { big = 1, payouts = false } = {}) => setView({ unit, big, payouts });
export const amountUnit = () => viewNow().unit;
export const unitSuffix = () => (amountUnit() === 'bb' ? 'bb' : ` ${amountUnit()}`);
/** The number of such a text alone. */
export const bare = (text) => String(text).replace(/(bb| chips)$/, '');
/** How much a hand of postflop_node counts in an average of EVs or equities: how often it is dealt there, its reach x the opponent's combos it
 *  leaves. (A frequency's average goes by the reach, `weight`.) */
export const dealtOf = (hand) => hand.ev_weight ?? hand.weight;
/** The big blind of a saved request in chips, null for one in big blinds (or that does not say it). */
export const chipsABlind = (spot) => { const x = Number(spot?.big_blind); return x > 0 && x !== 1 ? x : null; };
/** An amount in big blinds, no space: 1.22 → "1.22bb", 37.7 → "37.7bb", 0.125 → "0.125bb", 40 → "40bb". */
export function bb(x, unit = unitSuffix()) {
  if (x == null || !Number.isFinite(x)) return '–';
  const a = Math.abs(x);
  return `${x < 0 ? '−' : ''}${trim(a, a > 0 && a < 1 ? 3 : 2)}${unit}`;
}
/** An EV with its sign: +1.37bb, −0.27bb, 0bb. */
export function signed(x, d = 2) {
  if (x == null || !Number.isFinite(x)) return '–';
  const r = Math.round(x * 10 ** d) / 10 ** d;
  return `${r > 0 ? '+' : r < 0 ? '−' : ''}${Math.abs(r).toFixed(d)}${unitSuffix()}`;
}
/** A frequency 0..1 as the strip and the panels write it: "43.5%", "<0.1%", "0%". */
export function pct(f, d = 1) {
  if (f == null || !Number.isFinite(f)) return '–';
  const p = f * 100;
  if (p > 0 && p < 0.05) return '<0.1%';
  return `${trim(p, d)}%`;
}

export const ACTION_COLORS = { allin: '#6616BB', raise: ['#B0574A', '#C9705F', '#DA9083', '#E4ABA0', '#ECC3BA', '#F2D6CF'], call: '#A5C9A2', fold: '#6DA2C0' };

/** Readable ink on an action colour. */
export function inkOn(color) {
  const c = String(color).replace('#', '');
  const lin = (x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4);
  const [r, g, b] = [0, 2, 4].map((i) => lin(parseInt(c.slice(i, i + 2), 16) / 255));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.28 ? '#141414' : '#FFFFFF';
}

/**
 * Actions most aggressive first: all-in, bets and raises big to small, call / check, fold. Each input
 * { kind: 'allin'|'bet'|'raise'|'call'|'check'|'fold', size (bigger = bigger) }; the output keeps every field and
 * adds index (the original position), color and ink.
 */
export function orderActions(list) {
  const rows = list.map((a, index) => ({ ...a, index }));
  const sized = rows.filter((a) => a.kind === 'bet' || a.kind === 'raise').sort((x, y) => (y.size ?? 0) - (x.size ?? 0));
  sized.forEach((a, i) => { a.color = ACTION_COLORS.raise[Math.min(i, ACTION_COLORS.raise.length - 1)]; });
  for (const a of rows) {
    if (a.kind === 'allin') a.color = ACTION_COLORS.allin;
    else if (a.kind === 'call' || a.kind === 'check') a.color = ACTION_COLORS.call;
    else if (a.kind === 'fold') a.color = ACTION_COLORS.fold;
    else if (!a.color) a.color = '#9AA0A6';
    a.ink = inkOn(a.color);
  }
  const rank = (a) => (a.kind === 'allin' ? 0 : a.kind === 'bet' || a.kind === 'raise' ? 1 : a.kind === 'call' || a.kind === 'check' ? 3 : 4);
  return rows.sort((x, y) => rank(x) - rank(y) || (y.size ?? 0) - (x.size ?? 0));
}

/**
 * A postflop action as theta writes it: bets bNN (amount), raises rNN (raise to, the street total `street_to`; NN = the raise as % of the pot
 * after calling, Pio's convention, which postflop_node's pct_pot already is), all-in with the chips behind.
 */
export function postflopLabel(a, behind = null) {
  if (a.action === 'fold') return 'Fold';
  if (a.action === 'check') return 'Check';
  if (a.action === 'call') return `Call ${bb(a.amount)}`;
  if (a.allin) return `All-in ${bb(behind ?? a.to ?? a.amount)}`;
  if (a.action === 'bet') return `b${Math.round(a.pct_pot)} (${bb(a.amount)})`;
  if (a.action === 'raise') return `r${Math.round(a.pct_pot)} (${bb(a.street_to ?? a.to ?? a.amount)})`;
  return a.label || a.action;
}
/** The short form of the same label (the grid's legend chips, the combo table's columns): b20, r33, All-in. */
export function postflopShort(a) {
  if (a.allin) return 'All-in';
  if (a.action === 'bet') return `b${Math.round(a.pct_pot)}`;
  if (a.action === 'raise') return `r${Math.round(a.pct_pot)}`;
  return { fold: 'Fold', check: 'Check', call: 'Call' }[a.action] || a.action;
}

/** "r:0:c:b1.22:c:4h" → ['c', 'b1.22', 'c', '4h'] (the steps after the root). */
export function postflopSteps(path) {
  const t = String(path || 'r:0').split(':');
  return t[0] === 'r' ? t.slice(2) : t;
}
export const isCard = (tok) => /^[2-9TJQKA][shdc]$/.test(tok);
export const streetOf = (n) => (n <= 3 ? 'flop' : n === 4 ? 'turn' : 'river');
export function cardText(id) {
  const r = id[0].toUpperCase();
  return { t: (r === 'T' ? '10' : r) + SUITS[id[1].toLowerCase()][0], color: SUITS[id[1].toLowerCase()][1] };
}
export const boardCards = (board) => (String(board || '').match(/[2-9TJQKA][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());

/** A number with at most `d` decimals, trailing zeros dropped (1 -> "1", 0.625 -> "0.63"). */
const num = (x, d = 2) => (x == null || !Number.isFinite(x) ? '–' : String(Math.round(x * 10 ** d) / 10 ** d));

/** Default mode's accuracy target (% of the pot) when the form leaves it blank, as the server's (theta-study
 * mode::default_accuracy_pct): 0.05 on a flop (the owner 2026-12-20, results/flop_target_2026-12-20), 0.5 on a turn or
 * river. */
export const FLOP_ACCURACY_PCT = 0.05;
export const HOME_ACCURACY_PCT = 0.5;
/** Default mode's iteration cap when the form leaves it blank, as the server's (theta-study
 * mode::default_max_iterations): 2000 on a flop, 1200 on a turn or river (the owner 2026-12-20). */
export const FLOP_MAX_ITERATIONS = 2000;
export const HOME_MAX_ITERATIONS = 1200;
export function defaultMaxIterations(board) {
  const cards = String(board || '').replace(/\s+/g, '').length / 2;
  return cards <= 3 ? FLOP_MAX_ITERATIONS : HOME_MAX_ITERATIONS;
}
export function defaultAccuracyPct(board) {
  const cards = String(board || '').replace(/\s+/g, '').length / 2;
  return cards <= 3 ? FLOP_ACCURACY_PCT : HOME_ACCURACY_PCT;
}

/**
 * How a postflop_solve answer stopped, for the status: { label: 'Settled' | 'Target', tip, kind } or null (a limit,
 * a cancel, or an answer without a run: the Unsettled / Unstable badges and the accuracy text say those).
 * Settled: the early stop (settle "early", run.stopped_by "settled"): the street's first decisions stopped moving
 * with exploitability under the floor, before the target. Target: the accuracy target reached (kind 'moving' when
 * the early check saw the first decisions still move more than its band: shown amber). The tooltip has the numbers
 * only.
 */
export function stopLabel(r) {
  const run = r?.run;
  if (!run || run.cancelled) return null;
  const by = run.stopped_by || r?.accuracy?.stopped_by || (run.converged ? 'target' : null);
  const st = run.settle || null;
  const reached = r?.exploitability_pct ?? r?.accuracy?.exploitability_pct ?? null;
  const target = run.target_exploitability_pct ?? r?.accuracy?.target_pct ?? null;
  const moved = st?.movement_pp != null ? `Moved ${num(st.movement_pp, 1)} pts\nBand ${num(st.band_pp, 1)} pts` : null;
  const parts = (xs) => xs.filter(Boolean).join('\n');
  if (by === 'settled') {
    return { label: 'Settled', kind: 'settled',
      tip: parts([moved, `${num(reached, 2)}% of the pot on average`, weakerSide(r)?.text, st?.floor_pct != null ? `Floor ${num(st.floor_pct)}%` : null, target != null ? `Target ${num(target)}%${ruleWords(run.accuracy_of)}` : null, `${num(run.iterations, 0)} it`]) };
  }
  if (by === 'target') {
    // Still moving: the early check ran and the first decisions moved more than its band at the target (amber).
    const moving = !!st?.early && st.settled === false && st.movement_pp != null && st.movement_pp > st.band_pp;
    return { label: 'Target', kind: moving ? 'moving' : 'target',
      tip: parts([`${num(reached, 2)}% of the pot on average`, weakerSide(r)?.text, target != null ? `Target ${num(target)}%${ruleWords(run.accuracy_of)}` : null, st?.early ? moved : null, `${num(run.iterations, 0)} it`]) };
  }
  return null;
}

/**
 * Chips each player had put in since the root when the current street started: a Pio path's bets (b4.125) are totals
 * since the root, and a street ends with both at the last one.
 */
export function streetStart(path) {
  const steps = String(path || '').split(':');
  let last = 0;
  let start = 0;
  for (const s of steps) {
    if (isCard(s)) start = last;
    else if (/^b[\d.]+$/.test(s)) last = Number(s.slice(1)) / viewNow().per; // (the line is in the solver's chips)
  }
  return start;
}

/**
 * A postflop_node answer (with hands) as the screen draws it.
 * ctx: { pos: { oop: 'BB', ip: 'BTN' } (or OOP / IP), stack (effective stack at the root), pot0 (the root's pot) }.
 * Returns { type, path, actorKey, actor, other, board, street, pot, potStart, toCall, stacks: [[pos, behind]], spr,
 *           actions (ordered, with label, short, freq, ev, token, color), cells: { AKs: {...} }, hands, range values }.
 */
export function postflopNode(raw, ctx) {
  const pos = ctx.pos || { oop: 'OOP', ip: 'IP' };
  const board = boardCards(raw.board);
  const out = { type: raw.type, path: raw.path, board, street: streetOf(board.length), raw };
  if (raw.type !== 'decision') {
    out.cards = raw.cards || [];
    return out;
  }
  const actorKey = raw.player === 'OOP' ? 'oop' : 'ip';
  const otherKey = actorKey === 'oop' ? 'ip' : 'oop';
  const inv = raw.invested || { oop: 0, ip: 0 };
  // `invested` counts from the solve's root, so what each put in before this street comes off the path.
  const before = streetStart(raw.path);
  const potRoot = raw.pot - (inv.oop || 0) - (inv.ip || 0);
  const potStart = potRoot + 2 * before;
  const behind = { oop: ctx.stack - (inv.oop || 0), ip: ctx.stack - (inv.ip || 0) };
  const eff = ctx.stack - before; // the effective stack when the street started
  Object.assign(out, {
    actorKey, otherKey, actor: pos[actorKey], other: pos[otherKey],
    pot: raw.pot, potStart, toCall: raw.to_call || 0, locked: !!raw.locked,
    behind, stacks: [[pos[actorKey], behind[actorKey]], [pos[otherKey], behind[otherKey]]],
    spr: potStart > 0 ? eff / potStart : null,
  });
  // An all-in: the server says so, or a bet or raise leaves under a chip and a tenth of the stack behind (an older
  // server compared whole-chip trees with the asked stack: 37 of 37.71 read "b607"; a saved file may still say so).
  const jam = (a) => !!a.allin || ((a.action === 'bet' || a.action === 'raise') && Number.isFinite(a.amount) && a.amount >= Math.max(behind[actorKey] - 1, 0.9 * behind[actorKey]));
  out.actions = orderActions((raw.actions || []).map((x) => (!x.allin && jam(x) ? { ...x, allin: true } : x)).map((a) => ({
    kind: a.allin ? 'allin' : a.action, size: a.to ?? a.amount ?? 0, token: a.token,
    label: postflopLabel(a, behind[actorKey]), short: postflopShort(a), freq: a.frequency, ev: a.ev, raw: a,
  })));
  const mine = raw.players?.[actorKey] || {};
  const theirs = raw.players?.[otherKey] || {};
  out.values = { [actorKey]: { ...(mine.values || {}), combos: mine.combos }, [otherKey]: { ...(theirs.values || {}), combos: theirs.combos } };
  out.cells = {};
  for (const [cls, c] of Object.entries(raw.grid || {})) {
    if (!(c.combos > 0)) continue;
    out.cells[cls] = { cls, combos: c.combos, strategy: c.strategy || [], ev: c.ev, equity: c.equity, eqr: c.eqr, actionEv: c.action_ev || [], share: c.combos / Math.max(1, unblocked(cls, board)) };
  }
  out.hands = (raw.hands || []).filter((x) => x.weight > 0).map((x) => ({ combo: x.hand, cls: classOf(x.hand), weight: x.weight, strategy: x.strategy || [], ev: x.ev, equity: x.equity, eqr: x.eqr, actionEv: x.action_ev || [] }));
  out.combos = Object.values(out.cells).reduce((s, c) => s + c.combos, 0);
  return out;
}

/**
 * The decision strip of a line: `line` is the nodes along it ({ node, token }: token = the step taken from that node,
 * null at the last one). Returns cards { kind: 'street'|'seat'|'end', status: 'past'|'cur'|'next', ... } in order:
 * a street card (FLOP / TURN / RIVER: board, pot) before each street's first decision, one seat card per decision
 * (position, stack behind, every action with its frequency, the one taken marked), and after the current node a
 * dashed card for what comes next (the next street, or "to act").
 */
export function stripCards(line, { cur = line.length - 1, pos = { oop: 'OOP', ip: 'IP' } } = {}) {
  const cards = [];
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
    if (n.type !== 'decision') { cards.push({ kind: 'end', index: i, status, text: step.text || 'Hand over' }); return; }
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
 */
export function groupFolds(cards, open = new Set()) {
  const out = [];
  let run = [];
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

/** The heat colour of a number shown in the cells (EV, Equity, EQR views), 0..1 → light grey-green to green. */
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
 */
export function cellView(cell, actions, opts = {}) {
  if (!cell) return { inRange: false, parts: [], bars: [], fill: 0, num: '', ink: '#9A9A9A' };
  const parts = actions.map((a) => ({ color: a.color, flex: (cell.strategy[a.index] || 0) * 100 })).filter((p) => p.flex > 0.05);
  const bars = opts.layout === 'horiz' && opts.combos?.length
    ? opts.combos.map((c) => actions.map((a) => ({ color: a.color, flex: (c.strategy[a.index] || 0) * 100 })).filter((p) => p.flex > 0.05))
    : [];
  const fill = opts.height === 'range' ? Math.max(6, Math.min(100, (cell.share ?? 1) * 100)) : 100;
  const v = opts.view;
  const num = v === 'ev' ? (cell.ev == null ? '' : (Math.round(cell.ev * 100) / 100).toFixed(2).replace('-', '−').replace(/^−0\.00$/, '0.00'))
    : v === 'equity' ? (cell.equity == null ? '' : (cell.equity * 100).toFixed(1))
      : v === 'eqr' ? (cell.eqr == null || !(cell.equity > 0) ? '' : (cell.eqr * 100).toFixed(0))
        : '';
  // Dark ink on light fills; white on the darker aggressive colours when they fill most of the cell.
  const top = parts[0];
  const ink = top && top.flex > 50 && inkOn(top.color) === '#FFFFFF' ? '#FFFFFF' : '#141414';
  return { inRange: true, parts, bars, fill, num, ink };
}
