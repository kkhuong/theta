// theta app: other bet sizes at one decision of a solved 2-way spot, in words and rows. No DOM (crates/theta-server/tests/from_here.mjs).
// `r`: postflop_other_sizes' answer.

import { orderActions, postflopLabel } from './simsmodel.js';

/** @typedef {import('../../../types/operations').Answers['postflop_other_sizes']} Tried */

/** The sizes typed ("33, 125 200%"), % of the pot: { sizes } or { problem }. @param {string} text @returns {{ sizes: number[], problem?: undefined } | { sizes?: undefined, problem: string }} */
export function typedSizes(text) {
  const parts = String(text).split(/[\s,;]+/).map((t) => t.replace(/^b(?=\d)|%$/gi, '')).filter(Boolean);
  const sizes = parts.map(Number);
  if (!sizes.length || sizes.some((x) => !(x > 0) || !Number.isFinite(x))) return { problem: 'Type one or more sizes in % of the pot, such as 33, 125.' };
  return { sizes: [...new Set(sizes)] };
}

/** The table's rows, most aggressive first: { label, color, isNew, tree: { freq, ev } | null, tried: { freq, ev } }. `behind`: the player's stack. @param {Tried} r @param {number} behind */
export function sizeRows(r, behind) {
  const tree = new Map(r.in_tree.actions.map((a) => [a.token, a]));
  const numbers = (/** @type {{ frequency: number, ev: number } | undefined} */ a) => (a ? { freq: a.frequency, ev: a.ev } : null);
  return orderActions(r.with_sizes.actions.map((a) => ({
    kind: a.allin ? 'allin' : a.action, size: a.to ?? a.amount ?? 0, label: postflopLabel(a, behind), isNew: a.new, tree: numbers(tree.get(a.token)), tried: numbers(a),
  })));
}

/** What the new sizes are worth, in a sentence. `who`: the player who acts; `amount`: writes an EV. @param {Pick<Tried, 'worth' | 'worth_pct' | 'within_accuracy'>} r @param {string} who @param {(ev: number) => string} amount */
export function worthText(r, who, amount) {
  const pct = `${Math.abs(r.worth_pct).toFixed(2)}% of the pot here`;
  if (r.within_accuracy) return `The new sizes change ${who}'s EV by no more than the two solves are exact to (${pct}): about the same.`;
  return `With the new sizes ${who} has ${amount(Math.abs(r.worth))} ${r.worth > 0 ? 'more' : 'less'} (${pct}).`;
}
