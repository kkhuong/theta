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
  // The bunching effect: how (auto: on, the marginal method); who folded: null, the charts by the two positions (sent as
  // `seats`, the server's rule), or a line's own folds (postflop_solve's `bunching` without its method); that line's, to switch
  // back to. For the charts: players dealt in, the pot (seats.pot_type), stacks before the flop in bb ('': from pot and stack).
  bunching: 'auto', folded: null, lineFolded: null, players: '', potType: 'auto', depth: '',
};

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

/** Every seat, first to act first. */
const SEATS = [...POSITIONS].reverse();

/** The pots the charts tell apart (seats.pot_type): value, label. */
export const POT_TYPES = [['auto', 'Auto'], ['raised', 'Raised'], ['3bet', '3-bet'], ['limped', 'Limped']];

/** Why the two positions cannot say who folded, as a request to the user; null when they can. */
export function seatsAsk(f) {
  const at = [f.oopPos, f.ipPos].map((p) => SEATS.indexOf(p));
  if (at.some((i) => i < 0)) return 'Choose both positions';
  if (at[0] === at[1]) return 'Choose two different positions';
  const n = Number(f.players);
  if (n > 0 && Math.min(...at) < SEATS.length - n && n > 2) return `Choose positions of a ${n}-handed table`;
  return null;
}

/** The form's positions as postflop_solve's `seats` (everything in big blinds); undefined while they cannot say (seatsAsk). */
export function seatsArg(f) {
  if (seatsAsk(f)) return undefined;
  return {
    oop: f.oopPos, ip: f.ipPos, big_blind: 1,
    ...(Number(f.players) > 0 ? { players: Number(f.players) } : {}),
    ...(Number(f.depth) > 0 ? { depth_bb: Number(f.depth) } : {}),
    ...(f.potType && f.potType !== 'auto' ? { pot_type: f.potType } : {}),
  };
}

/** Where the form's folds come from: 'charts' (by the positions) or 'line' (a preflop line's, a hand's). */
export const foldsFrom = (f) => (f.folded ? 'line' : 'charts');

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
 * The form's folds after one of its two positions changed: the charts follow them by themselves; a line's folds are dropped
 * once the two in the pot are not the line's any more (one of them folded on it, or it names others, or nobody folded on it).
 */
export function movePositions(f) {
  const line = f.lineFolded;
  if (!line) return;
  const two = [f.oopPos, f.ipPos];
  const gone = line === NOBODY || line.method === 'none' || (line.folded || []).some((x) => two.includes(x.seat)) || (line.in_pot && !two.every((p) => line.in_pot.includes(p)));
  if (gone) f.folded = f.lineFolded = null;
}

/** The form after a player's range came from a preflop solve ("From preflop…"): `src` { seat, live (the seats still in),
 *  folds (lineFolds) } of handoff.ranges. The player sits where the line has him; with only two left in, the other one too, and
 *  the line's folds come along. Before that the charts by the positions stand in. */
export function takeRange(f, who, src) {
  if (!POSITIONS.includes(src.seat)) return;
  const [mine, theirs] = who === 'oop' ? ['oopPos', 'ipPos'] : ['ipPos', 'oopPos'];
  f[mine] = src.seat;
  const other = src.live?.length === 2 ? src.live.find((s) => s !== src.seat) : null;
  if (other && POSITIONS.includes(other)) {
    f[theirs] = other;
    f.folded = f.lineFolded = structuredClone(src.folds ?? null);
  } else movePositions(f);
}

/** The form's bunching as postflop_solve takes it, beside `seats` (seatsArg): undefined where the seats say it all. */
export function bunchingArg(f) {
  if (f.bunching === 'none') return 'none';
  const method = f.bunching && f.bunching !== 'auto' ? f.bunching : null;
  // Without folds a method alone is an error: the badge says what is missing.
  if (!f.folded) return method && seatsArg(f) ? { method } : undefined;
  if (f.folded === NOBODY || f.folded.method === 'none') return f.folded;
  return method ? { ...f.folded, method } : { ...f.folded, method: 'marginal', by_default: true };
}

/** What a request says of the folded players: { bunching?, seats? }. */
export function foldArgs(f) {
  const [bunching, seats] = [bunchingArg(f), seatsArg(f)];
  return { ...(bunching !== undefined ? { bunching } : {}), ...(seats ? { seats } : {}) };
}

/** The two in the pot as postflop order has them (the blinds first), from a line's `in_pot`. */
function potFields(line) {
  if (line?.in_pot?.length !== 2) return {};
  const place = (s) => (SEATS.indexOf(s) + 2) % SEATS.length;
  const [oopPos, ipPos] = [...line.in_pot].sort((a, b) => place(a) - place(b));
  return { oopPos, ipPos };
}

/** A solve's `bunching` and `seats` as form fields (the reverse). */
function bunchingFields(b, seats) {
  const s = seats ? {
    oopPos: seats.oop, ipPos: seats.ip, players: seats.players ?? null, potType: seats.pot_type ?? null, depth: seats.depth_bb ?? null,
  } : {};
  if (b === 'none' || (b?.method === 'none' && !b.reason)) return { ...s, bunching: 'none' };
  if (b === NOBODY) return seats ? { ...s, bunching: 'auto' } : { bunching: 'auto', folded: NOBODY, lineFolded: NOBODY };
  if (!b || typeof b !== 'object') return s;
  const { method, by_default: _, ...folded } = b;
  const how = { bunching: !method || method === 'marginal' || method === 'none' ? 'auto' : method };
  // The charts by the seats: worked out again from them, so that a changed position or pot counts.
  if (seats && (b.read_from?.source === 'seats' || method === 'none')) return { ...s, ...how };
  if (method === 'none') return { ...s, ...how, folded: b, lineFolded: b };
  return { ...potFields(folded), ...s, ...how, folded, lineFolded: folded };
}

/** What a solve used, for its badge: { label, tip } from `run.bunching` (a tree opened: its spot's setting). */
export function bunchingLabel(r) {
  const used = r?.run?.bunching;
  const b = used || (r?.spot && (typeof r.spot.bunching === 'object' && r.spot.bunching ? r.spot.bunching : { method: 'none' }));
  if (!b) return null;
  if (b.method === 'none') return { label: 'No bunching', tip: b.reason ? `Folded cards random: ${b.reason.replace(/: give seats.*$/, ': choose the positions')}` : 'Folded cards random' };
  const seats = (b.folded || []).map((x) => (typeof x === 'string' ? x : x.seat)).filter(Boolean);
  const name = { marginal: 'Bunching', separable: 'Bunching, separable', exact: 'Bunching, exact' }[b.method] || 'Bunching';
  return { label: name, tip: [seats.length ? `Folded ${seats.join(' ')}` : null, b.left_out?.length ? `Random cards ${b.left_out.join(' ')}` : null, b.default || b.source === 'default' ? `8-max charts, ${b.depth_bb}bb` : b.line || b.read_from?.line || null].filter(Boolean).join('\n') };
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
 * The equity model for the form: plain ICM comes with its payouts and the stacks: `others` is every other stack at the
 * table, `behind` the two players' own (out of position first), in chips. `note` says what the form cannot hold.
 */
function modelFields(equity, others, behind, bigBlind) {
  if (!equity || equity.model === 'chip_ev') return {};
  if (equity.model !== 'icm' || equity.bounty || equity.other_stacks?.length) return { note: 'chip EV: this form has no bounties, satellites or other tables' };
  const list = (xs) => xs.map((x) => inBb(x, bigBlind)).join(', ');
  return { model: 'icm', payouts: equity.payouts.join(', '), others: list((others || []).filter((x) => x > 0)), behind: behind ? list(behind) : null };
}

/**
 * The flop spot after a preflop line, as form fields. `args`: the nash request solved (chips); pot, behind ([oop, ip])
 * and others in chips after the line; the ranges as text; the two seats' names; `folded` the line's folds (lineFolds).
 */
export function flopSpotFields({ args, pot, behind, others = [], oop, ip, oopSeat, ipSeat, folded = null }) {
  const bb = args.big_blind;
  const { note = null, ...model } = modelFields(args.equity, others, behind, bb);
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
  const { note = null, ...model } = modelFields(s.equity, s.table?.other_stacks, s.table?.stacks, bigBlind);
  const text = (r) => (typeof r === 'string' ? r : null);
  return {
    note,
    fields: {
      board: s.board == null ? null : String(s.board).replace(/\s+/g, ''), pot: inBb(s.pot, bigBlind), stack: inBb(s.stack, bigBlind), oop: text(s.oop_range), ip: text(s.ip_range),
      bets: s.bets ? Object.fromEntries(['flop', 'turn', 'river'].map((st) => [st, [sizeText(s.bets[st]?.bet), sizeText(s.bets[st]?.raise)]])) : null,
      ...bunchingFields(s.bunching, s.seats), cap: s.cap, ...rakeFields(s.rake || s.equity?.rake, bigBlind), ...limitFields(s.caps, bigBlind), ...model,
    },
  };
}

/** The number in a form field, null when blank. */
const numberIn = (x) => (x === '' || x == null || !Number.isFinite(Number(x)) ? null : Number(x));
const numbersIn = (text) => String(text ?? '').split(/[,\s]+/).filter(Boolean).map(Number);

/** Rake, bet limits and ICM of a form as postflop_solve takes them. A cash game's dollars become big blinds here. */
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
  return out;
}
