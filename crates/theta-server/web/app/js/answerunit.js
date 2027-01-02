// theta app: the unit the amounts of an answer are shown in. A question goes out in the game's own chips with its blinds (amounts.js) and its answer is in
// chips; where the page shows big blinds, the answers of a spot are divided by its big blind as they arrive (api.js), so everything that draws them,
// compares them or takes their averages has one unit. By which big blind: the question's own that was sent, or the one the opened file says; never what
// the form has by the time the answer is there. No DOM; tested in node against the solver (tests/amounts.rs).
//
//   setView({ unit, big, payouts })        the unit on screen; the open spot's big blind, and whether its EVs are prize money
//   inView(operation, args, result)        the same object, its amounts in the unit
//   unitOf(spot, unit)                    how a report's amounts are shown (its answers stay in the chips of its spot): { suffix, per }
//   reUnit(result, was)                    an answer kept from before, in the unit of now; `was`: viewed() of then, or arrived()

/** The unit on screen, the open spot's big blind, and whether its EVs are prize money. @typedef {{ unit: string, big: number, payouts: boolean }} View */
/** What amounts are divided by. @typedef {{ per: number, payouts: boolean }} Per */
/** @typedef {{ big_blind?: number | null, equity?: { model?: string } | null }} Spot */

/** @type {View} */
const NONE = { unit: 'bb', big: 1, payouts: false };
let view = NONE;
/** @param {unknown} big */
const perOf = (big) => (view.unit === 'bb' ? Number(big) || 1 : 1);
/** @type {(v?: { unit?: string, big?: unknown, payouts?: boolean }) => void} */
export const setView = (v = {}) => { view = { ...NONE, ...v, big: Number(v.big) || 1 }; };
/** `per`: chips in the unit on screen, for the bets named in the open spot's lines. */
export const viewNow = () => ({ ...view, per: perOf(view.big) });
/** What a kept answer needs to be shown in another unit later: the open spot's, and of an answer to the question `args` that came in just now. */
export const viewed = () => ({ per: perOf(view.big), payouts: view.payouts });
/** @type {(args: Spot | null | undefined) => Per} */
export const arrived = (args) => ({ per: perOf(args?.big_blind), payouts: pays(args || {}) });

/** For answers that are kept as they came (flop reports, Best size) and shown in the page's unit: chips in it, and its name after a number.
 *  @param {Spot | null | undefined} spot */
export const unitOf = (spot, unit = view.unit) => (unit === 'chips' ? { suffix: ' chips', per: 1 } : { suffix: 'bb', per: Number(spot?.big_blind) || 1 });

/** The spots of this page by handle: their big blind, and whether they pay prizes. @type {Map<string, Pick<View, 'big' | 'payouts'>>} */
const spots = new Map();
/** @param {Spot} spot */
const pays = (spot) => !!spot.equity && spot.equity.model !== 'chip_ev';

/** Amounts of chips, under every model. Names of actions and lines (b32500) stay the solver's. */
const CHIPS = new Set(['pot', 'stack', 'amount', 'to', 'street_to', 'to_call', 'behind', 'put', 'smallest_bet', 'pot_start', 'invested', 'eqr_pot', 'chip_ev', 'hand_chip_ev', 'cste', 'chips_in_play', 'chips_per_payout']);
/** What is chips under chip EV and prize money under payouts. */
const VALUES = new Set(['ev', 'other_ev', 'action_ev', 'hand_ev', 'hand_evs', 'game_value', 'best_response', 'exploitability', 'gain', 'pot_value', 'pot_swing', 'worth', 'node_ev', 'node_ev_change', 'best_ev', 'parts', 'bet_parts',
  'ev_vs_read', 'ev_vs_adapting', 'ev_vs_mix', 'worst_case', 'villain_best_response', 'gaps', 'incentives', 'best_response_gain', 'max_gain']);
/** The question as it was asked. */
const ASKED = new Set(['spot', 'file_info', 'saved', 'loaded']);

/** @param {number} x */
const short = (x) => String(Math.round(x * 100) / 100);
/** @param {unknown} text @param {number} per */
const named = (text, per) => String(text).replace(/\b(Bet|Call|Raise|Raise to|All-in) (\d+(?:\.\d+)?)(?![\d.]*%)/g, (_, a, x) => `${a} ${short(Number(x) / per)}`);
/** @type {(v: any, per: number) => any} (any: an answer's own parts, whatever they are) */
function all(v, per) {
  if (typeof v === 'number') return v / per;
  if (Array.isArray(v)) return v.map((x) => all(x, per));
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, k === 'path' ? x : all(x, per)]));
  return v;
}
/** @type {(v: any, of: Per, kinds?: boolean) => void} (any: as above) */
function walk(v, { per, payouts }, kinds = false) {
  if (Array.isArray(v)) { v.forEach((x, i) => { if (x && typeof x === 'object') walk(x, { per, payouts }, kinds); else if (typeof x === 'string') v[i] = x; }); return; }
  for (const [k, x] of Object.entries(v)) {
    if (x == null || ASKED.has(k)) continue;
    // (Its gains are shares of the pot; `gain` elsewhere is an amount.)
    if (k === 'quality') { if (!payouts && x.about_equal_ev != null) x.about_equal_ev /= per; continue; }
    // (WHY's amounts are parts of an EV.)
    const value = VALUES.has(k) || (k === 'amount' && kinds) || (k === 'values' && Array.isArray(x)) || (k === 'change' && v.node_ev_change);
    if (value ? !payouts : CHIPS.has(k)) v[k] = all(x, per);
    else if (value) continue;
    else if (k === 'label') v[k] = named(x, per);
    else if (k === 'summary' && Array.isArray(x)) v[k] = x.map((t) => named(t, per));
    else if (typeof x === 'object') walk(x, { per, payouts }, kinds || k === 'from' || k === 'who');
  }
}
/** Questions about another spot than the open one: a report's answer is shown by its own blinds (unitOf), Auto sizes says its figures in them itself. */
const OWN = /^postflop_(report|best_size|auto_sizing)/;
/** @type {(op: string, args: any, result: any) => any} (any: the question and answer of any operation; api.js `call` has their types) */
export function inView(op, args, result) {
  if (!result || typeof result !== 'object' || !op.startsWith('postflop_') || OWN.test(op)) return result;
  // The question that was sent, a file's own words, a spot asked for before; else it is of the open spot (a step of its ladder).
  const spot = args?.pot > 0 ? args : result.spot?.pot > 0 ? result.spot : null;
  const of = spot ? { big: Number(spot.big_blind) || 1, payouts: pays(spot) } : spots.get(args?.handle) || view;
  if (typeof result.handle === 'string') spots.set(result.handle, { big: of.big, payouts: of.payouts });
  return by(result, perOf(of.big), of.payouts);
}
/** @type {<R>(result: R, per: number, payouts: boolean) => R} */
const by = (result, per, payouts) => { if (per !== 1) walk(result, { per, payouts }); return result; };
/** @type {<R>(result: R, was: Per | null | undefined) => R} */
export const reUnit = (result, was) => (result && was ? by(result, viewed().per / was.per, was.payouts) : result);
