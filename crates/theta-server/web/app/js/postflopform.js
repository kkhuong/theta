// theta app: the Postflop form's data, without the page: its defaults and the one rule by which a spot comes into it
// from elsewhere. No DOM and no imports but the cash games, so tests/study_units.mjs runs it in node.
//
// The rule (spotForm): a spot handed to the form replaces the whole form. What the spot does not give goes back to the
// form's default; nothing is left over from the spot solved before. Only how to solve (accuracy, iterations, threads)
// stays, because it is no part of a spot. Every "open in Postflop" goes through it: Preflop's "Flop after ...", the Sims
// screen's "Study the flop", My hands' "Open in Postflop", a fast pack's spot, a saved tree opened.
//
// Every amount in the form is in big blinds. Sources in chips or dollars are converted here (inBb) and nowhere else.

import { cashGame, capField } from './cashgames.js';

/** The sizes of a fresh form: a single-raised pot. */
export const SRP_SIZES = { bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2 };

/** Our position names, counted back from the BB (the Sims screen names the players by them). */
export const POSITIONS = ['BB', 'SB', 'BTN', 'CO', 'HJ', 'LJ', 'U7', 'U8', 'U9'];

export const DEFAULT_FORM = {
  board: 'Kh7d2c', pot: 6, stack: 97, preset: 'srp',
  oop: 'AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,65s,AKo-ATo,KQo-KJo,QJo',
  ip: 'QQ-22,AQs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,AQo-ATo,KQo-KJo',
  bets: SRP_SIZES.bets, cap: SRP_SIZES.cap, cash: '', rake: '', rakeCap: '', model: 'chip', payouts: '', others: '', behind: '',
  accuracy: '', maxIterations: '', threads: 0, maxBet: '', maxRaises: '', increment: '', minBet: '',
  oopPos: 'BB', ipPos: 'BTN',
  // The bunching effect: how (auto: on, the marginal method), who folded with what ranges (postflop_solve's `bunching`
  // without its method; null: not known), and the folds of the preflop line the spot came from, to switch back to.
  bunching: 'auto', folded: null, lineFolded: null,
  // FGS (payouts as ICM): every seat's stack in preflop order, the big blind last; the players' places in it are their positions.
  table: '', sb: 0.5, ante: '', anteType: 'regular', movingButton: false, deadSb: false,
  // Hands ahead: blank (automatic), a number, or depth rules; and what only a preflop spot sets (3-way depth, next blind level).
  fgsDepth: '', fgsMore: null,
};

/** The kinds of ante, as nash names them. */
export const ANTES = [['regular', 'Every player'], ['bb_blind_first', 'Big blind (blind first)'], ['bb_ante_first', 'Big blind (ante first)']];

/** What a new spot leaves as it was: how to solve, not what. */
const KEPT = ['accuracy', 'accuracyV', 'maxIterations', 'threads'];
const FIELDS = Object.keys(DEFAULT_FORM);

const round = (x) => Math.round(x * 1e4) / 1e4;

/** Chips (or dollars) as big blinds; null for none. */
export const inBb = (chips, bigBlind) => (chips == null || !(bigBlind > 0) ? null : round(chips / bigBlind));

/** The bunching settings: value, label, tooltip. */
export const BUNCHING = [
  ['auto', 'On', 'Marginal: each hand is weighted by how likely the folded players hold none of its cards. About 1.1x the time, CPU and GPU'],
  ['none', 'Off', 'The folded players\' cards are random'],
  ['separable', 'Separable', 'Also the card pairs between the two hands. About 5x the time, CPU only'],
  ['exact', 'Exact', 'A weight for every pair of hands. Turns and rivers'],
];

/** The seats of the 8-max charts, first to act first. */
const CHART_SEATS = ['U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];

/** Folds from Theta's 8-max charts for the form's two positions; null where the charts have no such pot. `threeBet`: the
 *  later seat 3-bet, and the seats behind it, which folded to two raises, are left out (none behind the BB: null). */
export function chartFolds(f, depthBb = null, threeBet = false) {
  const at = [f.oopPos, f.ipPos].map((p) => CHART_SEATS.indexOf(p)).sort((a, b) => a - b);
  if (at[0] < 0 || at[0] === at[1]) return null;
  // The stacks before the flop: what is left and about half the pot.
  const depth = depthBb ?? (Number(f.stack) + Number(f.pot) / 2);
  if (threeBet && at[1] === CHART_SEATS.length - 1) return null;
  return { default: '8max', in_pot: at.map((i) => CHART_SEATS[i]), depth_bb: round(depth), ...(threeBet ? { three_bettor: CHART_SEATS[at[1]] } : {}) };
}

/** Where the form's folds come from: '' (not known), 'line' (given, a preflop line's), 'charts' or 'charts3' (a 3-bet pot's). */
export const foldsFrom = (f) => (!f.folded ? '' : !f.folded.default ? 'line' : f.folded.three_bettor ? 'charts3' : 'charts');

/** The folds of a line on which nobody folded (heads-up), as postflop_solve takes it: off, with that reason. */
export const NOBODY = 'nobody folded';

/** The folded seats of a preflop line as a postflop_solve source: `players` [{ seat, range (text; null: still in) }],
 *  `where` the line. */
export function lineFolds(players, where) {
  if (players.every((p) => p.range == null)) return NOBODY;
  const folded = players.filter((p) => p.range);
  return folded.length ? { folded, read_from: { source: 'preflop line', line: where } } : null;
}

/**
 * The form's folds after one of its two positions changed: the charts follow them, a preflop line's folds are dropped once
 * a seat that folded on it (or, on a line without folds, any other seat) is one of the two in the pot.
 */
export function movePositions(f) {
  const from = foldsFrom(f);
  if (from.startsWith('charts')) f.folded = (from === 'charts3' && chartFolds(f, f.folded.depth_bb, true)) || chartFolds(f, f.folded.depth_bb);
  const line = f.lineFolded;
  if (line && (line === NOBODY || (line.folded || []).some((x) => x.seat === f.oopPos || x.seat === f.ipPos))) {
    if (foldsFrom(f) === 'line') f.folded = null;
    f.lineFolded = null;
  }
}

/** The form's bunching as postflop_solve takes it; undefined: nothing known, the server solves without and says so. */
export function bunchingArg(f) {
  if (f.bunching === 'none') return 'none';
  if (!f.folded) return undefined;
  if (f.folded === NOBODY) return NOBODY;
  return f.bunching && f.bunching !== 'auto' ? { ...f.folded, method: f.bunching } : { ...f.folded, method: 'marginal', by_default: true };
}

/** A solve's `bunching` as form fields (the reverse). */
function bunchingFields(b) {
  if (b === 'none' || b?.method === 'none') return { bunching: 'none' };
  if (b === NOBODY) return { bunching: 'auto', folded: NOBODY, lineFolded: NOBODY };
  if (!b || typeof b !== 'object') return {};
  const { method, by_default: _, ...folded } = b;
  return { bunching: !method || method === 'marginal' ? 'auto' : method, folded, lineFolded: folded.default ? null : folded };
}

/** What a solve used, for its badge: { label, tip } from `run.bunching` (a tree opened: its spot's setting). */
export function bunchingLabel(r) {
  const used = r?.run?.bunching;
  const b = used || (r?.spot && (typeof r.spot.bunching === 'object' && r.spot.bunching ? r.spot.bunching : { method: 'none' }));
  if (!b) return null;
  if (b.method === 'none') return { label: 'No bunching', tip: b.reason ? `Folded cards random: ${b.reason}` : 'Folded cards random' };
  const seats = (b.folded || []).map((x) => (typeof x === 'string' ? x : x.seat)).filter(Boolean);
  const name = { marginal: 'Bunching', separable: 'Bunching, separable', exact: 'Bunching, exact' }[b.method] || 'Bunching';
  return { label: name, tip: [seats.length ? `Folded ${seats.join(' ')}` : null, b.default || b.source === 'default' ? `8-max charts, ${b.depth_bb}bb` : b.line || b.read_from?.line || null].filter(Boolean).join('\n') };
}

/** The form after a spot came in: `spot` holds form fields (null: not given); `form` is the form before it. */
export function spotForm(form, spot) {
  const f = { ...structuredClone(DEFAULT_FORM), board: '' };
  for (const k of KEPT) if (form?.[k] !== undefined) f[k] = form[k];
  for (const [k, v] of Object.entries(spot)) {
    if (!FIELDS.includes(k)) throw new Error(`Postflop form: no field ${k}`);
    if (v != null) f[k] = structuredClone(v);
  }
  if (spot.bets && spot.preset == null) f.preset = null;
  return f;
}

/** The form's rake fields for a rake whose cap is in chips (no cap: blank). */
function rakeFields(rake, bigBlind) {
  if (!rake || !(rake.fraction > 0) || rake.cap === 0) return {};
  return { rake: round(rake.fraction * 100), rakeCap: inBb(capField(rake.cap) || null, bigBlind) };
}

/** The form's bet limits from { max_bet, max_raises_per_street, bet_increment, min_bet } in chips. */
function limitFields(limits, bigBlind) {
  const one = (k) => { const x = limits?.[k]; return Array.isArray(x) ? x[0] : x; };
  return { maxBet: inBb(one('max_bet'), bigBlind), maxRaises: one('max_raises_per_street'), increment: inBb(one('bet_increment'), bigBlind), minBet: inBb(one('min_bet'), bigBlind) };
}

/** The place of a position in a table of `n` in preflop order (the big blind last), -1 for none. `deadSb`: no small blind. */
export function seatOf(position, n, deadSb = false) {
  if (n === 2) return position === 'BB' ? 1 : ['SB', 'BTN'].includes(position) ? 0 : -1;
  const back = POSITIONS.filter((p) => !(deadSb && p === 'SB')).indexOf(position);
  return back < 0 ? -1 : n - 1 - back;
}

/** The position of a place in a table of `n`, null for one without a name here. */
export const positionOf = (seat, n, deadSb = false) => POSITIONS.find((p) => (n > 2 || p !== 'BTN') && seatOf(p, n, deadSb) === seat && seat >= 0) || null;

/**
 * The equity model for the form: ICM or FGS without bounties. ICM comes with its payouts and the stacks: `others` is
 * every other stack at the table, `behind` the two players' own (out of position first), in chips. FGS comes with the
 * seating: `table` = { stacks, seats: [oop, ip], small_blind, ante, ante_type, moving_button, deadSb, straddle } in chips, stacks in
 * preflop order. `note` says what the form cannot hold.
 */
function modelFields(equity, others, behind, bigBlind, table = null) {
  if (!equity || equity.model === 'chip_ev') return {};
  const fgs = equity.model === 'fgs';
  if (!(fgs || equity.model === 'icm') || equity.bounty || equity.other_stacks?.length) return { note: 'chip EV: this form has no bounties, satellites or other tables' };
  const list = (xs) => xs.map((x) => inBb(x, bigBlind)).join(', ');
  const payouts = equity.payouts.join(', ');
  if (!fgs) return { model: 'icm', payouts, others: list((others || []).filter((x) => x > 0)), behind: behind ? list(behind) : null };
  if (!table) return { note: 'chip EV: this FGS spot does not say who sits where' };
  if (table.straddle && table.straddle !== 'off') return { note: 'chip EV: this form has no straddle for the next hands of FGS' };
  const n = table.stacks.length;
  const [oopPos, ipPos] = table.seats.map((i) => positionOf(i, n, table.deadSb));
  if (!oopPos || !ipPos) return { note: 'chip EV: this form has no name for a seat of this FGS spot' };
  const level = equity.next_level;
  const more = {
    ...(equity.depth_3way != null ? { depth_3way: equity.depth_3way } : {}),
    ...(level ? { next_level: { at_depth: level.at_depth, big_blind: inBb(level.big_blind, bigBlind), small_blind: inBb(level.small_blind, bigBlind), ante: inBb(level.ante || 0, bigBlind) } } : {}),
  };
  const rules = equity.depth_rules && equity.depth_rules !== 'auto' ? equity.depth_rules : '';
  return {
    model: 'fgs', payouts, table: list(table.stacks), oopPos, ipPos, deadSb: !!table.deadSb, movingButton: !!table.moving_button,
    sb: inBb(table.small_blind ?? bigBlind / 2, bigBlind), ante: inBb(table.ante || 0, bigBlind) || '', anteType: table.ante_type || 'regular',
    fgsDepth: equity.depth_rules ? rules : equity.depth ?? '', fgsMore: Object.keys(more).length ? more : null,
  };
}

/** The seating of a postflop_solve request, as modelFields takes it: its table_stacks, or a heads-up table. */
function tableOf(s) {
  const t = s.table || {};
  const blinds = { small_blind: t.small_blind, ante: t.ante, ante_type: t.ante_type, moving_button: t.moving_button };
  if (t.table_stacks && t.seats) {
    const n = t.table_stacks.length;
    // The last seat but one in position on the flop: the button, after a dead small blind.
    const deadSb = n > 2 && t.seats[1] === n - 2;
    return { stacks: t.table_stacks, seats: t.seats, deadSb, ...blinds };
  }
  if ((t.other_stacks || []).some((x) => x > 0)) return null;
  const [oop, ip] = t.stacks || [s.stack, s.stack];
  return { stacks: [ip, oop], seats: [1, 0], deadSb: false, ...blinds };
}

/**
 * The flop spot after a preflop line, as form fields. `args`: the nash request solved (chips); pot, behind ([oop, ip])
 * and others in chips after the line; the ranges as text; the two seats' names; `folded` the line's folds (lineFolds).
 * `table`: every seat's chips after the line (preflop order) and `seats` the two players' places in it, for FGS.
 */
export function flopSpotFields({ args, pot, behind, others = [], table = null, seats = null, oop, ip, oopSeat, ipSeat, folded = null }) {
  const bb = args.big_blind;
  const { note = null, ...model } = modelFields(args.equity, others, behind, bb, table && seats
    ? { stacks: table, seats, deadSb: !!args.skip_sb, small_blind: args.small_blind, ante: args.ante, ante_type: args.ante_type, moving_button: args.moving_button, straddle: args.straddle } : null);
  const seat = (p) => (POSITIONS.includes(p) ? p : null);
  // The limits after the flop: the solve's own postflop tree's, else the preflop tree's.
  const limits = Object.fromEntries(['max_bet', 'max_raises_per_street', 'bet_increment', 'min_bet'].map((k) => [k, args.postflop?.[`postflop_${k}`] ?? args.tree?.[k]]));
  return {
    note,
    fields: {
      pot: inBb(pot, bb), stack: inBb(Math.min(...behind), bb), oop, ip, oopPos: seat(oopSeat), ipPos: seat(ipSeat),
      folded, lineFolded: folded,
      ...rakeFields(args.equity?.rake, bb), ...limitFields(limits, bb), ...model,
    },
  };
}

/** The size text of the form for a street's bets or raises as postflop_solve takes them (text, list or lists by level). */
function sizeText(x) {
  if (x == null) return '';
  if (!Array.isArray(x)) return String(x);
  return x.some(Array.isArray) ? x.map((level) => [].concat(level).join(',')).join(' | ') : x.join(',');
}

/** A postflop_solve request (a saved tree's, a pack's, a review's; its chips at `bigBlind` a big blind) as form fields. */
export function solveSpotFields(s, bigBlind = 1) {
  // FGS posts the next hands' blinds, and the form's big blind is 1: such a request is in its own big blinds (default a
  // tenth of the pot, as the server's).
  const fgs = s.equity?.model === 'fgs';
  if (fgs) bigBlind = s.table?.big_blind || s.pot / 10;
  const { note = null, ...model } = modelFields(s.equity, s.table?.other_stacks, s.table?.stacks, bigBlind, fgs ? tableOf(s) : null);
  const text = (r) => (typeof r === 'string' ? r : null);
  return {
    note,
    fields: {
      board: s.board == null ? null : String(s.board).replace(/\s+/g, ''), pot: inBb(s.pot, bigBlind), stack: inBb(s.stack, bigBlind), oop: text(s.oop_range), ip: text(s.ip_range),
      bets: s.bets ? Object.fromEntries(['flop', 'turn', 'river'].map((st) => [st, [sizeText(s.bets[st]?.bet), sizeText(s.bets[st]?.raise)]])) : null,
      ...bunchingFields(s.bunching), cap: s.cap, ...rakeFields(s.rake || s.equity?.rake, bigBlind), ...limitFields(s.caps, bigBlind), ...model,
    },
  };
}

/** The number in a form field, null when blank. */
const numberIn = (x) => (x === '' || x == null || !Number.isFinite(Number(x)) ? null : Number(x));
const numbersIn = (text) => String(text ?? '').split(/[,\s]+/).filter(Boolean).map(Number);

/** Rake, bet limits and the payout model of a form as postflop_solve takes them. A cash game's dollars become big blinds here. */
export function limitArgs(f) {
  const game = f.cash ? cashGame(f.cash) : null;
  if (f.cash && !game) throw new Error(`Unknown cash game ${f.cash}.`);
  const dollars = (x) => (game ? inBb(x, game.bb) : null);
  const out = {};
  // What the form says wins over the cash game's own; a rake of 0 is no rake.
  const rake = numberIn(f.rake);
  if (rake > 0) out.rake = { fraction: rake / 100, ...(numberIn(f.rakeCap) > 0 ? { cap: numberIn(f.rakeCap) } : {}) };
  else if (rake == null && game) out.rake = { fraction: game.rake.fraction, cap: dollars(game.rake.cap) };
  const caps = {
    max_bet: numberIn(f.maxBet) || dollars(game?.maxBet),
    max_raises_per_street: numberIn(f.maxRaises) >= 0 && numberIn(f.maxRaises) != null ? Math.round(numberIn(f.maxRaises)) : game?.maxRaises,
    bet_increment: numberIn(f.increment) || dollars(game?.increment),
    min_bet: numberIn(f.minBet) || dollars(game?.minBet),
  };
  for (const k of Object.keys(caps)) if (caps[k] == null) delete caps[k];
  if (Object.keys(caps).length) out.caps = caps;
  if (f.model === 'icm') {
    const payouts = numbersIn(f.payouts);
    if (!payouts.length || payouts.some((x) => !(x >= 0))) throw new Error('ICM: enter the payouts.');
    const behind = numbersIn(f.behind);
    if (behind.length && (behind.length !== 2 || behind.some((x) => !(x > 0)))) throw new Error('ICM: give both players\' stacks, out of position first, or leave them blank.');
    if (behind.length && Math.min(...behind) < Number(f.stack) - 1e-9) throw new Error('ICM: a player\'s stack is smaller than the effective stack.');
    out.equity = { model: 'icm', payouts };
    out.table = { ...(behind.length ? { stacks: behind } : {}), other_stacks: numbersIn(f.others) };
  }
  if (f.model === 'fgs') {
    const payouts = numbersIn(f.payouts);
    if (!payouts.length || payouts.some((x) => !(x >= 0))) throw new Error('FGS: enter the payouts.');
    const stacks = numbersIn(f.table);
    const n = stacks.length;
    if (n < 2 || n > 9 || stacks.some((x) => !(x >= 0))) throw new Error('FGS: enter every player\'s stack behind, in preflop order, the big blind last (2 to 9 players).');
    const seats = [f.oopPos, f.ipPos].map((p) => seatOf(p, n, f.deadSb));
    seats.forEach((s, i) => { if (s < 0) throw new Error(`FGS: there is no ${[f.oopPos, f.ipPos][i]} at a table of ${n}${f.deadSb ? ' with a dead small blind' : ''}.`); });
    if (seats[0] === seats[1]) throw new Error('FGS: the two players are in the same seat.');
    if (Math.min(...seats.map((s) => stacks[s])) < Number(f.stack) - 1e-9) throw new Error('FGS: a player\'s stack in the table is smaller than the effective stack.');
    const depth = String(f.fgsDepth ?? '').trim();
    if (depth && !/^\d+$/.test(depth) && !/[,;]/.test(depth)) throw new Error('FGS: hands ahead is a whole number, or blank for automatic.');
    out.equity = { model: 'fgs', payouts, ...(depth ? (/^\d+$/.test(depth) ? { depth: Number(depth) } : { depth_rules: depth }) : {}), ...(f.fgsMore || {}) };
    out.table = {
      table_stacks: stacks, seats, big_blind: 1, small_blind: numberIn(f.sb) ?? 0.5, ante: numberIn(f.ante) ?? 0,
      ...(f.anteType && f.anteType !== 'regular' ? { ante_type: f.anteType } : {}), ...(f.movingButton ? { moving_button: true } : {}),
    };
  }
  return out;
}
