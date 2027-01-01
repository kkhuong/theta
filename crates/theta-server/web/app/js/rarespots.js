// theta app: what the pages say of a decision the solver hardly works on. No DOM (crates/theta-server/tests/rare_spots.mjs).
//
//   markOf(node, seats, taken, why) the server's mark of a rare decision in words: { kind, title, text }; null: none
//   unsolvedText(node, seat)   the hands without a strategy, in words; '' when there are none
//   NOT_SOLVED_HAND            the words for one such hand

import { pct } from './simsmodel.js';

/**
 * What the words need of a decision. `mark`: the server's, null or none for a decision without one.
 * @typedef {{ mark?: string | null, reached_text?: string, led_off?: LedOff | null, unsolved?: { share: number } | null }} Marked
 * @typedef {{ player: number, seat: string, at: string, action: string, frequency: number }} LedOff  where the solution leaves the line
 * @typedef {Record<number, string>} SeatNames
 */

/** What the server's marks (`mark` of a decision) are called on the pages. The server decides which one a decision has. */
/** @type {Record<string, string[]>} */
const MARKS = {
  not_solved_yet: ['Not solved yet', 'Too few deals came by, so the numbers here are not a strategy.'],
  rare_line: ['Rare line: depends on unlikely ranges', 'This spot is solved, but for ranges that hardly ever get here. Another solve can have other ranges on the way, and then another answer.'],
};

/** `seats`: the page's names, by the server's number of the seat; `taken`: its name of the action that led off the solution; `why`: another
 *  solver's reasons by the mark (without one: the Monte Carlo solve's, before the flop).
 *  @param {Marked | null | undefined} node @param {SeatNames} seats @param {string} taken @param {Record<string, string>} [why] */
export function markOf(node, seats, taken, why = {}) {
  const mark = node?.mark;
  const words = mark && MARKS[mark];
  if (!words) return null;
  const l = node.led_off;
  const left = l ? ` The solution leaves this line when ${seats[l.player] || l.seat} takes "${taken}" (${pct(l.frequency)} of the hands that get there).` : '';
  return { kind: mark, title: words[0], text: `${why[mark] || words[1]} The hand gets here ${node.reached_text} of the time.${left}` };
}

export const NOT_SOLVED_HAND = 'Not solved: no deal has reached this hand here';

/** The server's `unsolved` of a decision: hands the solver never updated there. The averages leave them out.
 *  @param {Marked | null | undefined} node @param {string} seat */
export function unsolvedText(node, seat) {
  const u = node?.unsolved;
  if (!u) return '';
  if (!(u.share < 0.9995)) return `Not solved: no deal has reached ${seat} here with any hand of the range.`;
  return `Not solved: ${pct(u.share)} of ${seat}'s range. No deal has reached those hands here, and the averages leave them out.`;
}
