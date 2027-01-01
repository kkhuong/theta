// theta app: what a person types as an amount, a list of amounts or blinds, read in one place for every form and tool. No DOM; tests/typed.mjs is its table.
//
// A text that can be read in two ways is refused with both readings, never guessed: a wrong guess is solved and looks like an answer.
//   1,000   12,5   1.000,50   1 000   $1,000   2.5K     read: 1000, 12.5, 1000.5, 1000, 1000, 2500
//   1.500                                               refused: 1500 (as half the world writes it) or 1.5
//   500,300,200                                         refused as a list: three prizes, or 500 million
// The app writes its own numbers with `plain`, so that what a field shows is always read back.
import { Problem } from './problem.js';

/** An amount read, null for an empty field; or why not. @typedef {{ value: number | null, why?: undefined } | { value?: undefined, why: string }} Read */
/** Blinds read. `payer`: who posts the ante. @typedef {{ sb: number, bb: number, ante: number, payer: 'bb' | 'all' | 'none' }} Blinds */

const GROUPS = { '.': /^\d{1,3}(\.\d{3})+$/, ',': /^\d{1,3}(,\d{3})+$/ };
const MANY = { k: 1e3, m: 1e6 };
/** To the millionth, as amounts are counted. @param {number} x */
const exact = (x) => Number(x.toFixed(6));
/** @param {number} x */
const withCommas = (x) => x.toLocaleString('en-US', { maximumFractionDigits: 6 });

/** A number as the app writes it into a field or a list. Three decimals get a fourth (33.3330), or they would read as thousands. @param {unknown} x */
export function plain(x) {
  const t = String(x ?? '');
  return /^-?[1-9]\d{0,2}\.\d{3}$/.test(t) ? `${t}0` : t;
}

/** @param {string} t digits with separators in between, no spaces @returns {Read} */
function digits(t) {
  const not = { why: `"${t}" is not a number.` };
  if (!/^[\d.,]*\d[\d.,]*$/.test(t)) return not;
  const [dot, comma] = [t.lastIndexOf('.'), t.lastIndexOf(',')];
  if (dot >= 0 && comma >= 0) {
    // Both: the last one is the decimal point, the other one stands between thousands.
    const [point, group] = dot > comma ? [dot, /** @type {const} */ (',')] : [comma, /** @type {const} */ ('.')];
    const [whole, part] = [t.slice(0, point), t.slice(point + 1)];
    return GROUPS[group].test(whole) && /^\d+$/.test(part) ? { value: Number(`${whole.replaceAll(group, '')}.${part}`) } : not;
  }
  if (dot < 0 && comma < 0) return { value: Number(t) };
  const mark = dot >= 0 ? '.' : ',';
  const parts = t.split(mark);
  const thousands = GROUPS[mark].test(t) && !/^0/.test(t);
  if (parts.length > 2) return thousands ? { value: Number(parts.join('')) } : not;
  const decimal = Number(`${parts[0] || 0}.${parts[1] || 0}`);
  if (!thousands) return { value: decimal };
  const whole = Number(parts.join(''));
  // (A comma between thousands is how this app writes them; a point is its decimal point, and half the world's thousands.)
  return mark === ',' ? { value: whole } : { why: `"${t}" can be ${withCommas(whole)} or ${withCommas(decimal)}. Write ${whole} or ${plain(decimal)}.` };
}

/** One amount: "1,000", "12,5", "1.000,50", "$1 000", "2.5K". @param {unknown} text @returns {Read} */
export function readAmount(text) {
  const t = String(text ?? '').trim();
  if (!t) return { value: null };
  const m = t.match(/^([-−]?)\s*[$€£]?\s*(.*?)\s*([kKmM]?)\s*[$€£]?$/);
  const not = { why: `"${t}" is not a number.` };
  if (!m) return not;
  const spaced = m[2].replace(/(\d)[\s'’](?=\d{3}(?!\d))/g, '$1');
  const r = digits(spaced);
  if (r.value == null) return /can be/.test(r.why ?? '') ? r : not;
  const many = MANY[/** @type {'k' | 'm'} */ (m[3].toLowerCase())];
  return { value: (many ? exact(r.value * many) : r.value) * (m[1] ? -1 : 1) };
}

/** The same as a number: null for an empty field, NaN for what cannot be read. @param {unknown} text */
export const amountIn = (text) => { const r = readAmount(text); return r.why ? NaN : r.value ?? null; };

/**
 * A list of amounts: "50, 30, 20", "$1,000 $500", "1.000,50; 500,25", one per line. `values` has NaN where a part is not read, `why` says which.
 * @param {unknown} text @returns {{ values: number[], why?: string }}
 */
export function readList(text) {
  const t = String(text ?? '').replace(/([$€£])\s+(?=\d)/g, '$1').trim();
  const parts = t.split(/[;\n\r\t]+|,?\s+|,$/).filter(Boolean);
  // What a comma inside a part may be: between two parts only where nothing stronger than a space or a comma separates them.
  const strong = /[;\n\r\t]/.test(t);
  /** @type {number[]} */
  const values = [];
  let why = '';
  for (const part of parts) {
    const bare = part.replace(/%$/, '');
    const one = readAmount(bare);
    const several = bare.split(',').map(readAmount);
    const list = several.length > 1 && !bare.split(',').some((x) => !x || /^0\d/.test(x)) && several.every((x) => x.value != null);
    const grouped = GROUPS[','].test(bare.replace(/^[$€£]/, ''));
    if (list && !strong && (one.value == null || parts.length === 1 || !grouped)) {
      if (one.value != null) why ||= `"${part}" can be one number, ${withCommas(one.value)}, or ${several.length}. Put a space after each comma between two numbers, or write ${one.value}.`;
      values.push(...(one.value != null ? [NaN] : several.map((x) => Number(x.value))));
    } else if (one.value == null || /^0\d/.test(bare)) {
      why ||= one.why ?? `"${part}" is not a number.`;
      values.push(NaN);
    } else values.push(one.value);
  }
  return why ? { values, why } : { values };
}

/** The numbers of a list, NaN for what cannot be read. @param {unknown} text */
export const numbersIn = (text) => readList(text).values;
/** Numbers as a list that is read back as they are. @param {ReadonlyArray<unknown>} xs @param {string} [between] */
export const listText = (xs, between = ', ') => xs.map(plain).join(between);

const LIST = 'Write numbers with a comma and a space between them: 1,000, 500, 250.';
/** The numbers of a list, or a Problem that names the part that cannot be read, or is below `least`.
 *  @param {unknown} text @param {string} what "Payouts" @param {{ field?: string | null, above?: boolean }} [options] `above`: 0 is not taken */
export function listIn(text, what, { field = null, above = false } = {}) {
  const { values, why } = readList(text);
  if (why) throw new Problem(`${what}: ${why}`, { fix: /can be/.test(why) ? '' : LIST, field });
  const low = values.find((x) => (above ? !(x > 0) : !(x >= 0)));
  if (low !== undefined) throw new Problem(`${what}: ${low} is not ${above ? 'above 0' : '0 or more'}.`, { fix: LIST, field });
  return values;
}

/** Prizes, first place first: a list in which no place pays more than the one above it. @param {unknown} text @param {string} [what] @param {string} [field] */
export function prizesIn(text, what = 'Payouts', field = 'equity.payouts') {
  const xs = listIn(text, what, { field });
  const i = xs.findIndex((x, k) => k > 0 && x > xs[k - 1]);
  if (i > 0) throw new Problem(`${what}: place ${i + 1} pays ${withCommas(xs[i])}, more than the ${withCommas(xs[i - 1])} above it.`, { fix: 'Enter first place first.', field });
  return xs;
}

const BLINDS = 'Write the blinds as 100/200(200) for a big blind ante, 100(25)/200(25) for an ante from everyone, 100/200 for none.';
/**
 * Blinds as rooms and sites write them: 100/200, 100/200(200), 100(25)/200(25), 1000/2000/2000, 1,000-2,000-2,000, 2M/4M(4M), 1000/2000 ante 2000, 1000/2000 BBA.
 * A third number is a big blind ante where it is the big blind; any other size could be the table's or each player's, so it is asked for.
 * @param {unknown} text @returns {Blinds}
 */
export function readBlinds(text) {
  const t = String(text ?? '').replace(/\s+/g, '');
  /** @param {string} plainText @param {string} [fix] @returns {never} */
  const fail = (plainText, fix = BLINDS) => { throw new Problem(plainText, { fix, field: 'ante' }); };
  if (t.endsWith('(?)')) fail('The blinds do not say the ante.');
  const A = "([$€£]?[\\d.,'’]+[kKmM]?)";
  const m = t.match(new RegExp(`^${A}(?:\\(${A}\\))?[/–-]${A}(?:\\(${A}\\))?(?:(?:[/–-]|,?(?:w/|with)?(ante|bba|bbante|bigblindante)[:=]?)${A}?(ante|bba|bbante)?)?$`, 'i'));
  if (!m || /[/–-]$/.test(t)) return fail(t ? `"${String(text).trim()}" is not read as blinds.` : 'The blinds are missing.');
  /** @param {string | undefined} x */
  const size = (x) => { if (x === undefined) return null; const r = readAmount(x); return r.why ? fail(r.why, '') : /** @type {number} */ (r.value); };
  const [sb, each, bb, big, third] = [size(m[1]), size(m[2]), size(m[3]), size(m[4]), size(m[6])];
  if (sb == null || bb == null || !(bb > 0)) return fail('The big blind has to be above 0.');
  if (sb > bb) fail(`The small blind (${withCommas(sb)}) is larger than the big blind (${withCommas(bb)}).`, 'Write the small blind first.');
  const words = `${m[5] ?? ''}${m[7] ?? ''}`.toLowerCase();
  const byBig = /^b/.test(words);
  const behind = third ?? (byBig ? bb : null);
  if (behind != null || words) {
    if (behind == null || each != null || big != null) return fail(`"${String(text).trim()}" is not read as blinds.`);
    if (behind === 0) return { sb, bb, ante: 0, payer: 'none' };
    if (byBig || behind === bb) return { sb, bb, ante: behind, payer: 'bb' };
    const [s, b, a] = [sb, bb, behind].map(plain);
    return fail(`Who posts the ante of ${withCommas(behind)} is not said.`, `Write ${s}/${b}(${a}) if the big blind posts it for the table, ${s}(${a})/${b}(${a}) if every player does.`);
  }
  if (each != null) {
    if (big != null && big !== each) fail('The two antes are not the same size.');
    return each > 0 ? { sb, bb, ante: each, payer: 'all' } : { sb, bb, ante: 0, payer: 'none' };
  }
  return (big ?? 0) > 0 ? { sb, bb, ante: /** @type {number} */ (big), payer: 'bb' } : { sb, bb, ante: 0, payer: 'none' };
}
