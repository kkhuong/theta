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
import { ANTES, POSITIONS, livePositions, PAYOUT_DEFAULTS, inBb, seatOf, positionOf, equityArgs, equityFields, stacksOf } from './payouts.js';
import { bunchingOff, POSTFLOP_SETTINGS, sizeText } from './postflopsettings.js';
import { defaultsOf, readSettings } from './advancedmodel.js';

export { ANTES, POSITIONS, inBb, seatOf, positionOf };

/** The sizes of a fresh form: a single-raised pot. */
export const SRP_SIZES = { bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2 };

export const DEFAULT_FORM = {
  board: 'Kh7d2c', pot: 6, stack: 97, preset: 'srp',
  oop: 'AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,65s,AKo-ATo,KQo-KJo,QJo',
  ip: 'QQ-22,AQs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,AQo-ATo,KQo-KJo',
  bets: SRP_SIZES.bets, cap: SRP_SIZES.cap, cash: '', rake: '', rakeCap: '',
  accuracy: '', maxIterations: '', threads: 0, maxBet: '', maxRaises: '', increment: '', minBet: '',
  oopPos: 'BB', ipPos: 'BTN',
  // The bunching effect: how (auto: on, the marginal method), who folded with what ranges (postflop_solve's `bunching`
  // without its method; null: not known), and the folds of the preflop line the spot came from, to switch back to.
  bunching: 'auto', folded: null, lineFolded: null, bunchCount: '',
  // The payout model, the seats and stacks (payouts.js).
  ...PAYOUT_DEFAULTS,
  // The Advanced settings (postflopsettings.js).
  ...defaultsOf(POSTFLOP_SETTINGS),
};

/** The form nobody has used yet: its spot is BTN against BB, so the folds are known. */
export const freshForm = () => ({ ...structuredClone(DEFAULT_FORM), folded: chartFolds(DEFAULT_FORM) });

/** What a new spot leaves as it was: how to solve, not what. */
const KEPT = ['accuracy', 'accuracyV', 'maxIterations', 'threads', ...POSTFLOP_SETTINGS.filter((s) => s.how).map((s) => s.key)];
const FIELDS = Object.keys(DEFAULT_FORM);

const round = (x) => Math.round(x * 1e4) / 1e4;

/** The bunching settings: value, label, tooltip. */
export const BUNCHING = [
  ['auto', 'On', 'Marginal: each hand is weighted by how likely the folded players hold none of its cards. About 1.1x the time, CPU and GPU'],
  ['none', 'Off', 'The folded players\' cards are random'],
  ['separable', 'Separable', 'Also the card pairs between the two hands. About 5x the time, CPU only'],
  ['exact', 'Exact', 'A weight for every pair of hands. Turns and rivers; much slower on a turn'],
];

/** The seats of the 8-max charts, first to act first. */
const CHART_SEATS = ['U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];

/** Folds from Theta's 8-max charts for the form's two positions; null where the charts have no such pot. `threeBet`: the
 *  later seat 3-bet, and the seats behind it, which folded to two raises, are left out (none behind the BB: null). */
export function chartFolds(f, depthBb = null, threeBet = false) {
  const players = f.folded?.players;
  const seats = players ? CHART_SEATS.slice(-players) : CHART_SEATS;
  const at = livePositions(f).map((p) => seats.indexOf(p)).sort((a, b) => a - b);
  if (at[0] < 0 || new Set(at).size < at.length || (threeBet && at.length > 2)) return null;
  // The stacks before the flop: what is left (3-way: the most any player has) and an equal share of the pot.
  const depth = depthBb ?? ((f.players ? Math.max(...f.players.map((p) => Number(p.stack) || 0)) : Number(f.stack)) + Number(f.pot) / at.length);
  if (threeBet && at[1] === seats.length - 1) return null;
  return { default: '8max', ...(players ? { players } : {}), in_pot: at.map((i) => seats[i]), depth_bb: round(depth), ...(threeBet ? { three_bettor: seats[at[1]] } : {}) };
}

/** The charts' depth follows the pot and the stacks until it is typed: `before` the fields that changed, as they were. */
export function moveStacks(f, before) {
  if (!foldsFrom(f).startsWith('charts')) return;
  const was = chartFolds({ ...f, ...before }, null, !!f.folded.three_bettor)?.depth_bb;
  const now = chartFolds(f, null, !!f.folded.three_bettor)?.depth_bb;
  if (f.folded.depth_bb === was && now > 0) f.folded = { ...f.folded, depth_bb: now };
}

/** Where the form's folds come from: '' (not known), 'line' (given, a preflop line's), 'charts' or 'charts3' (a 3-bet pot's),
 *  'file' (a line of a saved preflop solve) or 'gtow' (of a saved GTO Wizard tree). */
export const foldsFrom = (f) => (!f.folded ? '' : f.folded.from_preflop ? 'file' : f.folded.from_gtow ? 'gtow' : !f.folded.default ? 'line' : f.folded.three_bettor ? 'charts3' : 'charts');

/** The folds of a line on which nobody folded (heads-up), as postflop_solve takes it: off, with that reason. */
export const NOBODY = 'nobody folded';

/** Whether the form has to ask who folded: bunching is on, and nothing says it. */
export const asksFolds = (f) => (f.bunching || 'auto') !== 'none' && !f.folded && !bunchingOff(f);

/** Who folded and where that comes from, in one line. */
export function foldsText(f) {
  const from = foldsFrom(f);
  if (!from) return 'Who folded is not known';
  if (f.folded === NOBODY) return 'Nobody folded';
  const b = f.folded;
  if (from === 'file' || from === 'gtow') { const x = b.from_preflop || b.from_gtow; return x.file ? `The folds of a line in ${String(x.file).split(/[\\/]/).at(-1)}` : 'Choose the file'; }
  if (from === 'line') return `Folded: ${(b.folded || []).map((x) => x.seat).join(' ')}. Preflop line${b.read_from?.line ? ` ${b.read_from.line}` : ''}`;
  const seats = CHART_SEATS.slice(-(b.players || 8));
  const last = b.three_bettor ? seats.indexOf(b.three_bettor) : seats.length;
  return `Folded: ${seats.filter((s, i) => !b.in_pot.includes(s) && i < last).join(' ') || 'nobody'}. ${b.players && b.players < 8 ? `${b.players}-handed` : '8-max'} charts, ${b.depth_bb}bb`;
}

/** The folded seats of a preflop line as a postflop_solve source: `players` [{ seat, range (text; null: still in) }],
 *  `where` the line. */
export function lineFolds(players, where) {
  if (players.every((p) => p.range == null)) return NOBODY;
  const folded = players.filter((p) => p.range);
  return folded.length ? { folded, read_from: { source: 'preflop line', line: where } } : null;
}

/**
 * The form's folds after one of its two positions changed: the charts follow them, a preflop line's folds are dropped once
 * a seat that folded on it (or, on a line without folds, any other seat) is in the pot.
 */
export function movePositions(f) {
  const from = foldsFrom(f);
  if (from.startsWith('charts')) f.folded = (from === 'charts3' && chartFolds(f, f.folded.depth_bb, true)) || chartFolds(f, f.folded.depth_bb);
  const line = f.lineFolded;
  if (line && (line === NOBODY || (line.folded || []).some((x) => livePositions(f).includes(x.seat)))) {
    if (foldsFrom(f) === 'line') f.folded = null;
    f.lineFolded = null;
  }
}

/** The form's bunching as postflop_solve takes it; undefined: nothing known, the server solves without and says so. */
export function bunchingArg(f) {
  if (f.bunching === 'none' || bunchingOff(f)) return 'none';
  if (!f.folded) return undefined;
  if (f.folded === NOBODY) return NOBODY;
  if (foldsFrom(f) === 'file' && !f.folded.from_preflop.file) throw Object.assign(new Error('Bunching: choose the saved preflop solve.'), { arg: 'bunching.from_preflop.file' });
  if (foldsFrom(f) === 'gtow' && !f.folded.from_gtow.file) throw Object.assign(new Error('Bunching: choose the saved GTO Wizard tree.'), { arg: 'bunching.from_gtow.file' });
  const count = String(f.bunchCount ?? '').trim();
  if (count && count !== 'exact' && !(Number.isInteger(Number(count)) && Number(count) >= 1000)) throw Object.assign(new Error('Bunching: 1,000 deals or more, or blank.'), { arg: 'bunching.counting' });
  const counting = count ? { counting: count === 'exact' ? 'exact' : { samples: Number(count) } } : {};
  return f.bunching && f.bunching !== 'auto' ? { ...f.folded, ...counting, method: f.bunching } : { ...f.folded, ...counting, method: 'marginal', by_default: true };
}

/** A solve's `bunching` as form fields (the reverse). */
function bunchingFields(b) {
  if (b === 'none' || b?.method === 'none') return { bunching: 'none' };
  if (b === NOBODY) return { bunching: 'auto', folded: NOBODY, lineFolded: NOBODY };
  if (!b || typeof b !== 'object') return {};
  const { method, by_default: _, counting, ...folded } = b;
  const line = folded.default || folded.from_gtow || folded.from_preflop ? null : folded;
  return { bunching: !method || method === 'marginal' ? 'auto' : method, folded, lineFolded: line, bunchCount: counting === 'exact' ? 'exact' : counting?.samples ? String(counting.samples) : '' };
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

/**
 * The flop spot after a preflop line, as form fields. `args`: the nash request solved (chips); pot, behind ([oop, ip])
 * and others in chips after the line; the ranges as text; the two seats' names; `folded` the line's folds (lineFolds).
 * `table`: every seat's chips after the line (preflop order) and `seats` the two players' places in it, for FGS.
 */
export function flopSpotFields({ args, pot, behind, others = [], table = null, seats = null, oop, ip, oopSeat, ipSeat, folded = null }) {
  const bb = args.big_blind;
  const { note = null, ...model } = equityFields(args.equity, { others, behind, table: table && seats
    ? { stacks: table, seats, deadSb: !!args.skip_sb, small_blind: args.small_blind, ante: args.ante, ante_type: args.ante_type, moving_button: args.moving_button, straddle: args.straddle } : null }, bb);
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

/** The two seats of a request that names them for its folds (`bunching.in_pot`): positions as form fields, {} for none. A table
 *  by seat has them already, but for a dead small blind: that seating fits two pairs of names, and the folds say which. */
function potSeats(b, table) {
  const after = (p) => ['SB', 'BB'].indexOf(p) + 1 || 3 + CHART_SEATS.indexOf(p);
  const two = [...(b?.in_pot || [])].sort((x, y) => after(x) - after(y));
  if (two.length !== 2 || !two.every((p) => POSITIONS.includes(p))) return {};
  const [oopPos, ipPos] = two;
  if (!table?.table_stacks) return { oopPos, ipPos };
  const fits = (dead) => two.every((p, i) => seatOf(p, table.table_stacks.length, dead) === table.seats?.[i]);
  return !fits(false) && fits(true) ? { oopPos, ipPos, deadSb: true } : {};
}

/** A postflop_solve request (a saved tree's, a pack's, a review's; its chips at `bigBlind` a big blind) as form fields. */
export function solveSpotFields(s, bigBlind = 1) {
  // The next hands' blinds make the big blind, and the form's is 1: such a request is in its own big blinds (default a
  // tenth of the pot, as the server's).
  if (s.equity?.model === 'fgs' || s.equity?.model === 'continuation') bigBlind = s.table?.big_blind || s.pot / 10;
  const { note = null, ...model } = equityFields(s.equity, stacksOf(s), bigBlind);
  const text = (r) => (typeof r === 'string' ? r : null);
  return {
    note,
    fields: {
      board: s.board == null ? null : String(s.board).replace(/\s+/g, ''), pot: inBb(s.pot, bigBlind), stack: inBb(s.stack, bigBlind), oop: text(s.oop_range), ip: text(s.ip_range),
      bets: s.bets ? Object.fromEntries(['flop', 'turn', 'river'].map((st) => [st, [sizeText(s.bets[st]?.bet), sizeText(s.bets[st]?.raise)]])) : null,
      // Every setting as the spot has it: the default where it says nothing (the form's own are not left over).
      ...readSettings(POSTFLOP_SETTINGS, s, bigBlind),
      ...bunchingFields(s.bunching), cap: s.cap, ...rakeFields(s.rake || s.equity?.rake, bigBlind), ...limitFields(s.caps, bigBlind), ...model, ...potSeats(s.bunching, s.table),
    },
  };
}

/** The number in a form field, null when blank. */
const numberIn = (x) => (x === '' || x == null || !Number.isFinite(Number(x)) ? null : Number(x));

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
  return Object.assign(out, equityArgs(f));
}
