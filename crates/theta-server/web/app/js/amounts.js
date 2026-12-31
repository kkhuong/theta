// theta app: the amounts of the 2-way and 3-way pages. The form holds the game's own chips or dollars with its blinds (`f.sb`, `f.bigBlind`; 0.5 / 1 unless
// set, where chips are big blinds), and they go out as they are: nothing is divided by the big blind. "bb" is a way of typing and showing alone
// (`f.amounts`): 2.5 typed in bb at 1/3 is 7.5. No DOM; tested in node (tests/postflop_form.mjs, multiway_form.mjs).
import { setView } from './answerunit.js';
import { numbersIn } from './payouts.js';

/** What a field of a form holds: a number, or what somebody typed. @typedef {number | string | null | undefined} Typed */
/** A form of the 2-way or 3-way page. @typedef {Record<string, any>} Form (any: its fields are of every kind and are read and written by their names) */
/** The blinds and the ante of a question. @typedef {{ big_blind?: number | null, small_blind?: number | null, ante?: number | null, ante_type?: string | null, rules?: string | null, parts_of_a_chip?: number | null,
 *  equity?: { model?: string, next_level?: { ante?: number | null } | null } | null }} Asked */

// `rules`: of a file that was solved by other rules than this Theta's; a solve that names them is refused here, with the reason.
// `parts_of_a_chip`: of a file whose hand was counted finer or coarser than a new one is; it is solved again as it was.
export const AMOUNTS = { amounts: 'bb', bigBlind: 1, chipsTyped: false, rules: '', parts_of_a_chip: '' };
/** What a form keeps of the file its hand came from, for the next solve: of a form or of a question.
 *  @param {any} x (any: a form, or a question of any operation) */
export const ofTheFile = (x) => Object.fromEntries(['rules', 'parts_of_a_chip'].filter((k) => x?.[k]).map((k) => [k, x[k]]));
/** @param {Form | null | undefined} f */
export const blindOf = (f) => { const x = Number(f?.bigBlind); return x > 0 ? x : 1; };
/** @param {Form | null | undefined} f */
export const inChips = (f) => f?.amounts === 'chips';
/** @param {Form | null | undefined} f */
export const unitText = (f) => (inChips(f) ? 'chips' : 'bb');

/** To the millionth, as amounts are counted. @param {number | string} x */
export const exact = (x) => Number(Number(x).toFixed(6));
/** @param {unknown} x */
const blank = (x) => x == null || String(x).trim() === '' || !Number.isFinite(Number(x));

/** The default of "Round bets to": the largest of 1 and 5 times a power of ten that is not over a hundredth of the big blind (0.01 at 1, 0.05 at 5, 50 at 5,000).
 *  @param {number} blind */
export function stepOf(blind) {
  const most = blind / 100;
  const ten = 10 ** Math.floor(Math.log10(most) + 1e-9);
  return Math.max(0.0001, exact(5 * ten <= most * (1 + 1e-9) ? 5 * ten : ten));
}

/** An amount of the form as its field shows it, and what is typed there as the form keeps it.
 *  @template {Typed} T @param {Form} f @param {T} x @returns {T | number} */
export const shown = (f, x) => (blank(x) || blindOf(f) === 1 ? x : exact(inChips(f) ? Number(x) : Number(x) / blindOf(f)));
/** @template {Typed} T @param {Form} f @param {T} typed @returns {T | number} */
export function kept(f, typed) {
  if (blank(typed)) return typed;
  if (inChips(f)) { f.chipsTyped = true; return typed; } // (setBlinds)
  f.chipsTyped = false;
  return blindOf(f) === 1 ? typed : chipsOf(/** @type {number | string} */ (typed), blindOf(f));
}
/** Big blinds as chips. A fraction cut off at its fifth digit or later is what a third of a blind looks like (0.333333 at 1/3): the roundest chips that read so.
 *  @param {number | string} typed @param {number} blind */
export function chipsOf(typed, blind) {
  const x = Number(typed) * blind;
  const digits = (String(typed).split('.')[1] || '').length;
  if (digits < 5) return exact(x);
  for (let d = 0; d < 6; d++) { const r = Number(x.toFixed(d)); if (Math.abs(r - x) <= 0.51 * blind * 10 ** -Math.min(digits, 6)) return r; }
  return exact(x);
}
/** The same for a list of stacks; a list that is not all numbers stays as it is. @param {string} text @param {(x: number) => Typed} change */
const listOf = (text, change) => { const xs = numbersIn(text); return !xs.length || xs.some((x) => !Number.isFinite(x)) ? text : xs.map(change).join(', '); };
/** @param {Form} f */
const plain = (f) => inChips(f) || blindOf(f) === 1;
/** @param {Form} f @param {string} text */
export const shownList = (f, text) => (plain(f) ? text : listOf(text, (x) => shown(f, x)));
/** @param {Form} f @param {string} text */
export const keptList = (f, text) => { f.chipsTyped = inChips(f); return plain(f) ? text : listOf(text, (x) => kept(f, x)); };

/** The bets in a line (`x-b7.5-c`, `c:b2:c`), `k` times as large; and in the "line" of rules by runout, a text of JSON that may be half typed.
 *  @param {string | null | undefined} text @param {number} k */
export const lineBy = (text, k) => String(text ?? '').replace(/(^|[-:])b(\d+(?:\.\d+)?)/g, (_, a, x) => `${a}b${exact(Number(x) * k)}`);
/** @template T @param {T} text @param {number} k @returns {T | string} */
export const rulesBy = (text, k) => (typeof text !== 'string' || k === 1 ? text : text.replace(/("line"\s*:\s*")([^"]*)/g, (_, a, line) => a + lineBy(line, k)));
/** @template T @param {Form} f @param {T} text */
export const shownRules = (f, text) => (plain(f) ? text : rulesBy(text, 1 / blindOf(f)));
/** @template T @param {Form} f @param {T} text */
export const keptRules = (f, text) => (plain(f) ? text : rulesBy(text, blindOf(f)));

/** Every field of the forms of both pages that holds amounts, the one list: a number each (`one`), a list as text (`lists`), and those of each player. What is not here
 *  stays as it is when the blinds change; tests/multiway_form.mjs asks of every field of the form which it is. `STEPS` have a default of their own. */
export const AMOUNT_FIELDS = {
  one: ['pot', 'stack', 'rakeCap', 'satTarget', 'ante', 'nextSb', 'nextBb', 'nextAnte', 'fieldAvg', 'maxBet', 'maxBetTotal', 'increment', 'minBet'],
  lists: ['behind', 'others', 'table', 'fieldStacks', 'foldedPut'],
  player: ['stack', 'put'],
};
export const STEPS = ['chipUnit', 'roundTo'];

/** Another size of the blinds. What was typed in chips stays; a spot typed in big blinds stays that, so its chips change.
 *  @param {Form} f @param {{ sb?: number | null, bigBlind?: Typed }} options */
export function setBlinds(f, { sb, bigBlind }) {
  const [was, now] = [blindOf(f), Number(bigBlind) > 0 ? Number(bigBlind) : blindOf(f)];
  const k = now / was;
  // The small blind given, else half of the new big blind where it was half of the old one.
  f.sb = sb ?? (Number(f.sb ?? 0.5 * was) === exact(was / 2) ? exact(now / 2) : f.sb);
  f.bigBlind = now;
  if (k === 1) return;
  f.parts_of_a_chip = ''; // (Other chips: no more the file's count of them.)
  for (const key of STEPS) if (Number(f[key]) === stepOf(was)) f[key] = stepOf(now);
  if (inChips(f) && f.chipsTyped) return;
  /** @param {Form | null} o @param {string} key */
  const by = (o, key) => { if (o && !blank(o[key]) && o[key] !== NO_MIN_BET) o[key] = exact(Number(o[key]) * k); };
  for (const key of AMOUNT_FIELDS.one) by(f, key);
  for (const key of STEPS) if (f[key] !== undefined && Number(f[key]) !== stepOf(now)) by(f, key);
  for (const key of AMOUNT_FIELDS.lists) if (f[key]) f[key] = listOf(f[key], (x) => exact(x * k));
  for (const p of f.players || []) for (const key of AMOUNT_FIELDS.player) by(p, key);
  if (f.runoutBets) f.runoutBets = rulesBy(f.runoutBets, k);
  if (f.locks?.length) f.locks = f.locks.map((/** @type {{ line?: string | null, strategy?: Record<string, unknown> | null }} */ l) => ({ ...l, ...(l.line == null ? {} : { line: lineBy(l.line, k) }), ...(l.strategy ? { strategy: Object.fromEntries(Object.entries(l.strategy).map(([a, r]) => [lineBy(a, k), r])) } : {}) }));
}

/** A smallest bet after the flop is asked for only where a game has one of its own, more than the big blind that the server takes by itself: the one of a cash game,
 *  or of a spot that came with it.
 *  @param {Form} f */
export const hasMinBet = (f) => !!f.cash || Number(f.minBet) > blindOf(f);
/** The smallest bet of a request as a form field: nothing where it is the big blind. "none" (a tree that has to equal PioSolver's) is kept: nobody is
 *  offered it, and a spot that came with it is solved again as the tree it is.
 *  @param {unknown} x @param {number | string} [big] */
export const ownMinBet = (x, big = 1) => (x === NO_MIN_BET || (typeof x === 'number' && x > Number(big)) ? x : null);
export const NO_MIN_BET = 'none';

/** The small blind of a form, chips. @param {Form | null | undefined} f */
export const smallOf = (f) => (blank(f?.sb) ? exact(blindOf(f) / 2) : Number(f?.sb));

/** An ante with a payer and no size: the form asks for it beside it. A 0 is a size. @param {Form} f */
export const anteWithoutSize = (f) => !!f.anteType && f.anteType !== 'none' && (blank(f.ante) || Number(f.ante) < 0);
/** The form says that there is no ante now: None, or a size of 0. @param {Form} f */
export const noAnte = (f) => f.anteType === 'none' || (!!f.anteType && !blank(f.ante) && Number(f.ante) === 0);

/** The blinds in a question: said always, so that every answer and file knows what a chip is worth. The ante where the form has one or says that there is
 *  none; not chosen, it is left out (a memory estimate; a solve asks for it first: payouts.js asksAnte). One kind counts for every hand: with none now and an ante at
 *  the raised level, it is who pays that one (`nextAnteType`).
 *  @template {object} A @param {Form} f @param {A} args */
export function sayBlinds(f, args) {
  const equity = /** @type {Asked} */ (args).equity;
  Object.assign(args, { small_blind: smallOf(f), big_blind: blindOf(f) }, ofTheFile(f));
  if (noAnte(f)) Object.assign(args, { ante: 0 }, (equity?.next_level?.ante ?? 0) > 0 && f.nextAnteType ? { ante_type: f.nextAnteType } : {});
  else if (f.anteType && !anteWithoutSize(f)) Object.assign(args, { ante: Number(f.ante), ante_type: f.anteType });
  return args;
}
/** The ante of a question or a hand (`ante`: chips, null: not said) as form fields. What is not said is asked: who posts an ante without a kind, now or at the raised level.
 *  @param {Asked} options */
export function anteFields({ ante, ante_type, equity }) {
  if (ante == null) return { ante: '', anteType: '', nextAnteType: '' };
  if (Number(ante) > 0) return { ante, anteType: ante_type || '', nextAnteType: '' };
  return { ante: '', anteType: 'none', nextAnteType: (equity?.next_level?.ante ?? 0) > 0 ? ante_type || '' : '' };
}

/** The ante of a form this browser kept: until 2026-12-26 "every player" with no size (before that no payer at all) was what nobody had chosen, and
 *  with a cash preset there is none, as a click on the preset says. A form of today says what its user chose.
 *  @param {Form} form */
export function keptAnte(form) {
  if (form.bigBlind !== undefined || (form.anteType ?? 'regular') !== 'regular' || !blank(form.ante)) return form;
  return { ...form, anteType: form.cash ? 'none' : '' };
}

/** The blinds of a question (`big`: its big blind) as form fields; `amounts`: how it is shown (left out: a file in its own chips, 0.5 / 1 in bb).
 *  @param {Asked} args */
export function blindFields(args, big = args.big_blind ?? 1, amounts = big === 1 ? 'bb' : 'chips') {
  return { bigBlind: big, sb: Number(args.small_blind ?? exact(big / 2)), amounts, chipsTyped: amounts === 'chips', rules: args.rules ?? '', parts_of_a_chip: args.parts_of_a_chip ?? '', ...anteFields(args) };
}

/** A cash game's blinds and step into the form: its dollars are the form's from now on. `step`: the page's "Round bets to".
 *  @param {Form} f @param {{ sb: number, bb: number, increment?: number } | null | undefined} game @param {string} step */
export function takeGame(f, game, step) {
  // (Without the preset its word that there is no ante goes too.)
  if (!game) { if (f.anteType === 'none') Object.assign(f, { anteType: '', nextAnteType: '', nextAnte: '' }); return; }
  setBlinds(f, { sb: game.sb, bigBlind: game.bb });
  // (Who paid an ante is gone, so the raised one's size is too.)
  Object.assign(f, anteFields({ ante: 0 }), { nextAnte: '' });
  if (game.increment != null && game.increment > 0) f[step] = game.increment;
}

/** Shows the spot of the question `args` in the unit of the form (simsmodel.js): by the question's own blinds, whatever the form has by now.
 *  @param {Form} f @param {Asked | null | undefined} args */
export const showIn = (f, args) => setView({ unit: unitText(f), big: args?.big_blind, payouts: !!args?.equity && args.equity.model !== 'chip_ev' });
