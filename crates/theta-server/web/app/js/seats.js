// theta app: who sat where, from a form after the flop: what its positions say, and the `seats` of its request. No DOM.
import { bySeat, isTournament, livePositions, tableSize } from './payouts.js';
import { SEATS } from './positions.js';

/** @typedef {import('./amounts.js').Form} Form */

/** The players dealt in as far as the form says it: chosen, or the tournament's table; null: the charts' (8, or 9 with a U9). @param {Form} f @returns {number | null} */
export function playersDealt(f) {
  if (Number(f.dealt) > 0) return Number(f.dealt);
  // Without a small blind there are names for eight; a ninth player's cards stay random.
  return isTournament(f) && tableSize(f) > livePositions(f).length ? Math.min(deadSb(f) ? 8 : 9, tableSize(f)) : null;
}
/** Nobody sat in the small blind (a tournament's table, by its seats; a 3-way pot, by its positions). @param {Form} f */
export const deadSb = (f) => (bySeat(f) || (!!f.live && !isTournament(f))) && !!f.deadSb;

/** Why the positions cannot say who folded, as a request to the user; null when they can. @param {Form} f @returns {string | null} */
export function seatsAsk(f) {
  const at = livePositions(f).map((/** @type {string} */ p) => SEATS.indexOf(p));
  if (f.posGuess) return 'Say where the players of the pot sat';
  if (at.some((i) => i < 0)) return 'Choose every position';
  if (new Set(at).size < at.length) return 'Choose different positions';
  const n = Number(f.dealt);
  if (n > 2 && Math.min(...at) < SEATS.length - n - (deadSb(f) ? 1 : 0)) return `Choose positions of a ${n}-handed table`;
  return null;
}

/** The form's positions as postflop_solve's `seats` (the charts' depth goes by the question's big blind); undefined while they cannot say (seatsAsk). @param {Form} f */
export function seatsArg(f) {
  if (seatsAsk(f)) return undefined;
  const n = playersDealt(f);
  return {
    ...(f.live ? { in_pot: [...f.live] } : { oop: f.oopPos, ip: f.ipPos }),
    ...(n ? { players: n } : {}), ...(deadSb(f) ? { dead_sb: true } : {}),
    ...(Number(f.depth) > 0 ? { depth_bb: Number(f.depth) } : {}),
    ...(f.potType && f.potType !== 'auto' ? { pot_type: f.potType } : {}),
  };
}
