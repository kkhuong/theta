// theta app: what a person types as an amount, a list of amounts, bet sizes, a lobby's payouts or blinds, read in one place for every form and tool: numbers go to
// the server as numbers. No DOM; tests/typed.mjs is its table.
//
// American numbers only (the owner, 2027-01-01): a point is the decimal point, a comma stands between thousands in groups of three.
//   1,000   12,500.50   12.500   $1,000   2.5K     read: 1000, 12500.5, 12.5, 1000, 2500
//   12,5   1.000,50   1 000                        refused: "Use a point for decimals: 12.5."
// In a list a comma with a space after it, a space, a semicolon or a new line separates; a bare comma does where it cannot stand between thousands (50,30,20).
// What can be read in two ways (500,300,200) is refused, never guessed: a wrong guess is solved and looks like an answer.
import { Problem } from './problem.js';

/** An amount read, null for an empty field; or why not, `mend`: the reason says how to write it. @typedef {{ value: number | null, why?: undefined, mend?: undefined } | { value?: undefined, why: string, mend?: boolean }} Read */
/** Blinds read. `payer`: who posts the ante. @typedef {{ sb: number, bb: number, ante: number, payer: 'bb' | 'all' | 'none' }} Blinds */
/** One line of a lobby's payouts: from place `first` to `last`, a prize each or a percentage of the prize pool. @typedef {{ first: number, last: number, prize: number, percent: boolean }} Band */

const AMERICAN = /^(?:\d+|[1-9]\d{0,2}(?:,\d{3})+)(?:\.\d*)?$|^\.\d+$/;
const MANY = { k: 1e3, m: 1e6 };
/** To the millionth, as amounts are counted (12.5 big blinds of 1 are 12.5 chips). @param {number | string} x */
export const exact = (x) => Number(Number(x).toFixed(6));
/** A number for people to read: 1,234,567.5. @param {number} x */
export const withCommas = (x) => x.toLocaleString('en-US', { maximumFractionDigits: 6 });

/** A number as the app writes it into a field: what is no number leaves it empty. @param {unknown} x */
export const plain = (x) => (typeof x === 'number' && !Number.isFinite(x) ? '' : String(x ?? ''));

/** @param {string} t @returns {Read & { why: string }} */
const noNumber = (t) => ({ why: `"${t}" is not a number.` });
/** Why digits with marks between them are no number here: how to write the one that is meant, where that is clear. @param {string} t @param {string} [sign] before them @param {string} [many] the K or M after them @returns {Read & { why: string }} */
function whyNot(t, sign = '', many = '') {
  const mend = (/** @type {string} */ why, /** @type {string} */ number) => ({ why: `${why} ${sign}${number}${many}.`, mend: true });
  if (/^\d*,\d+$/.test(t)) return mend('Use a point for decimals:', t.replace(',', '.').replace(/^\./, '0.'));
  if (/^\d{1,3}(\.\d{3})+,\d+$/.test(t)) return mend('Use a point for decimals:', t.replaceAll('.', ' ').replace(',', '.').replaceAll(' ', ','));
  if (/^\d{1,3}(\.\d{3}){2,}$/.test(t) || /^\d{1,3}([\s'’]\d{3})+(\.\d+)?$/.test(t)) return mend('Write', t.replace(/[\s'’.](?=\d{3}(?!\d))/g, ','));
  return noNumber(`${sign}${t}${many}`);
}

/** One amount: "1,000", "12.5", "$1,000.50", "2.5K". @param {unknown} text @returns {Read} */
export function readAmount(text) {
  const t = String(text ?? '').trim();
  if (!t) return { value: null };
  const m = t.match(/^([-−]?)\s*[$€£]?\s*([\d.,\s'’]*[\d.])\s*([kKmM]?)\s*[$€£]?$/);
  if (!m) return noNumber(t);
  if (!AMERICAN.test(m[2])) return whyNot(m[2], m[1] && '-', m[3]);
  const value = Number(m[2].replaceAll(',', ''));
  if (value > Number.MAX_SAFE_INTEGER) return { why: `${t} is too large.`, mend: true };
  const many = MANY[/** @type {'k' | 'm'} */ (m[3].toLowerCase())];
  return { value: (many ? exact(value * many) : value) * (m[1] ? -1 : 1) };
}

/** The same as a number: null for an empty field, NaN for what cannot be read. @param {unknown} text */
export const amountIn = (text) => { const r = readAmount(text); return r.why ? NaN : r.value ?? null; };

/** A comma that may stand between thousands: one to three digits before it, three after. */
const THOUSANDS = /(?:^|,)[1-9]\d{0,2},\d{3}(?!\d)/;
/** One entry of a list with bare commas in it. `alone`: nothing else is in the list. @param {string} part @param {boolean} alone @returns {{ values: number[], why?: string, mend?: boolean }} */
function withBareCommas(part, alone) {
  const bare = part.replace(/^[$€£]/, '');
  const pieces = bare.split(',');
  if (/^\d{1,3}(\.\d{3})+,\d+$/.test(bare)) return { values: [NaN], ...whyNot(bare) }; // (1.000,50 is not 1 and 50.)
  if (!THOUSANDS.test(bare)) {
    const all = pieces.filter(Boolean).map(readAmount);
    const bad = all.find((x) => x.why);
    return bad ? { values: [NaN], why: bad.why, mend: bad.mend } : { values: all.map((x) => Number(x.value)) };
  }
  const whole = readAmount(bare).value;
  // An entry never begins with 00: that comma is a thousands comma. Another one is, where the entries beside it are apart already.
  const clear = /^00/.test(pieces[pieces.length - 1]) || (pieces.length === 2 && !alone);
  if (whole != null && clear) return { values: [whole] };
  return { values: [NaN], mend: true, why: `"${part}" can be read in two ways. Put a space after each comma between two numbers${whole != null ? `, or write ${whole}` : `: ${pieces.join(', ')}`}.` };
}

/**
 * A list of amounts: "50, 30, 20", "50,30,20", "$1,000 $500", "1,000, 500, 250", one per line. `values` has NaN where a part is not read, `why` says which, `mend` that it says how to write it;
 * `shown`: the numbers, where a comma could have been meant otherwise, for the field to say.
 * @param {unknown} text @returns {{ values: number[], why?: string, mend?: boolean, shown?: string }}
 */
export function readList(text) {
  const parts = String(text ?? '').replace(/([$€£])\s+(?=\d)/g, '$1').split(/[;\s]+/).map((x) => x.replace(/%/g, '').replace(/,$/, '')).filter(Boolean);
  /** @type {number[]} */
  const values = [];
  /** @type {{ why?: string, mend?: boolean }} */
  let wrong = {};
  let say = false;
  for (const part of parts) {
    const one = /^0\d/.test(part) ? noNumber(part) : readAmount(part);
    const r = part.includes(',') ? withBareCommas(part, parts.length === 1) : { values: [one.value ?? NaN], why: one.why, mend: one.mend };
    if (r.why) { if (!wrong.why) wrong = { why: r.why, mend: r.mend }; }
    else if (/^\d+,\d{1,2}$/.test(part)) say = true; // (12,5 is 12 and 5 here; who means 12.5 sees it.)
    else if (part.includes(',') && r.values.length === 1) say = true;
    values.push(...r.values);
  }
  return { values, ...(wrong.why ? wrong : say && values.length > 1 ? { shown: values.map(withCommas).join(' · ') } : {}) };
}

/** The numbers of a list, NaN for what cannot be read. @param {unknown} text */
export const numbersIn = (text) => readList(text).values;
/** Numbers as a list that is read back as they are; what is no number keeps its place as "?", which no form takes. @param {ReadonlyArray<unknown>} xs @param {string} [between] */
export const listText = (xs, between = ', ') => xs.map((x) => plain(x) || '?').join(between);

/** The parts of a list of sizes: "33,75", "33 75 a", "2.5bb, 3x". A size never reaches 1,000, so every comma separates. @param {unknown} text */
export const sizeParts = (text) => String(text ?? '').replace(/\s+%/g, '%').split(/[,;\s]+/).filter(Boolean);
/** One size as its number: "50", "50%" and "b50"; NaN for what is none. @param {string} part */
export const sizeIn = (part) => amountIn(part.replace(/^b(?=[\d.])/i, '').replace(/%$/, '')) ?? NaN;
/** The sizes of a list. @param {unknown} text */
export const sizesIn = (text) => sizeParts(text).map(sizeIn);
/** How a list of sizes is written: `unit`: what may stand behind a number, `allIn`: the words for all-in, `levels`: with "|" between the raises of each level.
 *  @typedef {{ unit: string, allIn: string[], like: string, levels?: boolean }} SizeNotation */
/** Of the pot, as the solver reads a menu (theta-study's size_tokens). @type {SizeNotation} */
export const POT_SIZES = { unit: '%', allIn: ['a', 'allin', 'all-in', 'jam'], like: '33, 75, a' };
/** @type {SizeNotation} */
export const POT_RAISES = { ...POT_SIZES, levels: true };
/** Of a raise before the flop and after it, each with its own unit or the field's. @type {SizeNotation} */
export const RAISE_SIZES = { unit: 'bb|x|%|g|e', allIn: ['all-in', 'allin', 'ai'], like: '3, 5 (or 2.5bb, 3x, 75%, all-in)' };
/** One size of such a list; null for what is none. @param {string} part @param {SizeNotation} notation @returns {{ allIn: true } | { allIn?: undefined, size: number, unit: string } | null} */
export function sizeAs(part, { unit, allIn }) {
  const t = part.toLowerCase();
  if (allIn.includes(t)) return { allIn: true };
  const m = t.match(new RegExp(`^b?(\\d+(?:\\.\\d*)?|\\.\\d+)(${unit})?$`));
  return m && Number(m[1]) > 0 ? { size: Number(m[1]), unit: m[2] ?? '' } : null;
}
/** A comma without a space that can be meant as the decimal point: 2,5 and 2,25, not 33,75. */
const MAYBE_DECIMAL = /^(?:\d+,\d|\d,\d{1,2})$/;
/** A list of sizes as a field looks at it: `why` a part is none, or `shown`: what was read, where a comma could have been meant otherwise.
 *  @param {unknown} text @param {SizeNotation} notation @returns {{ why?: string, shown?: string }} */
export function readSizes(text, notation) {
  const typed = notation.levels ? String(text ?? '').replaceAll('|', ' ') : String(text ?? '');
  const parts = sizeParts(typed);
  const wrong = parts.find((part) => !sizeAs(part, notation));
  if (wrong !== undefined) return { why: noSize(wrong, notation.like) };
  return typed.split(/[;\s]+/).some((part) => MAYBE_DECIMAL.test(part)) ? { shown: parts.join(' · ') } : {};
}
/** @param {string} part @param {string} like */
const noSize = (part, like) => `"${part}" is not read here. Write numbers like ${like}.`;
/** The part of a list of sizes that is none, said; null: all are read. `fits`: what else a size has to be, `like`: how the list is written. @param {unknown} text @param {(size: number) => boolean} [fits] @param {string} [like] */
export function whyNoSizes(text, fits = (size) => size > 0, like = '33, 66') {
  const wrong = sizeParts(text).find((part) => !fits(sizeIn(part)));
  return wrong === undefined ? null : noSize(wrong, like);
}

const LIST = 'Write numbers with a comma and a space between them: 1,000, 500, 250.';
/** The numbers of a list, or a Problem that names the part that cannot be read, or is below `least`.
 *  @param {unknown} text @param {string} what "Payouts" @param {{ field?: string | null, above?: boolean }} [options] `above`: 0 is not taken */
export function listIn(text, what, { field = null, above = false } = {}) {
  const { values, why, mend } = readList(text);
  if (why) throw new Problem(`${what}: ${why}`, { fix: mend ? '' : LIST, field });
  const low = values.find((x) => (above ? !(x > 0) : !(x >= 0)));
  if (low !== undefined) throw new Problem(`${what}: ${low} is not ${above ? 'above 0' : '0 or more'}.`, { fix: LIST, field });
  return values;
}

/** The stacks of players at other tables: a 0 is a player who is out, and is left out. @param {unknown} text @param {string} [what] @param {string} [field] */
export const othersIn = (text, what = 'Stacks at the other tables', field = 'equity.other_stacks') => listIn(text, what, { field }).filter((x) => x > 0);

/** Prizes, first place first: a list in which no place pays more than the one above it. @param {unknown} text @param {string} [what] @param {string} [field] */
export function prizesIn(text, what = 'Payouts', field = 'equity.payouts') {
  const xs = listIn(text, what, { field });
  const i = xs.findIndex((x, k) => k > 0 && x > xs[k - 1]);
  if (i > 0) throw new Problem(`${what}: place ${i + 1} pays ${withCommas(xs[i])}, more than the ${withCommas(xs[i - 1])} above it.`, { fix: 'Enter first place first.', field });
  return xs;
}

/** A line of a lobby's payouts: a place ("1", "1st", "#1", "1.") or places ("10-12", "4th-6th", "3 to 4"), then the rest. */
const PLACES = /^\s*#?(\d{1,6})(?:st|nd|rd|th)?(?![\d])(?:\s*(?:[-–—]|to\b)\s*(\d{1,6})(?:st|nd|rd|th)?(?!\d))?[.)]?(?:\s*places?\b)?(.*)$/i;
/**
 * The payouts of a lobby, as pasted: a place or places a line, then the prize ("1  $1,234,567", "10-12  $40,000", "4th-6th\t900 USDT", "1 | 25%"). Lines that do not begin
 * with a place (a heading, a note) are left out; a place whose prize is not read is refused.
 * @param {unknown} text @returns {Band[]}
 */
export function readLobby(text) {
  /** @type {Band[]} */
  const out = [];
  for (const line of String(text ?? '').split('\n')) {
    const m = readAmount(line).value == null ? line.match(PLACES) : null; // (A number alone is no place: the entries, the prize pool.)
    const amount = m?.[3].match(/^[^\d.]*((?:\d|\.\d)[\d.,'’]*(?:[ \u00a0]\d{3}(?!\d))*)\s*([kKmM](?![a-z]))?\s*(%?)/);
    if (!m || !amount) continue;
    const [first, last] = [Number(m[1]), Number(m[2] ?? m[1])];
    if (!(first >= 1 && last >= first)) continue;
    const { value, why } = readAmount(`${amount[1].replace(/[.,]$/, '')}${amount[2] ?? ''}`);
    if (why !== undefined) throw new Problem(`Payouts, place ${first}: ${why}`, { field: 'equity.payouts' });
    out.push({ first, last, prize: Number(value), percent: !!amount[3] });
  }
  if (!out.length) throw new Problem('No payouts are read from this text.', { fix: 'Write a line for each place: the place (1, 1st or 10-12), then the prize.', field: 'equity.payouts' });
  return out;
}

const BLINDS = 'Write the blinds as 100/200(200) for a big blind ante, 100(25)/200(25) for an ante from everyone, 100/200 for none.';
/** An ante behind the blinds, "100/200 (25)", is everybody's where it is under this part of the big blind: no big blind posts so little for the table. */
const EVERYBODYS_ANTE_UNDER = 0.5;
/** Who posts an ante, by the API's `ante_type`; without one every player does. @param {string | null | undefined} anteType @returns {Blinds['payer']} */
export const payerOf = (anteType) => (anteType === 'none' ? 'none' : !anteType || anteType === 'regular' ? 'all' : 'bb');
/** Blinds as the app writes them, read back as they are. @param {Blinds} b @param {(x: number) => string} [say] how a number is written */
export function blindsOf({ sb, bb, ante, payer }, say = plain) {
  const [s, b, a] = [sb, bb, ante].map((x) => say(x));
  if (!(ante > 0) || payer === 'none') return `${s}/${b}`;
  return payer === 'all' ? `${s}(${a})/${b}(${a})` : ante === bb ? `${s}/${b}(${a})` : `${s}/${b} BB ante ${a}`;
}
/** Two blinds that no hand can have are refused. @param {number} sb @param {number} bb */
export function blindsFit(sb, bb) {
  if (!(bb > 0)) throw new Problem('The big blind has to be above 0.', { fix: BLINDS, field: 'ante' });
  if (sb > bb) throw new Problem(`The small blind (${withCommas(sb)}) is larger than the big blind (${withCommas(bb)}).`, { fix: 'Write the small blind first.', field: 'ante' });
}
/**
 * Blinds as rooms and sites write them: 100/200, 100/200(200), 100(25)/200(25), 1000/2000/2000, 1,000-2,000-2,000, 2M/4M(4M), 1000/2000 ante 2000, 1000/2000 BB ante 1000, 100/200 (25).
 * An ante behind the blinds is the big blind's where it is as big, and everybody's where it is small (EVERYBODYS_ANTE_UNDER); one in between could be either, so it is asked for.
 * @param {unknown} text @returns {Blinds}
 */
export function readBlinds(text) {
  // ("100/200 (BB ante 200)" is "100/200 BB ante 200".)
  const t = String(text ?? '').replace(/\s+/g, '').replace(/\(((?:w\/|with)?(?:ante|bba|bbante|bigblindante)[^()]*)\)$/i, '$1');
  /** @param {string} plainText @param {string} [fix] @returns {never} */
  const fail = (plainText, fix = BLINDS) => { throw new Problem(plainText, { fix, field: 'ante' }); };
  if (t.endsWith('(?)')) fail('The blinds do not say the ante.');
  const size1 = '([$€£]?[\\d.,]*\\d[kKmM]?)';
  const blind = `${size1}(?:\\(${size1}\\))?`; // 200, 200(25)
  const named = '(ante|bba|bbante|bigblindante)';
  const behind = `(?:[/–-]|,?(?:w/|with)?${named}[:=]?)${size1}?(ante|bba|bbante)?`; // /200, BB ante 200, w/ante:25, /200 ante
  const m = t.match(new RegExp(`^${blind}[/–-]${blind}(?:${behind})?$`, 'i'));
  if (!m || /[/–-]$/.test(t)) return fail(t ? `"${String(text).trim()}" is not read as blinds.` : 'The blinds are missing.');
  /** @param {string | undefined} x */
  const size = (x) => { if (x === undefined) return null; const r = readAmount(x); return r.why ? fail(r.why, '') : /** @type {number} */ (r.value); };
  const [sb, each, bb, big, third] = [size(m[1]), size(m[2]), size(m[3]), size(m[4]), size(m[6])];
  if (sb == null || bb == null) return fail('The blinds are missing.');
  blindsFit(sb, bb);
  const words = `${m[5] ?? ''}${m[7] ?? ''}`.toLowerCase();
  const byBig = /^b/.test(words);
  if (each != null) {
    if (words || third != null) return fail(`"${String(text).trim()}" is not read as blinds.`);
    if (big != null && big !== each) fail('The two antes are not the same size.');
    return { sb, bb, ante: each, payer: each > 0 ? 'all' : 'none' };
  }
  if (big != null && (words || third != null)) return fail(`"${String(text).trim()}" is not read as blinds.`);
  const ante = big ?? third ?? (byBig ? bb : null);
  if (ante == null) return words ? fail(`"${String(text).trim()}" is not read as blinds.`) : { sb, bb, ante: 0, payer: 'none' };
  if (ante === 0) return { sb, bb, ante, payer: 'none' };
  if (byBig || ante === bb) return { sb, bb, ante, payer: 'bb' };
  if (ante < EVERYBODYS_ANTE_UNDER * bb) return { sb, bb, ante, payer: 'all' };
  return fail(`Who posts the ante of ${withCommas(ante)} is not said.`, `Write ${blindsOf({ sb, bb, ante, payer: 'bb' })} if the big blind posts it for the table, ${blindsOf({ sb, bb, ante, payer: 'all' })} if every player does.`);
}
