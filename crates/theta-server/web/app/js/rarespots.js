// theta app: what the pages say of a decision the solver hardly works on. No DOM (crates/theta-server/tests/rare_spots.mjs).
//
//   unsolvedText(node, seat)   the hands without a strategy, in words; '' when there are none
//   NOT_SOLVED_HAND            the words for one such hand

import { pct } from './simsmodel.js';

export const NOT_SOLVED_HAND = 'Not solved: no deal has reached this hand here';

/** The server's `unsolved` of a decision: hands the solver never updated there. The averages leave them out. */
export function unsolvedText(node, seat) {
  const u = node?.unsolved;
  if (!u) return '';
  if (!(u.share < 0.9995)) return `Not solved: no deal has reached ${seat} here with any hand of the range.`;
  return `Not solved: ${pct(u.share)} of ${seat}'s range. No deal has reached those hands here, and the averages leave them out.`;
}
