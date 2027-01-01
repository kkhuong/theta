// theta app: the Fold view's model (simspost.js Insights, third segment "Fold"), no DOM. From postflop_why with the call
// as target and the fold as base (closes: true, hands: true) it gives what the call gains over the fold, split into
//   Favourite (value), Underdog, gains (draw), Chops (split), Underdog, loses (pays), Favourite, loses (bloat),
// per combo, per hand class (the 169 grid) and per kind of hand (made hand, else best draw). The parts add to
// Call - Fold = EV(call) - EV(fold) of the node's own action EVs; `gap` is the largest difference found.
// Chops is the engine's `split` part (GTOpen 1.56.1's idea, already in postflop_why): no engine change was needed.
// It is shown only when nonzero somewhere (owner decision 2026-12-23).
//
//   foldModel(why, classOf) -> { classes: Map, kinds: [], parts, showChops, gap, maxAbs }
//   potOdds(pot, toCall) -> share of the pot the call must win
//   eqrNeeded(odds, eq) -> the call's EQR where Call - Fold = 0
//   eqrOfCall(gain, pot, toCall, eq) -> the call's EQR on that same pot (the node's EQR leaves the bet out of its pot)

import { partWords } from './whymodel.js';

/** What of a postflop_why answer is read here. @typedef {Partial<Pick<Answers['postflop_why'], 'aside' | 'parts' | 'target' | 'check' | 'lines' | 'hands'>>} Why */
/** @import { Answers } from '#types/operations' */
/** Of a class or a kind of hand: Call - Fold, how often each is played, and the gain's parts; sums by weight until `mean`. @typedef {{ combos: number, gain: number, call: number, fold: number, parts: Record<string, number> }} Sum */

/** The five parts in the order shown, with the postflop_why part each reads and the call's words for it (whymodel.js); `head`: the same
 *  in a narrow column.
 *  @type {Record<string, string>} */
const HEADS = { value: 'Fav. gains', draw: 'Dog gains', split: 'Chops', pays: 'Dog loses', bloat: 'Fav. loses' };
export const FOLD_PARTS = Object.keys(HEADS).map((key) => ({ key, head: HEADS[key], ...partWords(key, { closes: true }) }));

const EPS = 0.005;

/** @type {(x: { parts?: object }) => Record<string, number>} */
const partsOf = (x) => ({ ...x.parts });

/** @param {Sum} into @param {Answers['postflop_why']['hands'][number]} x */
function accumulate(into, x) {
  const w = x.weight;
  into.combos += w;
  into.gain += w * (x.gain || 0);
  into.call += w * (x.frequency || 0);
  into.fold += w * (x.base_frequency || 0);
  for (const p of FOLD_PARTS) into.parts[p.key] += w * (partsOf(x)[p.key] || 0);
  return into;
}
/** @returns {Sum} */
const blank = () => ({ combos: 0, gain: 0, call: 0, fold: 0, parts: Object.fromEntries(FOLD_PARTS.map((p) => [p.key, 0])) });
/** @param {Sum} a @returns {Sum | null} */
function mean(a) {
  const w = a.combos;
  if (!(w > 0)) return null;
  return { combos: w, gain: a.gain / w, call: a.call / w, fold: a.fold / w, parts: Object.fromEntries(FOLD_PARTS.map((p) => [p.key, a.parts[p.key] / w])) };
}

/** why: a postflop_why result with hands (closes: true); classOf(combo) -> the 169 class name.
 *  @param {Why | null | undefined} why @param {(combo: string) => string} classOf */
export function foldModel(why, classOf) {
  const hands = (why?.hands || []).filter((x) => x.weight > 0);
  /** @type {Map<string, Sum>} */
  const byClass = new Map();
  /** @type {Map<string, Sum>} */
  const byKind = new Map();
  let gap = 0;
  let maxAbs = 0;
  let split = 0;
  const all = why?.parts?.length ? why.parts : FOLD_PARTS.map((p) => p.key);
  for (const x of hands) {
    const c = classOf(x.hand);
    byClass.set(c, accumulate(byClass.get(c) ?? blank(), x));
    const k = x.kind || 'other';
    byKind.set(k, accumulate(byKind.get(k) ?? blank(), x));
    // Every part of the answer (a call has the five; the others are 0) must add to the gain.
    let sum = 0;
    for (const key of all) sum += partsOf(x)[key] || 0;
    gap = Math.max(gap, Math.abs(sum - (x.gain || 0)));
    split = Math.max(split, Math.abs(x.parts?.split || 0));
  }
  const classes = new Map([...byClass].map(([k, a]) => [k, mean(a)]));
  for (const v of classes.values()) maxAbs = Math.max(maxAbs, Math.abs(v?.gain ?? 0));
  // Kinds in the engine's order (strongest hand first) when `lines` has it, else by Call - Fold.
  const order = (why?.lines || []).map((l) => l.kind);
  const kinds = [...byKind].flatMap(([kind, a]) => { const m = mean(a); return m ? [{ kind, ...m }] : []; });
  kinds.sort((a, b) => {
    const ia = order.indexOf(a.kind), ib = order.indexOf(b.kind);
    return ia >= 0 && ib >= 0 ? ia - ib : b.gain - a.gain;
  });
  return {
    classes, kinds, maxAbs, gap: Math.max(gap, Number(why?.check?.max_parts_minus_gain) || 0),
    showChops: split >= EPS, aside: !!why?.aside, rare: !!(why?.target && why.target.solved === false),
    parts: FOLD_PARTS.filter((p) => p.key !== 'split' || split >= EPS),
  };
}

/** Pot odds of a call: what it costs over the pot after the bet (pot includes the bet). @param {number} pot @param {number} toCall */
export function potOdds(pot, toCall) {
  return pot + toCall > 0 ? toCall / (pot + toCall) : null;
}

/** The EQR where the call breaks even with the fold: pot odds over EQ. @param {number | null} odds @param {number} eq */
export function eqrNeeded(odds, eq) {
  return odds != null && eq > 0 ? odds / eq : null;
}

/**
 * The call's own EQR: what it brings back (Call - Fold plus the chips it puts in) over EQ times the pot with the call in
 * it. Comparable with eqrNeeded: equal exactly where Call - Fold is 0. Chip EV only.
 * @param {number | null | undefined} gain @param {number} pot @param {number} toCall @param {number} eq
 */
export function eqrOfCall(gain, pot, toCall, eq) {
  return gain != null && eq > 0 && pot + toCall > 0 ? (gain + toCall) / (eq * (pot + toCall)) : null;
}

/** The sign of Call - Fold in a word for the tile: the better of the two actions. @param {number} gain @param {number} [eps] */
export function bestOfTwo(gain, eps = 0.005) {
  return gain > eps ? 'Call' : gain < -eps ? 'Fold' : 'Either';
}
