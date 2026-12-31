// theta app: the amounts of the 2-way and 3-way pages. The form holds the game's own chips or dollars with its blinds (`f.sb`, `f.bigBlind`; 0.5 / 1 unless
// set, where chips are big blinds), and they go out as they are: nothing is divided by the big blind. "bb" is a way of typing and showing alone
// (`f.amounts`): 2.5 typed in bb at 1/3 is 7.5. No DOM; tested in node (tests/postflop_form.mjs, multiway_form.mjs).
import { setView } from './answerunit.js';
import { numbersIn } from './payouts.js';

// `rules`: of a file that was solved by other rules than this Theta's; a solve that names them is refused here, with the reason.
// `parts_of_a_chip`: of a file whose hand was counted finer or coarser than a new one is; it is solved again as it was.
export const AMOUNTS = { amounts: 'bb', bigBlind: 1, chipsTyped: false, rules: '', parts_of_a_chip: '' };
/** What a form keeps of the file its hand came from, for the next solve: of a form or of a question. */
export const ofTheFile = (x) => Object.fromEntries(['rules', 'parts_of_a_chip'].filter((k) => x?.[k]).map((k) => [k, x[k]]));
export const blindOf = (f) => (Number(f?.bigBlind) > 0 ? Number(f.bigBlind) : 1);
export const inChips = (f) => f?.amounts === 'chips';
export const unitText = (f) => (inChips(f) ? 'chips' : 'bb');

/** To the millionth, as amounts are counted. */
export const exact = (x) => Number(Number(x).toFixed(6));
const blank = (x) => x == null || String(x).trim() === '' || !Number.isFinite(Number(x));

/** The default of "Round bets to": the largest of 1 and 5 times a power of ten that is not over a hundredth of the big blind (0.01 at 1, 0.05 at 5, 50 at 5,000). */
export function stepOf(blind) {
  const most = blind / 100;
  const ten = 10 ** Math.floor(Math.log10(most) + 1e-9);
  return Math.max(0.0001, exact(5 * ten <= most * (1 + 1e-9) ? 5 * ten : ten));
}

/** An amount of the form as its field shows it, and what is typed there as the form keeps it. */
export const shown = (f, x) => (blank(x) || blindOf(f) === 1 ? x : exact(inChips(f) ? x : Number(x) / blindOf(f)));
export function kept(f, typed) {
  if (blank(typed)) return typed;
  if (inChips(f)) { f.chipsTyped = true; return typed; } // (setBlinds)
  f.chipsTyped = false;
  return blindOf(f) === 1 ? typed : chipsOf(typed, blindOf(f));
}
/** Big blinds as chips. A fraction cut off at its fifth digit or later is what a third of a blind looks like (0.333333 at 1/3): the roundest chips that read so. */
export function chipsOf(typed, blind) {
  const x = Number(typed) * blind;
  const digits = (String(typed).split('.')[1] || '').length;
  if (digits < 5) return exact(x);
  for (let d = 0; d < 6; d++) { const r = Number(x.toFixed(d)); if (Math.abs(r - x) <= 0.51 * blind * 10 ** -Math.min(digits, 6)) return r; }
  return exact(x);
}
/** The same for a list of stacks; a list that is not all numbers stays as it is. */
const listOf = (text, change) => { const xs = numbersIn(text); return !xs.length || xs.some((x) => !Number.isFinite(x)) ? text : xs.map(change).join(', '); };
const plain = (f) => inChips(f) || blindOf(f) === 1;
export const shownList = (f, text) => (plain(f) ? text : listOf(text, (x) => shown(f, x)));
export const keptList = (f, text) => { f.chipsTyped = inChips(f); return plain(f) ? text : listOf(text, (x) => kept(f, x)); };

/** The bets in a line (`x-b7.5-c`, `c:b2:c`), `k` times as large; and in the "line" of rules by runout, a text of JSON that may be half typed. */
export const lineBy = (text, k) => String(text ?? '').replace(/(^|[-:])b(\d+(?:\.\d+)?)/g, (_, a, x) => `${a}b${exact(Number(x) * k)}`);
export const rulesBy = (text, k) => (typeof text !== 'string' || k === 1 ? text : text.replace(/("line"\s*:\s*")([^"]*)/g, (_, a, line) => a + lineBy(line, k)));
export const shownRules = (f, text) => (plain(f) ? text : rulesBy(text, 1 / blindOf(f)));
export const keptRules = (f, text) => (plain(f) ? text : rulesBy(text, blindOf(f)));

/** Every field of the forms of both pages that holds amounts, the one list: a number each (`one`), a list as text (`lists`), and those of each player. What is not here
 *  stays as it is when the blinds change; tests/multiway_form.mjs asks of every field of the form which it is. `STEPS` have a default of their own. */
export const AMOUNT_FIELDS = {
  one: ['pot', 'stack', 'rakeCap', 'satTarget', 'ante', 'nextSb', 'nextBb', 'nextAnte', 'fieldAvg', 'maxBet', 'maxBetTotal', 'increment', 'minBet'],
  lists: ['behind', 'others', 'table', 'fieldStacks', 'foldedPut'],
  player: ['stack', 'put'],
};
export const STEPS = ['chipUnit', 'roundTo'];

/** Another size of the blinds. What was typed in chips stays; a spot typed in big blinds stays that, so its chips change. */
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
  const by = (o, key) => { if (o && !blank(o[key]) && o[key] !== NO_MIN_BET) o[key] = exact(Number(o[key]) * k); };
  for (const key of AMOUNT_FIELDS.one) by(f, key);
  for (const key of STEPS) if (f[key] !== undefined && Number(f[key]) !== stepOf(now)) by(f, key);
  for (const key of AMOUNT_FIELDS.lists) if (f[key]) f[key] = listOf(f[key], (x) => exact(x * k));
  for (const p of f.players || []) for (const key of AMOUNT_FIELDS.player) by(p, key);
  if (f.runoutBets) f.runoutBets = rulesBy(f.runoutBets, k);
  if (f.locks?.length) f.locks = f.locks.map((l) => ({ ...l, ...(l.line == null ? {} : { line: lineBy(l.line, k) }), ...(l.strategy ? { strategy: Object.fromEntries(Object.entries(l.strategy).map(([a, r]) => [lineBy(a, k), r])) } : {}) }));
}

/** A smallest bet after the flop is asked for only where a game has one of its own, more than the big blind that the server takes by itself: the one of a cash game,
 *  or of a spot that came with it. */
export const hasMinBet = (f) => !!f.cash || Number(f.minBet) > blindOf(f);
/** The smallest bet of a request as a form field: nothing where it is the big blind. "none" (a tree that has to equal PioSolver's) is kept: nobody is
 *  offered it, and a spot that came with it is solved again as the tree it is. */
export const ownMinBet = (x, big = 1) => (x === NO_MIN_BET || (typeof x === 'number' && x > Number(big)) ? x : null);
export const NO_MIN_BET = 'none';

/** The small blind of a form, chips. */
export const smallOf = (f) => (blank(f?.sb) ? exact(blindOf(f) / 2) : Number(f.sb));

/** An ante with a payer and no size: the form asks for it beside it. A 0 is a size. */
export const anteWithoutSize = (f) => !!f.anteType && f.anteType !== 'none' && (blank(f.ante) || Number(f.ante) < 0);
/** The form says that there is no ante now: None, or a size of 0. */
export const noAnte = (f) => f.anteType === 'none' || (!!f.anteType && !blank(f.ante) && Number(f.ante) === 0);

/** The blinds in a question: said always, so that every answer and file knows what a chip is worth. The ante where the form has one or says that there is
 *  none; not chosen, it is left out (a memory estimate; a solve asks for it first: payouts.js asksAnte). One kind counts for every hand: with none now and an ante at
 *  the raised level, it is who pays that one (`nextAnteType`). */
export function sayBlinds(f, args) {
  Object.assign(args, { small_blind: smallOf(f), big_blind: blindOf(f) }, ofTheFile(f));
  if (noAnte(f)) Object.assign(args, { ante: 0 }, args.equity?.next_level?.ante > 0 && f.nextAnteType ? { ante_type: f.nextAnteType } : {});
  else if (f.anteType && !anteWithoutSize(f)) Object.assign(args, { ante: Number(f.ante), ante_type: f.anteType });
  return args;
}
/** The ante of a question or a hand (`ante`: chips, null: not said) as form fields. What is not said is asked: who posts an ante without a kind, now or at the raised level. */
export function anteFields({ ante, ante_type, equity }) {
  if (ante == null) return { ante: '', anteType: '', nextAnteType: '' };
  if (Number(ante) > 0) return { ante, anteType: ante_type || '', nextAnteType: '' };
  return { ante: '', anteType: 'none', nextAnteType: equity?.next_level?.ante > 0 ? ante_type || '' : '' };
}

/** The ante of a form this browser kept: until 2026-12-26 "every player" with no size (before that no payer at all) was what nobody had chosen, and
 *  with a cash preset there is none, as a click on the preset says. A form of today says what its user chose. */
export function keptAnte(form) {
  if (form.bigBlind !== undefined || (form.anteType ?? 'regular') !== 'regular' || !blank(form.ante)) return form;
  return { ...form, anteType: form.cash ? 'none' : '' };
}

/** The blinds of a question (`big`: its big blind) as form fields; `amounts`: how it is shown (left out: a file in its own chips, 0.5 / 1 in bb). */
export function blindFields(args, big = args.big_blind ?? 1, amounts = big === 1 ? 'bb' : 'chips') {
  return { bigBlind: big, sb: Number(args.small_blind ?? exact(big / 2)), amounts, chipsTyped: amounts === 'chips', rules: args.rules ?? '', parts_of_a_chip: args.parts_of_a_chip ?? '', ...anteFields(args) };
}

/** A cash game's blinds and step into the form: its dollars are the form's from now on. `step`: the page's "Round bets to". */
export function takeGame(f, game, step) {
  // (Without the preset its word that there is no ante goes too.)
  if (!game) { if (f.anteType === 'none') Object.assign(f, { anteType: '', nextAnteType: '', nextAnte: '' }); return; }
  setBlinds(f, { sb: game.sb, bigBlind: game.bb });
  // (Who paid an ante is gone, so the raised one's size is too.)
  Object.assign(f, anteFields({ ante: 0 }), { nextAnte: '' });
  if (game.increment > 0) f[step] = game.increment;
}

/** Shows the spot of the question `args` in the unit of the form (simsmodel.js): by the question's own blinds, whatever the form has by now. */
export const showIn = (f, args) => setView({ unit: unitText(f), big: args?.big_blind, payouts: !!args?.equity && args.equity.model !== 'chip_ev' });
