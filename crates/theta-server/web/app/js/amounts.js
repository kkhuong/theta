// theta app: amounts in big blinds or in chips on the 2-way and 3-way pages. The form counts in big blinds (`f.pot` is 6.5); with chips chosen
// (`f.amounts`, at `f.blindChips` chips a big blind) its fields show and take chips, and the question goes out in chips, so what is typed is what is
// sent and shown. No DOM; tested in node (tests/postflop_form.mjs, multiway_form.mjs).
import { numbersIn } from './payouts.js';

export const AMOUNTS = { amounts: 'bb', blindChips: '', chipsTyped: false };
/** Chips a big blind where the form is in chips; null: in big blinds. */
export const blindOf = (f) => (f?.amounts === 'chips' && Number(f.blindChips) > 0 ? Number(f.blindChips) : null);
export const unitText = (f) => (blindOf(f) ? 'chips' : 'bb');

/** To the millionth, as amounts are counted: 1/3 of a big blind of 3 is 1 chip. */
const exact = (x) => Number(Number(x).toFixed(6));
const blank = (x) => x == null || String(x).trim() === '' || !Number.isFinite(Number(x));

/** An amount of the form as its field shows it, and what is typed there as the form keeps it. */
export const shown = (f, x) => (blank(x) ? x : exact(Number(x) * (blindOf(f) ?? 1)));
export function kept(f, typed) {
  if (blank(typed) || !blindOf(f)) return typed;
  f.chipsTyped = true; // (setBlind)
  return Number(typed) / blindOf(f);
}
/** The same for a list of stacks; a list that is not all numbers stays as it is. */
const listOf = (text, change) => { const xs = numbersIn(text); return !xs.length || xs.some((x) => !Number.isFinite(x)) ? text : xs.map(change).join(', '); };
export const shownList = (f, text) => (blindOf(f) || /\.\d{7}/.test(text) ? listOf(text, (x) => shown(f, x)) : text);
export const keptList = (f, text) => (blindOf(f) ? listOf(text, (x) => kept(f, x)) : text);

/** A line or an action of the 3-way solver with its bets `k` times larger ("x-b7.5-c"). */
const scaled = (k, fix) => (text) => String(text ?? '').replace(/(^|-)b(\d+(?:\.\d+)?)/g, (_, a, x) => `${a}b${fix(Number(x) * k)}`);
const locksBy = (locks, by) => locks.map((l) => ({ ...l, ...(l.line == null ? {} : { line: by(l.line) }), ...(l.strategy ? { strategy: Object.fromEntries(Object.entries(l.strategy).map(([a, r]) => [by(a), r])) } : {}) }));
/** Nodelocks as the form keeps them (`blind` chips a big blind in them) and as they are sent. */
export const locksKept = (locks, blind) => (blind && blind !== 1 ? locksBy(locks, scaled(1 / blind, (x) => Number(x.toPrecision(15)))) : locks);
export const locksSent = (locks, blind) => locksBy(locks, scaled(blind ?? 1, exact));

/** Another size of the big blind. What was typed in chips stays, so the form's big blinds change; a spot typed in big blinds stays that. */
export function setBlind(f, chips) {
  const k = blindOf(f) / chips;
  f.blindChips = chips;
  if (!f.chipsTyped || !(k > 0) || k === 1) return;
  const by = (o, key) => { if (o && !blank(o[key])) o[key] = Number(o[key]) * k; };
  // (The small blind follows the big one; the 3-way page's bet limits are Advanced settings, in big blinds.)
  for (const key of ['pot', 'stack', 'rakeCap', 'satTarget', 'ante', 'nextSb', 'nextBb', 'nextAnte', 'fieldAvg', ...(f.players ? [] : ['maxBet', 'increment', 'minBet'])]) by(f, key);
  for (const key of ['behind', 'others', 'table', 'fieldStacks']) if (f[key]) f[key] = listOf(f[key], (x) => x * k);
  for (const p of f.players || []) { by(p, 'stack'); by(p, 'put'); }
}

/** A finished question (postflop_solve, postflop_solve_multiway) in the unit of the form. */
export function inUnit(f, args) {
  const blind = blindOf(f);
  if (args.locks?.length) args.locks = locksSent(args.locks, blind);
  if (!blind) return args;
  const by = (o, ...keys) => { for (const k of keys) if (o?.[k] != null) o[k] = Array.isArray(o[k]) ? o[k].map((x) => exact(x * blind)) : exact(o[k] * blind); };
  const blinds = ['big_blind', 'small_blind', 'ante'];
  by(args, 'pot', 'stack', 'chip_unit', 'round_to', 'table_stacks');
  // Copies: parts of a question may be the form's own.
  for (const k of ['caps', 'rake', 'table', 'blinds', 'seats', 'equity']) if (args[k] && typeof args[k] === 'object') args[k] = structuredClone(args[k]);
  if (args.players) args.players = args.players.map((p) => ({ ...p }));
  for (const p of args.players || []) by(p, 'stack', 'invested');
  by(args.caps, 'max_bet', 'max_bet_total', 'bet_increment', 'min_bet');
  by(args.rake, 'cap');
  by(args.table, 'stacks', 'other_stacks', 'table_stacks', ...blinds);
  by(args.blinds, ...blinds);
  by(args.seats, 'big_blind');
  by(args.equity, 'other_stacks');
  by(args.equity?.milestone, 'target');
  by(args.equity?.next_level, ...blinds);
  by(args.equity?.rake, 'cap');
  return args;
}
