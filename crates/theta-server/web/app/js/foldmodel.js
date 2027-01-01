// theta app: the Fold view's model (simspost.js Insights, third segment "Fold"), no DOM. From postflop_why with the call
// as target and the fold as base (closes: true) it shows what the call gains over the fold, as the server averages it, split into
//   Favourite (value), Underdog, gains (draw), Chops (split), Underdog, loses (pays), Favourite, loses (bloat),
// per hand class (the 169 grid) and per kind of hand (made hand, else best draw). The parts add to
// Call - Fold = EV(call) - EV(fold) of the node's own action EVs; `gap` is the largest difference found.
// Chops is the engine's `split` part (GTOpen 1.56.1's idea, already in postflop_why): no engine change was needed.
// It is shown only when nonzero somewhere (owner decision 2026-12-23).
//
//   foldModel(why) -> { classes: Map, kinds: [], parts, showChops, gap, maxAbs }
//   potOdds(pot, toCall) -> share of the pot the call must win
//   eqrNeeded(odds, eq) -> the call's EQR where Call - Fold = 0
//   eqrOfCall(gain, pot, toCall, eq) -> the call's EQR on that same pot (the node's EQR leaves the bet out of its pot)

import { partWords } from './whymodel.js';

/** What of a postflop_why answer is read here. @typedef {Partial<Pick<Answers['postflop_why'], 'aside' | 'target' | 'check' | 'classes' | 'lines'>>} Why */
/** @import { Answers } from '#types/operations' */
/** Of a class or a kind of hand: Call - Fold, how often each is played, and the gain's parts. @typedef {{ combos: number, gain: number, call: number, fold: number, parts: Record<string, number> }} Row */

/** The five parts in the order shown, with the postflop_why part each reads and the call's words for it (whymodel.js); `head`: the same
 *  in a narrow column.
 *  @type {Record<string, string>} */
const HEADS = { value: 'Fav. gains', draw: 'Dog gains', split: 'Chops', pays: 'Dog loses', bloat: 'Fav. loses' };
export const FOLD_PARTS = Object.keys(HEADS).map((key) => ({ key, head: HEADS[key], ...partWords(key, { closes: true }) }));

const EPS = 0.005;

/** @param {Pick<Answers['postflop_why']['lines'][number], 'combos' | 'gain' | 'frequency' | 'base_frequency' | 'parts'>} x @returns {Row} */
const rowOf = (x) => ({ combos: x.combos, gain: x.gain, call: x.frequency, fold: x.base_frequency, parts: { ...x.parts } });

/** why: a postflop_why result with hands (closes: true). @param {Why | null | undefined} why */
export function foldModel(why) {
  const classes = new Map(Object.entries(why?.classes ?? {}).map(([name, x]) => [name, rowOf(x)]));
  const kinds = (why?.lines ?? []).map((x) => ({ kind: x.kind, ...rowOf(x) }));
  const rows = [...classes.values()];
  const showChops = rows.some((row) => Math.abs(row.parts.split) >= EPS);
  return {
    classes, kinds, maxAbs: Math.max(0, ...rows.map((row) => Math.abs(row.gain))), gap: why?.check?.max_parts_minus_gain ?? 0,
    showChops, aside: !!why?.aside, rare: !!(why?.target && why.target.solved === false),
    parts: FOLD_PARTS.filter((p) => p.key !== 'split' || showChops),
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
