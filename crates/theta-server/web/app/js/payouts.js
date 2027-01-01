// theta app: the payout model of a postflop spot, without the page: how final stacks are paid (chip EV, ICM at one table
// or with the rest of the field, satellites, FGS, the continuation model), bounties, and who sits where with what stack.
// Form fields to postflop_solve's `equity` and `table`, and back. No DOM; tested in node (tests/payouts.rs).
//
// Amounts of chips are in big blinds in the form; prizes and bounties are in the prizes' own unit. A mistake is a Problem
// with `field`, the API's name of the setting ("equity.payouts"): the form marks the field that has it as data-arg.
import { anteWithoutSize, blindOf, noAnte, shown, smallOf } from './amounts.js';
import { positionOf, seatOf } from './positions.js';
import { Problem } from './problem.js';

/** @import { Arguments } from '#types/operations' */
/** @import { AnyOf } from '#types/util' */
/** @typedef {import('./amounts.js').Form} Form */
/** @typedef {import('./amounts.js').Typed} Typed */
/** The payout model of a question. @typedef {NonNullable<Arguments['postflop_solve']['equity']>} Equity */
/** @typedef {Extract<Equity, { model: 'satellite' }>['bounty']} Bounty */
/** A payout model to be read, of any operation or file. @typedef {Omit<AnyOf<Equity>, 'model' | 'bounty' | 'method'> & { model: string, bounty?: AnyOf<NonNullable<Bounty>> | null, method?: string }} GivenEquity */
/** Who sits where: stacks in preflop order, the places of the two players (out of position first). @typedef {{ stacks: number[], seats: number[], early?: number[], deadSb?: boolean, moving_button?: boolean, straddle?: string | null }} Seating */
/** The stacks behind a payout model. @typedef {{ others?: number[] | null, behind?: number[] | null, table?: Seating | null }} Around */
/** What a form sends of it. @typedef {{ stacks?: number[], other_stacks?: number[], table_stacks?: number[], seats?: number[], moving_button?: boolean }} TableArgs */

/** The models: value, label, tooltip. */
export const MODELS = [
  ['chip', 'Chip EV', 'A chip is worth a chip: cash games, and tournaments far from the money'],
  ['icm', 'ICM', 'Prize money by stacks. With the other tables\' stacks: the whole field'],
  ['satellite', 'Satellite', 'Equal seats, or a target stack that wins one'],
  ['fgs', 'FGS', 'ICM after the next hands: the blinds that are coming count. Suits most tables'],
  ['continuation', 'Continuation', 'Experiment, only for the last 2 to 4 players: the rest of the tournament solved as push or fold. About a minute before the solve'],
];
/** What the messages call each model. @type {Record<string, string>} */
const MODEL_NAMES = { fgs: 'FGS', continuation: 'Continuation', satellite: 'Satellite' };
/** @param {Form} f */
export const isTournament = (f) => f.model !== 'chip';
/** The models that play the next hands, so they need the seats and the blinds. @param {Form} f */
export const playsOn = (f) => f.model === 'fgs' || f.model === 'continuation';
/** Whether a target stack wins the seat (American satellite). @param {Form} f */
const isMilestone = (f) => f.model === 'satellite' && String(f.satTarget ?? '').trim() !== '';

/**
 * What a seat is worth where a player's EV is his chance of a seat times that, else null: every prize is a seat, and nothing else pays (no cash
 * behind the seats, no bounty). `equity`: the solve's own; `form`: where it came from one, how many of the prizes are seats.
 * @param {GivenEquity | null | undefined} equity @param {Form | null} [form]
 */
export function seatValueOf(equity, form = null) {
  const bounty = equity?.bounty;
  if (!equity || (equity.other_bounty ?? 0) > 0 || (bounty && (bounty.bounties || [bounty.amount ?? 0]).some((x) => x > 0))) return null;
  if (equity.model === 'satellite') return equity.seat_value && !(equity.extra || []).some((x) => x > 0) ? equity.seat_value : null;
  const prizes = (equity.payouts || []).filter((x) => x > 0);
  const seats = Number(form?.satSeats) > 0 ? Number(form?.satSeats) : Infinity; // cash as large as a seat is no seat
  return prizes.length && prizes.length <= seats && prizes.every((x) => x === prizes[0]) ? prizes[0] : null;
}

/** The kinds of ante, as nash names them. @type {Array<[string, string]>} */
export const ANTES = [['regular', 'Every player'], ['bb_blind_first', 'BB ante, short BB pays the blind first'], ['bb_ante_first', 'BB ante, short BB pays the ante first']];
/** What the form asks for the next hands: nothing is chosen for the user. @type {Array<[string, string]>} */
export const ANTE_CHOICES = [['', 'Choose'], ['none', 'None'], ...ANTES.slice(1), ANTES[0]];
/** Before a solve: every solve is kept, and a file says the ante of its hand (the owner, 2026-12-26: 0 is fine, blank is not). `name`: the model that plays the
 *  next hands with it. (It goes out beside the blinds: amounts.js sayBlinds.)
 *  @param {Form} f */
export function asksAnte(f, name = '') {
  if (!f.anteType) fail('ante', name ? `${name} plays the next hands, and the form does not say their ante.` : 'The form does not say the ante.', 'Choose None, a big blind ante or an ante from every player.');
  if (anteWithoutSize(f)) fail('ante', name ? `${name}: the ante of the next hands has no size.` : 'The ante has no size.', 'Enter it, or choose None.');
}
/** @param {string} t */
const ofTheTable = (t) => t === 'bb_blind_first' || t === 'bb_ante_first';
/** @param {string} a @param {string} b */
const paysAlike = (a, b) => a === b || (ofTheTable(a) && ofTheTable(b));
/** Who pays the raised level's ante: who pays today's, or where there is none now the one chosen for it. @param {Form} f */
const raisedPayer = (f) => (noAnte(f) ? f.nextAnteType : f.anteType) || '';
/** Another ante chosen in the form, or (`raised`) who pays the raised level's where there is none now. A size for the whole table is none per player: it stays
 *  between the two big blind antes only, the raised level's too, which the same players pay.
 *  @param {Form} f @param {string} type @param {{ raised?: boolean }} [options] */
export function chooseAnte(f, type, { raised = false } = {}) {
  const was = raisedPayer(f);
  if (raised) f.nextAnteType = type;
  else {
    // (A size nobody is said to post keeps it for the one chosen.)
    if (type === 'none' || (f.anteType && !paysAlike(f.anteType, type))) f.ante = '';
    f.anteType = type;
    // (None now: who pays the raised one stays as it was.)
    f.nextAnteType = noAnte(f) ? was : '';
  }
  if (was && !paysAlike(was, raisedPayer(f))) f.nextAnte = '';
}
/** Another size of today's ante. At 0 there is none now, as with None: who would have paid it pays the raised one, until another is chosen.
 *  @param {Form} f @param {Typed} size */
export function sizeAnte(f, size) {
  const [had, was] = [noAnte(f), raisedPayer(f)];
  f.ante = size ?? '';
  if (noAnte(f) !== had) f.nextAnteType = had ? '' : was;
  if (was && !paysAlike(was, raisedPayer(f))) f.nextAnte = '';
}
export const BOUNTIES = [['none', 'No bounties'], ['pko', 'Progressive KO'], ['ko', 'Knockout'], ['mystery', 'Mystery']];

/** The fields of the postflop form that belong to the payout model, with their defaults. */
export const PAYOUT_DEFAULTS = {
  model: 'chip', payouts: '',
  // Stacks: a list (the two players', then the others'), or by seat (`seated`): every seat's in preflop order, the big
  // blind last; the two players' places are then their positions.
  seated: false, behind: '', others: '', table: '', deadSb: false,
  // The other tables: their stacks, and what they were generated from. How the ICM of a field is computed.
  fieldStacks: '', fieldLeft: '', fieldAvg: '', mttMethod: 'auto',
  satSeats: '', satValue: 1, satExtra: '', satTarget: '',
  bountyMode: 'none', koAmount: '', bounties: '', pkoFactor: 50, otherBounty: '', mysteryPool: '', mysteryEnvelopes: '',
  // The next hands (FGS, continuation): blinds, ante, the button after a bust-out.
  sb: 0.5, ante: '', anteType: '', movingButton: false,
  // FGS: hands ahead (blank: automatic, a number, or depth rules), 3-way pots, the next blind level.
  fgsDepth: '', fgsDepth3: '', nextAt: '', nextSb: '', nextBb: '', nextAnte: '', nextAnteType: '',
  contPlayers: '', contSteps: '', contPot: '',
};

/** The positions of the players in the pot, first to act after the flop first: the 2-way form's two, or the 3-way form's `live`.
 *  @param {Form} f @returns {string[]} */
export const livePositions = (f) => f.live || [f.oopPos, f.ipPos];

/** @param {string} field @param {string} what @param {string} [fix] @returns {never} */
const fail = (field, what, fix = '') => { throw new Problem(what, { fix, field }); };
/** @param {unknown} x */
const blank = (x) => x == null || String(x).trim() === '';
/** @param {unknown} x */
const numberIn = (x) => (blank(x) || !Number.isFinite(Number(x)) ? null : Number(x));
/** The numbers of a list ("50, 30 20", "500,300,200"). A comma without a space is a thousands separator only where something
 *  else separates the numbers ("1,234,567; 800,000"), or where a group could not be a number of its own ("10,000").
 *  @param {unknown} text */
export function numbersIn(text) {
  const t = String(text ?? '').trim();
  const thousands = /;|,\s|[^,\s]\s+[^,\s]/.test(t) || /^\d{1,3}(,\d{3})*,0\d\d(,\d{3})*$/.test(t);
  return (thousands ? t.replace(/(\d),(?=\d{3}(?!\d))/g, '$1') : t).split(/[,;\s]+/).filter(Boolean).map(Number);
}
/** The bet sizes of a list ("33, 125 200%", "b50"), % of the pot, as they are typed. A comma always stands between two: no size has thousands.
 *  @param {unknown} text */
export const sizesIn = (text) => numbersIn(String(text ?? '').replace(/,/g, ' ').replace(/(^|[;\s])b(?=\d)/gi, '$1').replace(/\s*%(?=$|[;\s])/g, ' '));
/** @param {number} x */
export const round = (x) => Math.round(x * 1e4) / 1e4;
/** Chips (or dollars) as big blinds; null for none. @param {number | null | undefined} chips @param {number} bigBlind */
export const inBb = (chips, bigBlind) => (chips == null || !(bigBlind > 0) ? null : bigBlind === 1 ? Number(chips) : round(chips / bigBlind));

/** The form's stacks are entered by seat: chosen, or needed by the model. @param {Form} f */
export const bySeat = (f) => isTournament(f) && (!!f.seated || playsOn(f));

/** The players at this table, as the form has them. @param {Form} f */
export const tableSize = (f) => (bySeat(f) ? numbersIn(f.table).length : livePositions(f).length + numbersIn(f.others).filter((x) => x > 0).length);

/** The players dealt in, as far as who folded says it: the charts' table, the preflop line's folds and the two. @param {Form} f */
export function dealtIn(f) {
  const b = f.folded;
  if (!b) return Number(f.dealt) || (isTournament(f) && tableSize(f) > livePositions(f).length ? tableSize(f) : 8);
  if (b.default) return b.players || 8;
  return livePositions(f).length + (b?.folded?.length || 0);
}

/** The players with a bounty: every seat, also one listed with nothing left behind (all-in this hand, still in the tournament). @param {Form} f */
const bountyCount = (f) => (bySeat(f) ? numbersIn(f.table).length : livePositions(f).length + numbersIn(f.others).length);

/** Who the bounties belong to, in the order they are entered: the seats, or OOP, IP and the others. @param {Form} f */
export function bountySeats(f) {
  const n = bountyCount(f);
  return Array.from({ length: n }, (_, i) => (bySeat(f) ? positionOf(i, n, f.deadSb) || `Seat ${i + 1}` : livePositions(f)[i] || `Player ${i + 1}`));
}

/** The table resized to `n` seats: the seats keep their stacks counted back from the big blind; new ones get `fill`.
 *  @param {string} text @param {number} n @param {Typed} fill */
export function resizeTable(text, n, fill) {
  const xs = numbersIn(text);
  return (xs.length >= n ? xs.slice(xs.length - n) : [...Array(n - xs.length).fill(Number(Number(fill).toPrecision(12))), ...xs]).join(', ');
}

/** Payouts: the ladder of the form, first place first. @param {Form} f @param {string} name */
function payoutsOf(f, name) {
  const xs = numbersIn(f.payouts);
  if (!xs.length) fail('equity.payouts', `${name}: the payouts are missing.`, 'Enter the prizes, first place first, with commas between them.');
  if (xs.some((x) => !(x >= 0))) fail('equity.payouts', `${name}: one of the payouts is not a number of 0 or more.`, 'Write the prizes with commas between them.');
  if (xs.some((x, i) => i && x > xs[i - 1])) fail('equity.payouts', `${name}: a lower place pays more than the one above it.`, 'Enter first place first.');
  if (!xs.some((x) => x > 0) && (f.model === 'continuation' || (f.bountyMode || 'none') === 'none')) fail('equity.payouts', 'Every payout is 0, so no result is worth more than another.', 'Enter the prizes, first place first, or choose Chip EV.');
  return xs;
}

/** @param {Form} f @returns {Bounty | null} */
function bountyOf(f) {
  if (f.model === 'continuation' || isMilestone(f)) return null;
  const mode = f.bountyMode || 'none';
  if (mode === 'ko') {
    const amount = numberIn(f.koAmount);
    if (amount == null || !(amount > 0)) return fail('equity.bounty.amount', 'Knockout: enter the bounty on every player, above 0.');
    return { type: 'knockout', amount };
  }
  if (mode === 'mystery') {
    // Worth the average envelope still in the draw, the same on every player (as on the Preflop page).
    const pool = numberIn(f.mysteryPool); const n = numberIn(f.mysteryEnvelopes);
    if (pool == null || n == null || !(pool > 0) || !(n >= 1)) return fail('equity.bounty.amount', 'Mystery bounty: enter the money left in the envelopes and how many are left.');
    return { type: 'knockout', amount: pool / Math.round(n) };
  }
  if (mode === 'pko') {
    const n = bountyCount(f);
    const bounties = numbersIn(f.bounties);
    if (bounties.length !== n || bounties.some((x) => !(x >= 0))) fail('equity.bounty.bounties', `Progressive KO: enter ${n} bounties, one for each player at the table (${bountySeats(f).join(', ')}).`);
    const factor = (numberIn(f.pkoFactor) ?? 50) / 100;
    if (!(factor > 0 && factor <= 1)) fail('equity.bounty.factor', 'Progressive KO: the share paid at once is above 0 and at most 100 %.');
    return { type: 'progressive', bounties, factor };
  }
  return null;
}

/** The stacks of the other tables; [] for none or a model that takes none. @param {Form} f */
function fieldOf(f) {
  if (playsOn(f) || isMilestone(f)) return [];
  const xs = numbersIn(f.fieldStacks);
  if (xs.some((x) => !(x > 0))) fail('equity.other_stacks', 'Other tables: stacks above 0, separated by commas.');
  return xs;
}

/** @param {Form} f @param {string} key @param {string} arg @param {string} name @param {number} min @param {number} max */
function whole(f, key, arg, name, min, max) {
  const x = numberIn(f[key]);
  if (blank(f[key])) return null;
  if (x == null || !Number.isInteger(x) || x < min || x > max) return fail(arg, `${name}: a whole number from ${min} to ${max}, or blank.`);
  return x;
}

/** Both players have more behind than the effective stack: an all-in would leave everyone chips, and nobody could bust.
 *  @param {string} arg @param {string} name @param {number[]} both @param {number} eff */
function coversBoth(arg, name, both, eff) {
  const least = Math.min(...both);
  if (least > eff + 1e-3) fail(arg, `${name}: the effective stack is ${eff}, but both players have at least ${least} behind. Correct one of them.`);
}

/** `table`: the stacks as a list or by seat, and what the next hands need. @param {Form} f @returns {TableArgs} */
function tableArgs(f) {
  const name = MODEL_NAMES[f.model] || 'ICM';
  // The 3-way form has no effective stack: the stacks are the seats'.
  const eff = f.live ? 0 : Number(f.stack);
  if (!bySeat(f)) {
    const behind = numbersIn(f.behind);
    if (behind.length && (behind.length !== 2 || behind.some((x) => !(x > 0)))) fail('table.stacks', `${name} needs both players' stacks, or neither.`, 'Enter two numbers, out of position first, or leave the field blank.');
    if (behind.length && Math.min(...behind) < eff - 1e-9) fail('table.stacks', `${name}: a player's stack is smaller than the effective stack.`, 'The effective stack is the shorter of the two: lower it, or raise that player\'s stack.');
    if (behind.length) coversBoth('table.stacks', name, behind, eff);
    const others = numbersIn(f.others);
    if (others.some((x) => !(x >= 0))) fail('table.other_stacks', `${name}: a stack of the other players is not a number of 0 or more.`, 'Enter them with commas between them.');
    return { ...(behind.length ? { stacks: behind } : {}), other_stacks: others };
  }
  const stacks = numbersIn(f.table);
  const n = stacks.length;
  const pos = livePositions(f);
  // (With three or more in the pot one of them may be all-in already.)
  const early = f.live ? pos.map((p) => seatOf(p, n, f.deadSb)) : [];
  if (n < 2 || n > 9 || stacks.some((x, i) => !(x > 0 || (x === 0 && early.includes(i))))) fail('table.table_stacks', `${name}: enter every player's stack behind, 2 to 9 players, each above 0.`);
  const seats = pos.map((p) => seatOf(p, n, f.deadSb));
  seats.forEach((s, i) => { if (s < 0) fail('table.seats', `${name}: there is no ${pos[i]} at a table of ${n}${f.deadSb ? ' with a dead small blind' : ''}.`); });
  if (new Set(seats).size < seats.length) fail('table.seats', `${name}: ${pos.length === 2 ? 'the two players are' : 'two players are'} in the same seat.`);
  seats.forEach((s, i) => { if (stacks[s] < eff - 1e-9) fail('table.table_stacks', `${name}: the stack of the ${pos[i]} (${shown(f, stacks[s])}) is smaller than the effective stack (${shown(f, eff)}).`); });
  if (!f.live) coversBoth('table.table_stacks', name, seats.map((s) => stacks[s]), eff);
  if (!playsOn(f)) return { table_stacks: stacks, seats };
  if (smallOf(f) < 0 || smallOf(f) > blindOf(f)) fail('small_blind', `${name}: the small blind is 0 to 1 big blind.`);
  asksAnte(f, name);
  return { table_stacks: stacks, seats, ...(f.movingButton ? { moving_button: true } : {}) };
}

/** @param {Form} f */
function fgsArgs(f) {
  const depth = String(f.fgsDepth ?? '').trim();
  if (depth && !/^\d+$/.test(depth) && !/[,;]/.test(depth)) fail('equity.depth', 'FGS: hands ahead is a whole number, or blank for automatic.');
  if (/^\d+$/.test(depth) && Number(depth) > 20) fail('equity.depth', 'FGS: at most 20 hands ahead.');
  /** @type {Pick<Extract<Equity, { model: 'fgs' }>, 'depth' | 'depth_rules' | 'depth_3way' | 'next_level'>} */
  const out = depth ? (/^\d+$/.test(depth) ? { depth: Number(depth) } : { depth_rules: depth }) : {};
  const d3 = whole(f, 'fgsDepth3', 'equity.depth_3way', 'FGS, 3-way pots', 0, 20);
  if (d3 != null) out.depth_3way = d3;
  if (![f.nextAt, f.nextSb, f.nextBb, f.nextAnte].every(blank)) {
    const [at, sb, bb, ante] = [f.nextAt, f.nextSb, f.nextBb, f.nextAnte].map(numberIn);
    if (at == null || !(Number.isInteger(at) && at >= 1) || bb == null || !(bb > 0) || sb == null || sb < 0 || (ante != null && ante < 0)) return fail('equity.next_level', 'FGS, the next level: from which hand on (1 or more), and its small and big blind in today\'s big blinds.');
    if (ante == null) return fail('equity.next_level.ante', 'FGS, the next level: its ante is not given.', 'Enter it; 0 for none.');
    if (ante > 0 && noAnte(f) && !f.nextAnteType) fail('equity.next_level.ante', 'FGS, the next level: nobody is said to pay its ante.', 'Choose who posts it.');
    out.next_level = { at_depth: at, big_blind: bb, small_blind: sb, ante };
  }
  return out;
}

/** The payout model of a form as postflop_solve takes it: { equity, table }, {} for chip EV.
 *  @param {Form} f @returns {{ equity?: Equity, table?: TableArgs }} */
export function equityArgs(f) {
  if (!isTournament(f)) return {};
  const table = tableArgs(f);
  const field = fieldOf(f);
  const bounty = bountyOf(f);
  const extra = { ...(bounty ? { bounty } : {}), ...(field.length && bounty?.type === 'progressive' ? { other_bounty: numberIn(f.otherBounty) ?? 0 } : {}) };
  if (f.model === 'satellite') {
    const seats = numberIn(f.satSeats); const value = numberIn(f.satValue) ?? 1;
    if (seats == null || !Number.isInteger(seats) || seats < 1) return fail('equity.seats', 'Satellite: enter how many seats are won.');
    if (!(value > 0)) fail('equity.seat_value', 'Satellite: a seat is worth more than 0.');
    const cash = numbersIn(f.satExtra);
    if (cash.some((x) => !(x >= 0))) fail('equity.extra', 'Satellite: the prizes after the seats are numbers of at least 0.');
    /** @type {Extract<Equity, { model: 'satellite' }>} */
    const out = { model: 'satellite', seats, seat_value: value, ...(cash.length ? { extra: cash } : {}) };
    if (isMilestone(f)) {
      const target = numberIn(f.satTarget);
      if (target == null || !(target > 0)) return fail('equity.milestone.target', 'Satellite: the target stack is above 0, in big blinds.');
      return { equity: { ...out, milestone: { target } }, table };
    }
    const left = tableSize(f) + field.length;
    if (seats >= left) fail('equity.seats', `Satellite: ${seats} seats and ${left} players left: everyone has one. Enter the other stacks, or fewer seats.`);
    return { equity: { ...out, ...(field.length ? { other_stacks: field } : {}), ...extra }, table };
  }
  const payouts = payoutsOf(f, MODEL_NAMES[f.model] || 'ICM');
  if (f.model === 'fgs') return { equity: { model: 'fgs', payouts, ...fgsArgs(f), ...extra }, table };
  if (f.model === 'continuation') {
    const players = whole(f, 'contPlayers', 'equity.players', 'Continuation, players solved', 2, 4);
    const steps = whole(f, 'contSteps', 'equity.steps', 'Continuation, grid', 6, 400);
    const most = whole(f, 'contPot', 'equity.max_active', 'Continuation, players in a pot', 2, 3);
    return { equity: { model: 'continuation', payouts, ...(players != null ? { players } : {}), ...(steps != null ? { steps } : {}), ...(most != null ? { max_active: most } : {}) }, table };
  }
  if (!field.length) return { equity: { model: 'icm', payouts, ...extra }, table };
  return { equity: { model: 'mtt_icm', payouts, other_stacks: field, ...extra, ...(f.mttMethod && f.mttMethod !== 'auto' ? { method: f.mttMethod } : {}) }, table };
}

/** What is entered but does not count under the chosen model, in words; '' for nothing. @param {Form} f */
export function unusedText(f) {
  if (!isTournament(f)) return '';
  const field = (playsOn(f) || isMilestone(f)) && numbersIn(f.fieldStacks).length;
  const bounty = (f.model === 'continuation' || isMilestone(f)) && (f.bountyMode || 'none') !== 'none';
  const what = [field ? 'the other tables' : '', bounty ? 'the bounties' : ''].filter(Boolean).join(' and ');
  return what ? `Not used with ${isMilestone(f) ? 'a target stack' : f.model === 'fgs' ? 'FGS' : 'the continuation model'}: ${what}` : '';
}

/** The seats' stacks as a list, with the bounties in the list's order (OOP, IP, the others); false: a position has no seat. @param {Form} f */
export function listTheSeats(f) {
  const [stacks, bounties] = [numbersIn(f.table), numbersIn(f.bounties)];
  const two = [f.oopPos, f.ipPos].map((p) => seatOf(p, stacks.length, f.deadSb));
  if (two.some((s) => s < 0) || two[0] === two[1]) return false;
  const rest = stacks.map((_, i) => i).filter((i) => !two.includes(i));
  f.behind = two.map((i) => stacks[i]).join(', ');
  f.others = rest.map((i) => stacks[i]).join(', ');
  if (bounties.length === stacks.length) f.bounties = [...two, ...rest].map((i) => bounties[i]).join(', ');
  return true;
}

/** Where the table stands: "19 left, 18 paid", '' for chip EV or an unfinished form. @param {Form} f */
export function standing(f) {
  if (!isTournament(f)) return '';
  const left = tableSize(f) + (playsOn(f) || isMilestone(f) ? 0 : numbersIn(f.fieldStacks).length);
  const paid = f.model === 'satellite' ? numberIn(f.satSeats) || 0 : numbersIn(f.payouts).filter((x) => x > 0).length;
  if (left < 2 || !paid) return '';
  return `${left.toLocaleString('en-US')} left, ${paid.toLocaleString('en-US')} ${f.model === 'satellite' ? 'seats' : 'paid'}`;
}

// ---------- and back: a request as form fields ----------

/** @param {number[]} xs @param {number} bb */
const list = (xs, bb) => xs.map((x) => inBb(x, bb)).join(', ');

/** @param {GivenEquity['bounty']} b @param {number | undefined} other */
function bountyFields(b, other) {
  if (!b) return {};
  if (b.type === 'knockout') return { bountyMode: 'ko', koAmount: b.amount };
  return { bountyMode: 'pko', bounties: (b.bounties ?? []).join(', '), pkoFactor: round((b.factor ?? 0.5) * 100), otherBounty: other || '' };
}

/**
 * A payout model as form fields. `at` = { others, behind } the stacks as a list (every other stack at the table, and the
 * two players' own, out of position first), or { table: { stacks, seats: [oop, ip],
 * moving_button, deadSb, straddle } } the seating, stacks in preflop order; chips, at `bigBlind` a big blind. `note` says
 * what the form cannot hold; the fields are then chip EV.
 * @param {GivenEquity | null | undefined} equity @param {Around} at @param {number} bigBlind @returns {Form}
 */
export function equityFields(equity, at, bigBlind) {
  if (!equity || equity.model === 'chip_ev') return {};
  const on = equity.model === 'fgs' || equity.model === 'continuation';
  const t = at.table;
  const label = equity.model === 'fgs' ? 'FGS' : equity.model;
  if (on && !t) return { note: `chip EV: this ${label} spot does not say who sits where` };
  if (on && t?.straddle && t.straddle !== 'off') return { note: `chip EV: this form has no straddle for the next hands of ${label === 'FGS' ? 'FGS' : 'the continuation model'}` };
  let seats = null;
  if (t && t.stacks.every((x, i) => x > 0 || (x === 0 && t.early?.includes(i)))) {
    const n = t.stacks.length;
    const [oopPos, ipPos] = t.seats.map((i) => positionOf(i, n, t.deadSb));
    if (oopPos && ipPos) seats = { seated: true, table: list(t.stacks, bigBlind), oopPos, ipPos, deadSb: !!t.deadSb };
  }
  if (on && !seats) return { note: `chip EV: this form has no name for a seat of this ${label} spot` };
  // Without a seat for everyone the stacks go in as a list; bounties by seat are then put in the list's order.
  let bounty = equity.bounty;
  if (!seats) {
    if (!at.others && !at.behind) return { note: 'chip EV: this form has no name for a seat of this spot' };
    if (t && bounty?.type === 'progressive') { const of = bounty.bounties ?? []; bounty = { ...bounty, bounties: [...t.seats.map((s) => of[s]), ...of.filter((_, i) => !t.seats.includes(i))] }; }
    seats = { seated: false, others: list((at.others || []).filter((x) => x > 0), bigBlind), behind: at.behind ? list(at.behind, bigBlind) : null };
  }
  /** @type {Form} */
  const out = { ...seats, ...bountyFields(bounty, equity.other_bounty) };
  if (equity.other_stacks?.length) out.fieldStacks = list(equity.other_stacks, bigBlind);
  if (equity.model === 'satellite') {
    return { ...out, model: 'satellite', satSeats: equity.seats, satValue: equity.seat_value, satExtra: (equity.extra || []).join(', '), satTarget: equity.milestone ? inBb(equity.milestone.target, bigBlind) : '' };
  }
  out.payouts = (equity.payouts ?? []).join(', ');
  if (on) Object.assign(out, { movingButton: !!t?.moving_button });
  if (equity.model === 'fgs') {
    const rules = equity.depth_rules && equity.depth_rules !== 'auto' ? equity.depth_rules : '';
    const level = equity.next_level;
    return {
      ...out, model: 'fgs', fgsDepth: equity.depth_rules ? rules : equity.depth ?? '', fgsDepth3: equity.depth_3way ?? '',
      ...(level ? { nextAt: level.at_depth, nextBb: inBb(level.big_blind, bigBlind), nextSb: inBb(level.small_blind, bigBlind), nextAnte: inBb(level.ante, bigBlind) ?? '' } : {}),
    };
  }
  if (equity.model === 'continuation') return { ...out, model: 'continuation', contPlayers: equity.players ?? '', contSteps: equity.steps ?? '', contPot: equity.max_active ?? '' };
  return { ...out, model: 'icm', mttMethod: equity.method || 'auto' };
}

/** The stacks of a postflop_solve request as equityFields takes them.
 *  @param {{ stack?: number, equity?: { model?: string } | null, table?: TableArgs | null, seats?: { dead_sb?: boolean } | null }} s @returns {Around} */
export function stacksOf(s) {
  const t = s.table || {};
  const blinds = { moving_button: t.moving_button };
  if (t.table_stacks && t.seats) {
    const { table_stacks: all, seats } = t;
    const n = all.length;
    // The last seat but one in position on the flop: the button, after a dead small blind.
    // Any other pair fits both seatings: the request's `seats` say which.
    const deadSb = n > 2 && (seats[1] === n - 2 || !!s.seats?.dead_sb);
    return { table: { stacks: all, seats, deadSb, ...blinds }, behind: seats.map((i) => all[i]), others: all.filter((_, i) => !seats.includes(i)) };
  }
  const others = t.other_stacks || [];
  const behind = t.stacks || [s.stack ?? 0, s.stack ?? 0];
  // Two players at the table are seated: the button is the small blind and acts last after the flop.
  const on = s.equity?.model === 'fgs' || s.equity?.model === 'continuation';
  return { behind: t.stacks, others, ...(on && !others.some((x) => x > 0) ? { table: { stacks: [behind[1], behind[0]], seats: [1, 0], deadSb: false, ...blinds } } : {}) };
}
