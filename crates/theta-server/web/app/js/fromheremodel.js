// theta app: what the Sims screen says of how exact a solved 2-way spot is at one decision, and of solving on from there. No DOM
// (crates/theta-server/tests/from_here.mjs). `here` and `whole` are those of postflop_accuracy_at and postflop_solve_on.

import { markOf } from './rarespots.js';
import { potPct, weakerBeside } from './problem.js';

/**
 * @typedef {Omit<import('../../../types/operations').Answers['postflop_accuracy_at']['here'], 'mark' | 'mark_text'> & { mark: string | null, mark_text: string | null }} Here
 * @typedef {import('../../../types/operations').Answers['postflop_solve_on']} SolvedOn
 */

/** "Accurate to 0.12% of the pot here (weaker side: BB, 0.2%)", and what it means. @param {Here} here */
export function exactText(here) {
  if (here.exploitability_pct == null) return { text: 'How exact this is cannot be said: in the solution nobody gets here.', tip: '' };
  return {
    text: `Accurate to ${potPct(here.exploitability_pct)} of the pot here${weakerBeside(here, 2)}`,
    tip: 'What a player could still win on average from this decision on by playing otherwise, in % of the pot at this decision, against the ranges that come here. The number of the whole solve is another one.',
  };
}

/** Whether solving on from here has anything to do: not where the decision is as exact already as the hand was solved to. @param {{ here: Here, can_solve_on: boolean, solve_on: { accuracy: number } }} at */
export const canGetExacter = ({ here, can_solve_on, solve_on }) => can_solve_on && (here.worst_gain?.gain_pct ?? Infinity) > solve_on.accuracy;

/** The mark of a decision hardly anybody comes to: { kind, title, text }; null: none. @param {Here} here */
export const markHere = ({ mark, mark_text, reached_text }) => markOf({ mark: mark ?? undefined, mark_text: mark_text ?? undefined, reached_text }, { seats: [], unit: { each: 1, name: '' } }, '');

/** What solving on from here did, in lines. `answer`: postflop_solve_on's answer. @param {Pick<SolvedOn, 'path' | 'ending' | 'said' | 'to_text' | 'before' | 'after' | 'whole_before' | 'whole_after' | 'reached' | 'ran_out' | 'guarded' | 'ranges_text'>} answer @returns {string[]} */
export function solvedOnLines(answer) {
  const whole = `The whole hand: ${potPct(answer.whole_before.exploitability_pct)} before, ${potPct(answer.whole_after.exploitability_pct)} now.${answer.path === 'r:0' ? '' : ' Everything before this decision is as it was.'}`;
  switch (answer.ending) {
    case 'put_in': return [
      `Solved on from here ${answer.to_text}. Accurate to ${potPct(answer.before.exploitability_pct ?? NaN)} before, ${potPct(answer.after.exploitability_pct ?? NaN)} now.`,
      answer.reached ? null : answer.ran_out ? 'It ran out of iterations before it was as exact as it can be.' : answer.guarded ? 'The rest stays open on purpose: closing it would let a player win more by coming here with other hands.' : 'That is as exact as the way this hand is stored can keep it.',
      answer.ranges_text,
      whole,
    ].filter((line) => line != null);
    default: return [answer.said, answer.ranges_text].filter((line) => line != null);
  }
}

/** The actions whose frequency moved: [{ label, before, after }], shares from 0 to 1, the most aggressive first (the server's list is the other way round). @param {Pick<SolvedOn, 'compare'>} answer */
export function movedActions(answer, least = 0.005) {
  return (answer.compare?.actions || [])
    .map((action) => ({ label: action.label, before: action.frequency?.before, after: action.frequency?.after }))
    .filter((action) => Number.isFinite(action.before) && Number.isFinite(action.after) && Math.abs(action.after - action.before) >= least)
    .reverse();
}
