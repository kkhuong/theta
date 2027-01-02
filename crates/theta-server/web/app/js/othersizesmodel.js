// theta app: other bet sizes at one decision of a solved 2-way spot, in words and rows. No DOM (crates/theta-server/tests/from_here.mjs).
// `answer`: postflop_other_sizes' answer.

import { sizesIn } from './typed.js';
import { drawnAction, orderActions } from './simsmodel.js';

/** @typedef {import('../../../types/operations').Answers['postflop_other_sizes']} Tried */

/** The sizes typed ("33, 125 200%"), % of the pot: { sizes } or { problem }. @param {string} text @returns {{ sizes: number[], problem?: undefined } | { sizes?: undefined, problem: string }} */
export function typedSizes(text) {
  const sizes = sizesIn(text);
  if (!sizes.length || sizes.some((size) => !(size > 0) || !Number.isFinite(size))) return { problem: 'Type one or more sizes in % of the pot, such as 33, 125.' };
  return { sizes: [...new Set(sizes)] };
}

/** The table's rows, most aggressive first: { label, color, isNew, tree: { freq, ev } | null, tried: { freq, ev } }. `behind`: the player's stack. @param {Tried} answer @param {number} behind */
export function sizeRows(answer, behind) {
  const tree = new Map(answer.in_tree.actions.map((action) => [action.token, action]));
  const numbers = (/** @type {{ frequency: number, ev: number } | undefined} */ played) => (played ? { freq: played.frequency, ev: played.ev } : null);
  return orderActions(answer.with_sizes.actions.map((action) => ({
    ...drawnAction(action, behind), isNew: action.new, tree: numbers(tree.get(action.token)), tried: numbers(action),
  })));
}

/** What the new sizes are worth, in a sentence. `who`: the player who acts; `amount`: writes an EV. @param {Pick<Tried, 'worth' | 'worth_pct' | 'verdict' | 'to_do' | 'ranges_off_pct'>} answer @param {string} who @param {(ev: number) => string} amount */
export function worthText(answer, who, amount) {
  const pct = `${Math.abs(answer.worth_pct).toFixed(2)}% of the pot here`;
  if (answer.verdict === 'not_solved_enough') return `Not solved well enough to tell the sizes apart: the numbers below are no verdict. ${answer.to_do}`;
  if (answer.verdict === 'too_close_to_tell') return `The new sizes change ${who}'s EV too little to tell (${pct}): in a hand solved with them it can be up to ${answer.ranges_off_pct}% of the pot more or less. Solve the hand with the size to be sure.`;
  if (answer.verdict === 'about_the_same') return `The new sizes change ${who}'s EV by no more than the two solves are exact to (${pct}): about the same.`;
  return `With the new sizes ${who} has ${amount(Math.abs(answer.worth))} ${answer.verdict === 'better' ? 'more' : 'less'} (${pct}).`;
}
