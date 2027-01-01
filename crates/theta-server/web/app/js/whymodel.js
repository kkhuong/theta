// theta app: the words of a WHY split (`postflop_why`, "Insights"), without the page: tested in node
// (crates/theta-server/tests/why_model.mjs) and read by the checker (scripts/why-hands-check).
//
//   REASONS, COSTS                 the parts of a gain, with the colours of the Insights view
//   partWords(part, ctx)           { label, tip } of a part. ctx: river, closes (a call over the fold), base ('check',
//                                  'call', 'fold', 'bet' or 'raise': the action compared with)
//   bestSide(split)                'target' or 'base': where My Hands puts Best (the other action, never yours), else null
//   baseOf(label)                  that word for an action's label ("Check", "Call 2", "Bet 4 (33%)")
//   lineNames(line, part)          the kinds of hand worth naming behind a line's part
//   handNames(split, part)         the same for one hand's split ({ parts, who })
//   classWhy(rows)                 a grid cell's combos as one split: the parts, the gain, and what the combos are
//   classHeading(cls, columns)     that cell in words, for one or more bets
//
// "Worse" and "better" are the split's own test, all-in equity (docs/USAGE.md `postflop_why`): a flush draw with two
// overcards can be the favourite against a pair, so the words never say who is ahead "now".

import { dealtOf } from './simsmodel.js';

/** @import { Answers } from '#types/operations' */
/** @typedef {Answers['postflop_why']} Why */
/** Parts of a gain by name. @typedef {{ [part: string]: number | undefined }} Parts */
/** Which kinds of hand a part comes from. @typedef {{ [part: string]: Array<{ kind: string, amount: number }> | undefined }} From */

/** What a bet gains, in the order of postflop_why's parts; colours only for this view (not actions). */
export const REASONS = [
  { key: 'value', label: 'Value', color: '#2f8f83', ink: '#ffffff' },
  { key: 'bluff', label: 'Bluff', color: '#c0703f', ink: '#ffffff' },
  { key: 'denial', label: 'Equity denial', color: '#7b68b5', ink: '#ffffff' },
  { key: 'draw', label: 'Called by better', color: '#c9a33a', ink: '#16181b' },
  { key: 'split', label: 'Split', color: '#5f8fb8', ink: '#ffffff' },
];
export const COSTS = [
  { key: 'pays', label: 'Pays off' },
  { key: 'raised', label: 'Raised' },
  { key: 'lost', label: 'Lost action' },
  { key: 'bloat', label: 'Bloat' },
];

/** @type {Record<string, { label: string, tip: string }>} */
const CALL = {
  value: { label: 'Favourite', tip: 'Hands you have more than half the equity against: the call wins chips from them' },
  draw: { label: 'Underdog, gains', tip: 'Hands you have at most half the equity against, and the call still wins chips from them' },
  pays: { label: 'Underdog, loses', tip: 'Hands you have at most half the equity against: the call loses chips to them' },
  bloat: { label: 'Favourite, loses', tip: 'Hands you have more than half the equity against, and the call still loses chips to them' },
  split: { label: 'Chops', tip: 'The same hand: the call splits the pot with it' },
};

/** @param {string} part @param {{ river?: boolean, closes?: boolean, base?: string }} [options] */
export function partWords(part, { river = false, closes = false, base = 'check' } = {}) {
  if (closes && CALL[part]) return CALL[part];
  // The action explained may be a raise, so no tip calls it a bet.
  const than = base === 'bet' || base === 'raise' ? `smaller ${base}` : base;
  switch (part) {
    case 'value': return { label: 'Value', tip: 'Worse hands call or raise' };
    case 'bluff': return { label: 'Bluff', tip: river ? 'Better hands fold, at once or to a raise back' : 'Better hands fold' };
    case 'denial': return river
      ? { label: 'Folds out worse or same', tip: `Worse hands or the same hand fold, and that beats the ${than}` }
      : { label: 'Equity denial', tip: 'Worse hands or the same hand fold instead of seeing another card' };
    case 'draw': return river
      ? { label: 'Block', tip: `Better hands call or raise, and you lose less than after the ${than}` }
      : { label: 'Called by better', tip: `Better hands call or raise, and that still does better than the ${than}` };
    case 'split': return { label: 'Split', tip: 'The same hand calls or raises, and the pot is shared' };
    case 'pays': return { label: 'Pays off', tip: 'Better hands call' };
    case 'raised': return { label: 'Raised', tip: 'The other player raises' };
    case 'lost': return { label: 'Lost action', tip: `Hands fold that bring more after the ${than}` };
    case 'bloat': return river
      ? { label: 'Wins less', tip: `Worse hands or the same hand call, and the ${than} does better against them` }
      : { label: 'Bloat', tip: `Worse hands or the same hand call a bigger pot, and the ${than} does better against them` };
    default: return { label: part, tip: '' };
  }
}

/** `best` says that the other action is the solve's best: the quieter one (`base`) when yours is the louder (`target`).
 *  @param {{ best?: unknown, yours?: string | null }} w */
export const bestSide = (w) => (w.best && w.yours ? (w.yours === 'target' ? 'base' : 'target') : null);

/** @param {string | null | undefined} label */
export function baseOf(label) {
  const l = String(label || '');
  return /^fold/i.test(l) ? 'fold' : /^call/i.test(l) ? 'call' : /^check/i.test(l) || !l ? 'check' : /^raise/i.test(l) ? 'raise' : 'bet';
}

// The most kinds of hand named behind a part, and the least share of the part one of them brings. A part under
// SMALL of everything the split moves names nobody: what is left there is the solve's own noise (hands that call one
// time in a thousand), not a reason.
const NAMED = 2;
const LEAST = 0.05;
const SMALL = 0.01;

/** @param {Array<{ kind: string, amount: number }> | null | undefined} list @param {Parts | null | undefined} parts @param {string} part */
function names(list, parts, part) {
  const all = Math.abs(parts?.[part] ?? 0);
  const moved = Object.values(parts || {}).map((x) => Math.abs(x || 0)).reduce((s, x) => s + x, 0);
  if (!(all >= SMALL * moved)) return [];
  return (list || []).filter((x) => Math.abs(x.amount) >= LEAST * all).sort((a, b) => Math.abs(b.amount) - Math.abs(a.amount)).slice(0, NAMED).map((x) => x.kind);
}
/** @param {{ from?: From, bet_parts?: Parts }} line @param {string} part */
export const lineNames = (line, part) => names(line.from?.[part], line.bet_parts, part);
/** @param {{ who?: From, parts?: Parts }} split @param {string} part */
export const handNames = (split, part) => names(split.who?.[part], split.parts, part);

/** The combos of a cell (rows of postflop_why's `hands`) as one: weighted parts (four gains, the split, the costs) that
 *  add up to the gain, and every kind of hand and of bet its combos are, the most common first.
 *  @param {Array<Omit<Why['hands'][number], 'who' | 'base_frequency' | 'frequency'>> | null | undefined} hands */
export function classWhy(hands) {
  const rows = (hands || []).filter((x) => x.weight > 0);
  const w = rows.reduce((s, x) => s + x.weight, 0);
  if (!(w > 0)) return null;
  // The parts split a difference of EVs: by how often the hand is dealt. What the combos are goes by reach.
  const d = rows.reduce((s, x) => s + dealtOf(x), 0);
  /** @param {(x: { gain: number, parts: Parts }) => number} f */
  const mean = (f) => (d > 0 ? rows.reduce((s, x) => s + dealtOf(x) * f(x), 0) / d : 0);
  /** @param {string} k */
  const part = (k) => mean((x) => x.parts?.[k] || 0);
  /** @param {(x: { kind: string, bet: string }) => string} f */
  const all = (f) => {
    const by = new Map();
    for (const x of rows) if (f(x)) by.set(f(x), (by.get(f(x)) || 0) + x.weight);
    return [...by].sort((a, b) => b[1] - a[1]).map((x) => x[0]);
  };
  const parts = Object.fromEntries(REASONS.map((q) => [q.key, part(q.key)]));
  parts.costs = COSTS.reduce((s, q) => s + part(q.key), 0);
  return { parts, gain: mean((x) => x.gain || 0), kinds: all((x) => x.kind), bets: all((x) => x.bet) };
}

/** "AKs, flush draw / ace high, value bet / bluff"; where the bets of the columns ([{ name, v: classWhy(...) }]) are of
 *  different kinds, each with its name: "KQo, middle pair, b33 block bet, b100 bluff".
 *  @param {string} cls @param {Array<{ name: string, v: { bets: string[], kinds: string[] } | null }>} columns */
export function classHeading(cls, columns) {
  const cols = columns.flatMap(({ name, v }) => (v ? [{ name, v }] : []));
  if (!cols.length) return `${cls}, not in range here`;
  const bets = cols.map((c) => c.v.bets.map((b) => (b === 'none' ? 'no gain' : b)).join(' / '));
  const same = bets.every((b) => b === bets[0]);
  return [cls, cols[0].v.kinds.join(' / ').toLowerCase(), ...(same ? [bets[0]] : cols.map((c, i) => `${c.name} ${bets[i]}`))].filter(Boolean).join(', ');
}
