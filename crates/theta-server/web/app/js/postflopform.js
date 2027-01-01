// theta app: the Postflop form's data, without the page: its defaults and the one rule by which a spot comes into it
// from elsewhere. No DOM and no imports but the cash games and problem.js, so tests/study_units.mjs runs it in node.
//
// The rule (spotForm): a spot handed to the form replaces the whole form. What the spot does not give goes back to the
// form's default; nothing is left over from the spot solved before. Only how to solve (accuracy, iterations, threads)
// stays, because it is no part of a spot. Every "open in Postflop" goes through it: Preflop's "Flop after ...", the Sims
// screen's "Study the flop", My hands' "Open in Postflop", a fast pack's spot, a saved tree opened.
//
// Every amount in the form is in big blinds. Sources in chips or dollars are converted here (inBb) and nowhere else.

import { APP, SOLVER } from './defaults.js';
import { AMOUNTS, blindFields, blindOf, exact, hasMinBet, NO_MIN_BET, ownMinBet, stepOf } from './amounts.js';
import { cashGame, capField } from './cashgames.js';
import { ANTES, livePositions, isTournament, bySeat, tableSize, PAYOUT_DEFAULTS, inBb, equityArgs, equityFields, stacksOf } from './payouts.js';
import { POSITIONS, SEATS, afterFlop, seatOf } from './positions.js';
import { AVERAGING, bunchingOff, POSTFLOP_SETTINGS, sizeText } from './postflopsettings.js';
export { AVERAGING };
import { defaultsOf, readSettings } from './advancedmodel.js';

export { ANTES, inBb };
import { Problem } from './problem.js';

/** The sizes of a fresh form: a single-raised pot. */
export const SRP_SIZES = { bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: APP.cap };

export const DEFAULT_FORM = {
  board: 'Kh7d2c', pot: 6, stack: 97, preset: 'srp',
  oop: 'AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,65s,AKo-ATo,KQo-KJo,QJo',
  ip: 'QQ-22,AQs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,AQo-ATo,KQo-KJo',
  bets: SRP_SIZES.bets, cap: SRP_SIZES.cap, cash: '', rake: '', rakeCap: '',
  accuracy: '', maxIterations: '', threads: 0, maxBet: '', maxRaises: '', increment: '', minBet: '',
  oopPos: 'BB', ipPos: 'BTN',
  // The bunching effect: how (auto: on, the marginal method); who folded: null, theta's charts by the positions (sent as
  // `seats`: the server's rule), or a line's own folds (postflop_solve's `bunching` without its method); that line's, to switch
  // back to; the deals counted. For the charts: players dealt in, the pot (seats.pot_type), the stacks before the flop in bb ('':
  // read from the spot). posGuess: the spot came without positions, so the form's are not the spot's: asked before a solve.
  bunching: 'auto', folded: null, lineFolded: null, bunchCount: '', dealt: '', potType: 'auto', depth: '', posGuess: false,
  // The payout model, the seats and stacks (payouts.js).
  ...PAYOUT_DEFAULTS,
  // The big blind, and the unit the fields show and take (amounts.js); the small blind is the payouts' `sb`.
  ...AMOUNTS,
  // An opened spot's own rule (`accuracy_of`; '': the setting of every page), and the accuracy and iterations typed before it came: back with the next spot.
  accuracyOf: '', typedHow: null,
  // The Advanced settings (postflopsettings.js).
  ...defaultsOf(POSTFLOP_SETTINGS),
};

/** The form nobody has used yet: BTN against BB, so the folds are known. */
export const freshForm = () => structuredClone(DEFAULT_FORM);

/** What a new spot leaves as it was: how to solve, not what. */
/** The averaging a solve used (`run.cfr_variant`), as in AVERAGING; null: not one of them, or the run does not name it. */
export const averagingLabel = (run) => AVERAGING.find(([v]) => v && v === run?.cfr_variant)?.[1] ?? null;

const KEPT = ['amounts', 'accuracy', 'accuracyV', 'maxIterations', 'threads', ...POSTFLOP_SETTINGS.filter((s) => s.how).map((s) => s.key)];
const FIELDS = Object.keys(DEFAULT_FORM);

const round = (x) => Math.round(x * 1e4) / 1e4;

/** The bunching settings: value, label, tooltip. */
export const BUNCHING = [
  ['auto', 'On (fast)', 'Marginal: each hand is weighted by how likely the folded players hold none of its cards. 1.1 to 2 times the time. Where the folded players hold cards both players need, turns and rivers solve exactly by themselves'],
  ['none', 'Off', 'The folded players\' cards are random'],
  ['separable', 'More exact', 'Separable: also the card pairs between the two hands. About 5x the time, CPU only'],
  ['exact', 'Exact', 'A weight for every pair of hands. Much slower the earlier the street'],
];

/** The pots the charts tell apart (seats.pot_type): value, label. */
export const POT_TYPES = [['auto', 'Auto'], ['raised', 'Raised'], ['3bet', '3-bet'], ['limped', 'Limped']];

/** The players dealt in as far as the form says it: chosen, or the tournament's table; null: the charts' (8, or 9 with a U9). */
function dealtOf(f) {
  if (f.folded === NOBODY) return livePositions(f).length;
  if (Number(f.dealt) > 0) return Number(f.dealt);
  // Without a small blind there are names for eight; a ninth player's cards stay random.
  return isTournament(f) && tableSize(f) > livePositions(f).length ? Math.min(deadSb(f) ? 8 : 9, tableSize(f)) : null;
}
/** Nobody sat in the small blind (a tournament's table, by its seats; a 3-way pot, by its positions). */
const deadSb = (f) => (bySeat(f) || (!!f.live && !isTournament(f))) && !!f.deadSb;

/** How many players can have been dealt in: no fewer than are in the pot. @returns {string[][]} value, label */
export const dealtChoices = (f) => [['', 'Auto'], ...Array.from({ length: SEATS.length + 1 - livePositions(f).length }, (_, i) => String(i + livePositions(f).length)).map((n) => [n, `${n} players`])];

/** Why the positions cannot say who folded, as a request to the user; null when they can. */
export function seatsAsk(f) {
  const at = livePositions(f).map((p) => SEATS.indexOf(p));
  if (f.posGuess) return 'Say where the players of the pot sat';
  if (at.some((i) => i < 0)) return 'Choose every position';
  if (new Set(at).size < at.length) return 'Choose different positions';
  const n = Number(f.dealt);
  if (n && n < at.length) return `Choose at least ${at.length} players dealt in`;
  if (n === 2 && !(f.oopPos === 'BB' && ['BTN', 'SB'].includes(f.ipPos))) return 'With two players dealt in, choose BB and BTN';
  if (n > 2 && Math.min(...at) < SEATS.length - n - (deadSb(f) ? 1 : 0)) return `Choose positions of a ${n}-handed table`;
  return null;
}

/** The form's positions as postflop_solve's `seats` (the charts' depth goes by the question's big blind); undefined where they are not known. Positions that
 *  cannot be are sent too: the server says what is wrong with them, and would solve another game without them. */
export function seatsArg(f) {
  if (f.posGuess || !livePositions(f).every((p) => SEATS.includes(p))) return undefined;
  const n = dealtOf(f);
  // With two dealt in the button posts the small blind: the seat has one name.
  const seat = (/** @type {string} */ p) => (n === 2 && p === 'SB' ? 'BTN' : p);
  return {
    ...(f.live ? { in_pot: [...f.live] } : { oop: seat(f.oopPos), ip: seat(f.ipPos) }),
    ...(n ? { players: n } : {}), ...(deadSb(f) ? { dead_sb: true } : {}),
    ...(Number(f.depth) > 0 ? { depth_bb: Number(f.depth) } : {}),
    ...(f.potType && f.potType !== 'auto' ? { pot_type: f.potType } : {}),
  };
}

/** Where the form's folds come from: 'charts' (by the positions), 'line' (a preflop line's, a hand's), 'file' (a line of a saved
 *  preflop solve) or 'gtow' (of a saved GTO Wizard tree). */
export const foldsFrom = (f) => (!f.folded ? 'charts' : f.folded.from_preflop ? 'file' : f.folded.from_gtow ? 'gtow' : 'line');

/** The folds of a line on which nobody folded (heads-up), as postflop_solve takes it: off, with that reason. */
export const NOBODY = 'nobody folded';
/** The same as a file and an answer have it (`bunching.reason`). */
const NOBODY_KEPT = 'nobody folded before the flop';

/** Whether the form has to ask who folded: bunching is on, and nothing says it. */
export const asksFolds = (f) => (f.bunching || 'auto') !== 'none' && !f.folded && !bunchingOff(f) && !!seatsAsk(f);

/** The stacks before the flop: what is left (3-way: the second biggest) and an equal share of the pot. */
export function depthOf(f) {
  const stack = f.live ? f.players.map((p) => Number(p.stack) || 0).sort((a, b) => b - a)[1] : Number(f.stack);
  return Number(f.depth) > 0 ? Number(f.depth) : round(((stack || 0) + (Number(f.pot) || 0) / livePositions(f).length) / blindOf(f));
}

/** The pot as the server's `auto` reads it: by its big blinds per player. */
export function potKind(f) {
  if (f.potType && f.potType !== 'auto') return f.potType;
  const each = Number(f.pot) / livePositions(f).length / blindOf(f);
  return each <= 2 ? 'limped' : each >= 5 ? '3bet' : 'raised';
}

/** The depths the charts have; the server takes the nearest one (the lower of two as near). */
const CHART_DEPTHS = [10, 15, 20, 25, 30, 40, 50, 60, 80, 100];
export const chartDepth = (bb) => CHART_DEPTHS.reduce((a, b) => (Math.abs(b - bb) < Math.abs(a - bb) ? b : a));

/** The folded seats of a table and those of them whose cards stay random (put chips in, behind a 3-bet, or the BB of an unraised pot), as the server's rule. */
function chartSeats({ in_pot, players, dead_sb, raiser, three_bettor, limped, left_out = [] }) {
  const at = (s) => SEATS.indexOf(s);
  const first = Math.min(...in_pot.map(at));
  const n = players || (first === 0 ? 9 : 8);
  const folded = SEATS.slice(-n - (dead_sb ? 1 : 0)).filter((s) => !in_pot.includes(s) && !(dead_sb && s === 'SB'));
  const opener = raiser ? at(raiser) : first;
  const random = folded.filter((s) => left_out.includes(s) || s === raiser || s === three_bettor || (s === 'BB' && limped && !raiser) || (three_bettor && opener < at(three_bettor) && at(s) > at(three_bettor)));
  return { n, known: folded.filter((s) => !random.includes(s)), random };
}

/** Who folded and where that comes from, in one line. */
export function foldsText(f) {
  const from = foldsFrom(f);
  const b = f.folded;
  if (b === NOBODY) return 'Nobody folded';
  if (b?.method === 'none') return `Off: ${b.reason}`;
  if (from === 'file' || from === 'gtow') { const x = b.from_preflop || b.from_gtow; return x.file ? `The folds of a line in ${String(x.file).split(/[\\/]/).at(-1)}` : 'Choose the file'; }
  if (from === 'line' && !b.default) return `Folded: ${(b.folded || []).map((x) => x.seat).join(' ')}. Preflop line${b.read_from?.line ? ` ${b.read_from.line}` : ''}`;
  if (from === 'charts' && seatsAsk(f)) return 'Who folded is not known';
  const pot = [...livePositions(f)].sort((x, y) => SEATS.indexOf(x) - SEATS.indexOf(y));
  const line = b || { in_pot: pot, players: dealtOf(f), dead_sb: deadSb(f), ...(potKind(f) === '3bet' ? { three_bettor: pot.at(-1) } : {}), limped: potKind(f) === 'limped' };
  if (line.players === 2) return 'Nobody folded: two players dealt in';
  const { n, known, random } = chartSeats(line);
  if (!known.length) return random.length ? `Off: the charts do not know what ${random.join(' ')} folded` : 'Nobody folded';
  return `Folded: ${known.join(' ')}. ${n === 8 ? '8-max' : `${n}-handed`} charts, ${chartDepth(b ? b.depth_bb : depthOf(f))}bb${random.length ? `. Random cards: ${random.join(' ')}` : ''}`;
}

/** The folded seats of a preflop line as a postflop_solve source: `players` [{ seat, range (text; null: still in) }],
 *  `where` the line. */
export function lineFolds(players, where) {
  if (players.every((p) => p.range == null)) return NOBODY;
  const folded = players.filter((p) => p.range);
  return folded.length ? { folded, read_from: { source: 'preflop line', line: where } } : null;
}

/**
 * The form's folds after one of its positions changed: the charts follow them by themselves; a line's folds are dropped once
 * the players in the pot are not the line's any more (one of them folded on it, or it names others, or nobody folded on it).
 */
export function movePositions(f) {
  f.posGuess = false;
  const line = f.lineFolded;
  if (!line) return;
  const pot = livePositions(f);
  const gone = line === NOBODY || line.method === 'none' || (line.folded || []).some((x) => pot.includes(x.seat)) || (line.in_pot && !pot.every((p) => line.in_pot.includes(p)));
  if (gone) { if (foldsFrom(f) === 'line') f.folded = null; f.lineFolded = null; }
}

/** The form after a player's range came from a preflop solve ("From preflop…"): `src` { seat, live (the seats still in),
 *  folds (lineFolds) } of handoff.ranges; `who`: 'oop', 'ip', or a player of the 3-way form. The player sits where the line has
 *  him; with only two left in, the other one too. The line's folds come along where its players are the pot's. */
export function takeRange(f, who, src) {
  if (!POSITIONS.includes(src.seat)) return;
  if (f.live) {
    const other = f.players.find((p) => p !== who && p.pos === src.seat);
    if (other) other.pos = who.pos;
    who.pos = src.seat;
    f.live = f.players.map((p) => p.pos);
  } else {
    const [mine, theirs] = who === 'oop' ? ['oopPos', 'ipPos'] : ['ipPos', 'oopPos'];
    f[mine] = src.seat;
    const other = src.live?.length === 2 ? src.live.find((s) => s !== src.seat) : null;
    if (other && POSITIONS.includes(other)) f[theirs] = other;
  }
  movePositions(f);
  const pot = livePositions(f);
  if (src.live?.length === pot.length && pot.every((p) => src.live.includes(p))) f.folded = f.lineFolded = structuredClone(src.folds ?? null);
}

/** The form's bunching as postflop_solve takes it, beside `seats` (seatsArg): undefined where the seats say it all. */
export function bunchingArg(f) {
  if (f.bunching === 'none') return 'none';
  if (bunchingOff(f)) return undefined;
  const from = foldsFrom(f);
  if (from === 'file' && !f.folded.from_preflop.file) throw Object.assign(new Error('Bunching: choose the saved preflop solve.'), { arg: 'bunching.from_preflop.file' });
  if (from === 'gtow' && !f.folded.from_gtow.file) throw Object.assign(new Error('Bunching: choose the saved GTO Wizard tree.'), { arg: 'bunching.from_gtow.file' });
  const count = String(f.bunchCount ?? '').trim();
  if (count && count !== 'exact' && !(Number.isInteger(Number(count)) && Number(count) >= 1000)) throw Object.assign(new Error('Bunching: 1,000 deals or more, or blank.'), { arg: 'bunching.counting' });
  const how = { ...(count ? { counting: count === 'exact' ? 'exact' : { samples: Number(count) } } : {}), ...(f.bunching && f.bunching !== 'auto' ? { method: f.bunching } : {}) };
  // Without folds a method alone is an error on the server: nothing is sent, and the answer says what is missing.
  if (!f.folded) return Object.keys(how).length && !seatsAsk(f) ? { method: 'marginal', ...(how.method ? {} : { by_default: true }), ...how } : undefined;
  if (f.folded === NOBODY || f.folded.method === 'none') return f.folded;
  return { ...f.folded, method: 'marginal', ...(how.method ? {} : { by_default: true }), ...how };
}

/** What a request says of the folded players: { bunching?, seats? }. */
export function foldArgs(f) {
  const [bunching, seats] = [bunchingArg(f), seatsArg(f)];
  return { ...(bunching !== undefined ? { bunching } : {}), ...(seats ? { seats } : {}) };
}

/** The two in the pot as postflop order has them (`players`: dealt in), from a line's `in_pot`. */
function potFields(line) {
  if (line?.in_pot?.length !== 2) return {};
  const [oopPos, ipPos] = [...line.in_pot].sort((a, b) => afterFlop(a, line.players) - afterFlop(b, line.players));
  return { oopPos, ipPos };
}

/** A solve's `bunching` and `seats` as form fields (the reverse).
 *  @param {any} b @param {{ in_pot?: string[], oop?: string, ip?: string, players?: number, pot_type?: string, depth_bb?: number } | null | undefined} seats @returns {import('./amounts.js').Form} (any: a setting of a file of any version, or a chart's answer) */
export function bunchingFields(b, seats) {
  const s = seats ? { ...(seats.in_pot ? {} : { oopPos: seats.oop, ipPos: seats.ip }), dealt: seats.players ?? '', potType: seats.pot_type ?? 'auto', depth: seats.depth_bb ?? '' } : {};
  if (b === 'none' || (b?.method === 'none' && !b.reason)) return { ...s, bunching: 'none' };
  // (Two dealt in says it by itself; without that number it is the line's word.)
  if (b === NOBODY || b?.reason === NOBODY_KEPT) return { ...s, bunching: 'auto', ...(seats?.players ? {} : { folded: NOBODY, lineFolded: NOBODY }) };
  if (!b || typeof b !== 'object') return s;
  const { method, by_default: own, counting, ...folded } = b;
  // (Exact by the server's own choice, for narrow folds, is still the form's On.)
  const how = { bunching: !method || method === 'marginal' || method === 'none' || (own && method === 'exact') ? 'auto' : method, bunchCount: counting === 'exact' ? 'exact' : counting?.samples ? String(counting.samples) : '' };
  // The charts by the seats: worked out again from them, so that a changed position or pot counts.
  if (seats && (b.read_from?.source === 'seats' || method === 'none')) return { ...s, ...how };
  if (method === 'none') return { ...s, ...how, folded: b, lineFolded: b };
  if (!['folded', 'default', 'from_gtow', 'from_preflop'].some((k) => folded[k])) return { ...s, ...how };
  return { ...potFields(folded), ...s, ...how, folded, lineFolded: folded.from_gtow || folded.from_preflop ? null : folded };
}

/** What a solve used, for its badge: { label, tip } from `run.bunching` (a tree opened: its spot's setting). */
export function bunchingLabel(r) {
  const used = r?.run?.bunching;
  const b = used || (r?.spot && (typeof r.spot.bunching === 'object' && r.spot.bunching ? r.spot.bunching : { method: 'none' }));
  if (!b) return null;
  if (b.method === 'none') return { label: 'No bunching', tip: b.reason ? `Folded cards random: ${b.reason.replace(/: give seats.*$/, ': choose the positions')}` : 'Folded cards random' };
  const seats = (b.folded || []).map((x) => (typeof x === 'string' ? x : x.seat)).filter(Boolean);
  const name = /** @type {Record<string, string>} */ ({ marginal: 'Bunching', separable: 'Bunching, more exact', exact: 'Bunching, exact' })[b.method] || 'Bunching';
  // Folds too narrow for the cheap method (the server's measure): its own words, shown and not only in the tooltip.
  const warning = b.warning || null;
  return { label: warning ? `${name}, unsure` : name, ...(warning ? { warning } : {}), tip: [warning || b.why_exact, seats.length ? `Folded ${seats.join(' ')}` : null, b.left_out?.length ? `Random cards ${b.left_out.join(' ')}` : null, b.default || b.source === 'default' ? `8-max charts, ${b.depth_bb}bb` : b.line || b.read_from?.line || null].filter(Boolean).join('\n') };
}

/** The form after a spot came in: `spot` holds form fields (null: not given); `form` is the form before it. */
export function spotForm(form, spot) {
  const f = { ...structuredClone(DEFAULT_FORM), board: '' };
  for (const k of KEPT) if (form?.[k] !== undefined) f[k] = form[k];
  Object.assign(f, form?.typedHow);
  if (spot.accuracy != null) f.typedHow = { accuracy: f.accuracy, maxIterations: f.maxIterations };
  for (const [k, v] of Object.entries(spot)) {
    if (!FIELDS.includes(k)) throw new Error(`Postflop form: no field ${k}`);
    if (v != null) f[k] = structuredClone(v);
  }
  if (spot.bets && spot.preset == null) f.preset = null;
  // Ranges of a spot that says neither who sat where nor who folded: the form's positions are nobody's.
  f.posGuess = !!(spot.oop || spot.ip) && !(spot.oopPos && spot.ipPos);
  return f;
}

/** The form's rake fields for a rake whose cap is in chips (no cap: blank). */
function rakeFields(rake, bigBlind) {
  if (!rake || !(rake.fraction > 0) || rake.cap === 0) return {};
  return { rake: round(rake.fraction * 100), rakeCap: inBb(capField(rake.cap) || null, bigBlind) };
}

/** The form's bet limits from { max_bet, max_raises_per_street, bet_increment, min_bet } in chips. */
function limitFields(limits, bigBlind, big) {
  const one = (k) => { const x = limits?.[k]; return Array.isArray(x) ? x[0] : x; };
  return { maxBet: inBb(one('max_bet'), bigBlind), maxRaises: one('max_raises_per_street'), increment: inBb(one('bet_increment'), bigBlind), minBet: ownMinBet(one('min_bet'), big) };
}

/** A straddle in big blinds: the last blind, below which nobody bets after the flop either. */
const STRADDLES = { single: 2, button: 2, double: 4 };

/** A preflop solve's rake and bet limits as form fields of the flop it leads to, 2-way and 3-way: the limits of the solve's own
 *  postflop tree, else the preflop tree's. */
export function handLimits(args) {
  const limits = Object.fromEntries(['max_bet', 'max_bet_total', 'max_raises_per_street', 'bet_increment', 'min_bet'].map((k) => [k, args.postflop?.[`postflop_${k}`] ?? args.tree?.[k]]));
  const total = [].concat(limits.max_bet_total ?? [])[0];
  const last = (STRADDLES[args.straddle] ?? 1) * args.big_blind;
  limits.min_bet = Math.max([].concat(limits.min_bet ?? [])[0] ?? 0, last || 0);
  return { ...rakeFields(args.equity?.rake, 1), ...limitFields(limits, 1, args.big_blind), ...(total > 0 ? { maxBetTotal: total } : {}) };
}

/** The hand's blinds and ante, and the step of its bets: the hand's own (a cash game's $1), else the default for its big blind. */
export function handBlinds(args, step = 'chipUnit') {
  const { bigBlind, sb, ante, anteType, nextAnteType } = blindFields(args);
  const own = [].concat(args.postflop?.postflop_bet_increment ?? args.tree?.bet_increment ?? [])[0];
  return { bigBlind, sb, ante, anteType, nextAnteType, [step]: own > 0 ? own : stepOf(bigBlind) };
}

/**
 * The flop spot after a preflop line, as form fields. `args`: the nash request solved (chips); pot, behind ([oop, ip])
 * and others in chips after the line; the ranges as text; the two seats' names; `folded` the line's folds (lineFolds).
 * `table`: every seat's chips after the line (preflop order) and `seats` the two players' places in it, for FGS.
 */
export function flopSpotFields({ args, pot, behind, others = [], table = null, seats = null, oop, ip, oopSeat, ipSeat, folded = null }) {
  const { note = null, ...model } = equityFields(args.equity, { others, behind, table: table && seats
    ? { stacks: table, seats, deadSb: !!args.skip_sb, moving_button: args.moving_button, straddle: args.straddle } : null }, 1);
  const seat = (p) => (POSITIONS.includes(p) ? p : null);
  return {
    note,
    fields: {
      pot, stack: Math.min(...behind), oop, ip, oopPos: seat(oopSeat), ipPos: seat(ipSeat),
      folded, lineFolded: folded,
      ...handLimits(args), ...model, ...handBlinds(args),
    },
  };
}

/** The two seats of a request that names them for its folds (`bunching.in_pot`): positions as form fields, {} for none. A table
 *  by seat has them already, but for a dead small blind: that seating fits two pairs of names, and the folds say which. */
function potSeats(b, table) {
  const dealtIn = table?.table_stacks?.length ?? b?.players;
  const two = [...(b?.in_pot || [])].sort((x, y) => afterFlop(x, dealtIn) - afterFlop(y, dealtIn));
  if (two.length !== 2 || !two.every((p) => POSITIONS.includes(p))) return {};
  const [oopPos, ipPos] = two;
  if (!table?.table_stacks) return { oopPos, ipPos };
  const fits = (dead) => two.every((p, i) => seatOf(p, table.table_stacks.length, dead) === table.seats?.[i]);
  return !fits(false) && fits(true) ? { oopPos, ipPos, deadSb: true } : {};
}

/** The sizes of a request's street for both players: [bets, raises]. What is left out is as the spot was solved with it (`tree`: an opened file's
 *  `inputs.tree`, whatever today's sizes are), else as the server fills it. */
function streetSizes(bets, street, tree) {
  const x = bets?.[street];
  const of = x != null && (typeof x !== 'object' || Array.isArray(x)) ? { bet: x } : x || {}; // sizes alone: its bets
  // (Both players' alike, but where a player's own were given.)
  const solved = (k) => tree?.bets[bets?.ip?.[street]?.[k] == null ? 1 : 0][['flop', 'turn', 'river'].indexOf(street)][k];
  return ['bet', 'raise'].map((k) => (of[k] != null ? sizeText(of[k]) : solved(k)?.length ? solved(k).join(',') : SOLVER.sizes[k]));
}

/** Bets and raises a street where a request gives only the raises: a bet and that many, as the server takes it. */
const capOfRaises = (caps) => { const r = [].concat(caps?.max_raises_per_street ?? [])[0]; return r >= 0 ? Number(r) + 1 : null; };

/** A postflop_solve request (a saved tree's, a pack's, a review's) as form fields, in its own chips with its blinds. `big`: its big blind where it does not
 *  say one; `amounts`: how it is shown (amounts.js blindFields); `tree`: of an opened file, the tree it was solved on (postflop_load's `inputs.tree`). */
export function solveSpotFields(s, big = 1, amounts = undefined, tree = null) {
  const { note = null, ...model } = equityFields(s.equity, stacksOf(s), 1);
  // A range the spot takes from elsewhere ({"gtow": ..}) is no text for the form: left blank and said, never the form's own.
  const text = (r) => (typeof r === 'string' ? r : r == null ? null : '');
  const elsewhere = [['OOP', s.oop_range], ['IP', s.ip_range]].filter(([, r]) => r != null && typeof r !== 'string').map(([who]) => who);
  return {
    note: elsewhere.length ? `${note ? `${note}, ` : ''}without the range of ${elsewhere.join(' and ')}: the spot takes it from a file` : note,
    fields: {
      board: s.board == null ? null : String(s.board).replace(/\s+/g, ''), pot: s.pot ?? null, stack: s.stack ?? null, oop: text(s.oop_range), ip: text(s.ip_range),
      bets: s.tree_preset ? null : Object.fromEntries(['flop', 'turn', 'river'].map((st) => [st, streetSizes(s.bets, st, tree)])),
      // Every setting as the spot has it: the default where it says nothing (the form's own are not left over).
      ...readSettings(POSTFLOP_SETTINGS, s),
      ...bunchingFields(s.bunching, s.seats), cap: s.cap ?? (s.tree_preset ? null : capOfRaises(s.caps) ?? tree?.bets_and_raises_per_street ?? SOLVER.sizes.cap), ...rakeFields(s.rake || s.equity?.rake, 1), ...limitFields(s.caps, 1, s.big_blind ?? big), ...model, ...blindFields(s, s.big_blind ?? big, amounts), ...(s.seats ? (s.seats.dead_sb ? { deadSb: true } : {}) : potSeats(s.bunching, s.table)),
    },
  };
}

/** What an opened spot was solved to (postflop_load's `target`) as form fields: its re-solves go there, until something else is typed. */
export const targetFields = (t) => (t ? { accuracy: t.accuracy_pct, maxIterations: t.max_iterations, accuracyOf: t.accuracy_of } : {});

/** The form after a person typed how to solve (`k`: accuracy or maxIterations): it stays for the next spots too. */
export function typeHow(f, k, v) {
  f[k] = v ?? '';
  if (f.typedHow) f.typedHow = { ...f.typedHow, [k]: f[k] };
}

/** How an operation solves the open spot again: the form's numbers, and a rule where the spot came with one or `typed` is one. */
export function againArgs(f, accuracy, maxIterations, typed = null) {
  const rule = typed || f.accuracyOf;
  return { accuracy, max_iterations: maxIterations, ...(rule ? { accuracy_of: rule } : {}) };
}

/** The number in a form field, null when blank. */
const numberIn = (x) => (x === '' || x == null || !Number.isFinite(Number(x)) ? null : Number(x));

/** Bets and raises a street as typed: blank is the page's `usual` number, below 1 is refused (it was solved with the usual one, unsaid). */
export function capOf(typed, usual) {
  if (numberIn(typed) == null) return usual;
  const n = Math.round(Number(typed));
  if (n < 1) throw new Problem('Bets + raises a street is at least 1.', { field: 'cap', fix: 'For a street without bets, leave its sizes blank.' });
  return n;
}

/** Rake, bet limits and the payout model of a form as postflop_solve takes them. A cash game's dollars become big blinds here. */
export function limitArgs(f) {
  const game = f.cash ? cashGame(f.cash) : null;
  if (f.cash && !game) throw new Problem('This cash game is not in the list any more.', { fix: 'Choose another preset, or None.', details: String(f.cash) });
  // The preset's dollars are the form's where its blinds are the game's.
  const dollars = (x) => (!game || x == null ? null : blindOf(f) === game.bb ? x : blindOf(f) === 1 ? inBb(x, game.bb) : exact((x * blindOf(f)) / game.bb));
  const out = {};
  // What the form says wins over the cash game's own; a rake of 0 is no rake.
  const rake = numberIn(f.rake);
  if (rake > 0) out.rake = { fraction: rake / 100, ...(numberIn(f.rakeCap) > 0 ? { cap: numberIn(f.rakeCap) } : {}) };
  else if (rake == null && game) out.rake = { fraction: game.rake.fraction, cap: dollars(game.rake.cap) };
  const caps = {
    max_bet: numberIn(f.maxBet) || dollars(game?.maxBet),
    max_raises_per_street: numberIn(f.maxRaises) >= 0 && numberIn(f.maxRaises) != null ? Math.round(numberIn(f.maxRaises)) : game?.maxRaises,
    bet_increment: numberIn(f.increment) || dollars(game?.increment),
    min_bet: (f.minBet === NO_MIN_BET ? f.minBet : hasMinBet(f) && numberIn(f.minBet)) || dollars(game?.minBet),
  };
  for (const k of Object.keys(caps)) if (caps[k] == null) delete caps[k];
  if (Object.keys(caps).length) out.caps = caps;
  return Object.assign(out, equityArgs(f));
}

// ---------- the tree's memory ----------
/** Whether the form names a storage other than full precision itself. */
export const chosenStorage = (storage) => !!storage && !['auto', 'f32'].includes(storage);

/**
 * What the solve will hold: `mb` is the tree in full precision, `e` the server's estimate with the form's own storage (null: not asked).
 * A storage somebody chose is taken as it is; an automatic one only where it fits, else nothing does.
 */
export function treeSize(mb, e, storage) {
  const own = e?.storage && e.storage !== 'f32' && e.memory_bytes > 0 && (chosenStorage(storage) || e.fits_in_memory);
  return own ? { storage: e.storage, storageMb: e.memory_bytes / 1e6 } : { storage: 'f32', storageMb: mb };
}

/** Whether the tree, in the storage it is solved in, takes at most `share` of the free memory (unknown: yes). */
export const treeFits = ({ availableMb, storageMb }, share) => !availableMb || storageMb <= availableMb * share;
