// theta app: what the Sims screen says of how exact a solved 2-way spot is at one decision, and of solving on from there. No DOM
// (crates/theta-server/tests/from_here.mjs). `here` and `whole` are those of postflop_accuracy_at and postflop_solve_on.

import { markOf } from './rarespots.js';
import { weakerBeside } from './problem.js';

/**
 * @typedef {Omit<import('../../../types/operations').Answers['postflop_accuracy_at']['here'], 'mark'> & { mark: string | null }} Here
 * @typedef {import('../../../types/operations').Answers['postflop_solve_on']} SolvedOn
 */

/** Why a decision hardly anybody comes to is no strategy after the flop: every decision was worked on, by how often it is reached. */
const WHY_MARKED = { not_solved_yet: 'Almost nobody gets here, so the solver hardly worked on it: the numbers are leftovers, not a strategy.' };

/** A share of the pot, in percent: two digits that count. @param {number} x */
export function potPct(x) {
  if (!Number.isFinite(x)) return '–';
  const v = Math.max(0, x);
  if (v < 0.001) return '<0.001%';
  return `${v >= 10 ? Math.round(v) : Number(v.toPrecision(2))}%`;
}

/** "Accurate to 0.12% of the pot here (weaker side: BB, 0.2%)", and what it means. @param {Here} here */
export function exactText(here) {
  return {
    text: `Accurate to ${potPct(here.exploitability_pct)} of the pot here${weakerBeside(here, 2)}`,
    tip: 'What a player could still win on average from this decision on by playing otherwise, in % of the pot at this decision, against the ranges that come here. The number of the whole solve is another one.',
  };
}

/** The mark of a decision hardly anybody comes to: { kind, title, text }; null: none. @param {Here} here */
export const markHere = (here) => markOf(here, {}, '', WHY_MARKED);

/** What solving on from here did, in lines. `r`: postflop_solve_on's answer. @param {Pick<SolvedOn, 'ending' | 'before' | 'after' | 'whole_before' | 'whole_after' | 'reached' | 'ran_out'>} r @returns {string[]} */
export function solvedOnLines(r) {
  const whole = `The whole hand: ${potPct(r.whole_before.exploitability_pct)} before, ${potPct(r.whole_after.exploitability_pct)} now. Everything before this decision is as it was.`;
  switch (r.ending) {
    case 'put_in': return [
      `Solved on from here: accurate to ${potPct(r.before.exploitability_pct)} of the pot before, ${potPct(r.after.exploitability_pct)} now.`,
      r.reached ? null : r.ran_out ? 'It ran out of iterations before it was as exact as it can be.' : 'The rest stays open on purpose: closing it would let a player win more by coming here with other hands.',
      whole,
    ].filter((t) => t != null);
    case 'exact_already': return ['This decision is as exact as that already: nothing to solve.'];
    case 'left_as_it_was': return ['Solved on from here, the hand would not have been better: it is left as it was.'];
    default: return ['Stopped: the hand is as it was.'];
  }
}

/** The actions whose frequency moved: [{ label, before, after }], shares from 0 to 1, the most aggressive first (the server's list is the other way round). @param {Pick<SolvedOn, 'compare'>} r */
export function movedActions(r, least = 0.005) {
  return (r.compare?.actions || [])
    .map((a) => ({ label: a.label, before: a.frequency?.before, after: a.frequency?.after }))
    .filter((a) => Number.isFinite(a.before) && Number.isFinite(a.after) && Math.abs(a.after - a.before) >= least)
    .reverse();
}

/** Whether a decision can be solved on from: on a turn or a river. @param {string} street */
export const canSolveOn = (street) => street === 'turn' || street === 'river';
