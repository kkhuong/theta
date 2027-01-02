// theta app: how good an answer is, in everyday words, from its `quality` (the server makes the verdict: theta_runtime::quality). No DOM
// (crates/theta-server/tests/quality.mjs).

import { potPct as pct } from './problem.js';

/** @typedef {'solve_on' | 'solve_spot' | 'measure'} Do */
/** @typedef {{ do: Do, text: string, accuracy?: number | null, iterations?: number | null }} ToDo */
/**
 * @typedef {{ verdict: 'good' | 'good_before_the_flop' | 'rough' | 'not_measured' | 'not_converged', text: string, gain: { of: 'hand' | 'decision' | 'all_seats' | 'all_seats_before_the_flop', pct: number, good_pct: number, rough_pct: number, bb?: number | null, bound?: 'at_most' | 'at_least' | null } | null,
 *   moved?: { pp: number, target_pp: number, line: string } | null, about_equal_ev: number | null, not_good?: Array<{ what: string, text: string, line?: string | null, hands?: string | null }>, to_do?: ToDo | null }} Quality
 */

const WORDS = {
  good_before_the_flop: ['Good before the flop', ''],
  rough: ['Rough', 'This shows which hands do what, not exactly how often.'],
  not_converged: ['Not solved far enough', 'Don\'t go by these numbers yet.'],
  not_measured: ['Not checked', 'How good these numbers are is not known.'],
};

/** With two digits that count. @param {number} bb */
const bigBlinds = (bb) => `${bb < 1e-5 ? 0 : Number(bb.toPrecision(2))}bb`;

/** How much can still be won, and by whom. @param {NonNullable<Quality['gain']>} gain */
function gainText(gain) {
  const who = gain.of.startsWith('all_seats') ? 'the players together' : 'a player';
  const bound = gain.bound ? { at_most: 'at most ', at_least: 'at least ' }[gain.bound] : '';
  return `${who} could still win ${bound}${gain.bb != null ? `${bigBlinds(gain.bb)}, ` : ''}${pct(gain.pct)} of the pot${gain.of === 'decision' ? ' here' : ''} by playing differently${gain.of === 'all_seats_before_the_flop' ? ' before the flop' : ''}`;
}

/** Said where a loss is within what the solve can tell apart (`too_close` of an answer). */
export const TOO_CLOSE = 'Too close to call: the loss is smaller than what this solve can tell apart.';

/** One quiet line for an answer that is good, which has no note: how exact it is (a sampled one can always go on); '' for any other. @param {Quality | null | undefined} quality */
export const goodText = (quality) => (quality?.verdict === 'good' ? `${quality.moved ? 'Good so far.' : 'Solved.'} ${measuredText(quality)}` : '');

/** What was measured, in one sentence; '' where nothing was. @param {Quality} quality */
export function measuredText(quality) {
  const parts = [];
  if (quality.gain) parts.push(gainText(quality.gain));
  if (quality.moved && quality.moved.pp > quality.moved.target_pp) parts.push(`some actions were still changing by ${Math.round(quality.moved.pp)} points`);
  const text = parts.join(', and ');
  return text && `${text[0].toUpperCase()}${text.slice(1)}.`;
}

/** What the mark of a rare decision says (rarespots.js), in the server's words. */
const OF_THE_MARK = ['rare_line', 'decision'];
/** What is so of every decision of a hand, and stands at its first. */
const OF_THE_HAND = ['later_streets', 'fewer_hands'];

/**
 * The note of an answer that is not good: { kind, title, text, more: what else is not good, todo }; null where it is, and where the server said nothing.
 * @param {Quality | null | undefined} quality
 * @param {{ marked?: boolean, gain?: boolean, later?: boolean }} [beside] what stands beside the note: the mark of a rare decision; `gain` false: how much can still be won;
 *   `later`: a decision after the first, where the hand's number is said to be the hand's
 */
export function qualityWords(quality, { marked = false, gain = true, later = false } = {}) {
  if (!quality || quality.verdict === 'good') return null;
  const others = (quality.not_good || []).filter((problem) => !(marked && OF_THE_MARK.includes(problem.what)));
  const measured = quality.gain && quality.gain.pct <= quality.gain.good_pct && !(quality.moved && quality.moved.pp > quality.moved.target_pp);
  if (marked && measured && others.every((problem) => OF_THE_HAND.includes(problem.what))) return null;
  const [title, lead] = WORDS[quality.verdict];
  const more = others.map((problem) => `${problem.text[0].toUpperCase()}${problem.text.slice(1)}.`);
  return { kind: quality.verdict, title, text: [lead, gain ? measuredText(quality) : '', gain && later && quality.gain?.of === 'hand' ? 'That is for the whole hand.' : ''].filter(Boolean).join(' '), more, todo: quality.to_do || null };
}

/** What the button that helps is called; '' where nothing on this page does. @param {ToDo | null} todo @param {boolean} [sampled] */
export function helpLabel(todo, sampled = false) {
  if (!todo) return '';
  if (todo.do === 'solve_spot') return 'Solve on from here';
  if (todo.do === 'measure') return '';
  if (todo.iterations == null) return todo.accuracy != null ? `Solve on to ${pct(todo.accuracy)}` : 'Solve on';
  const iterations = todo.iterations;
  const count = iterations >= 1e6 ? `${Number((iterations / 1e6).toPrecision(2))} million` : `${Number(iterations.toPrecision(2))}`;
  return sampled ? `Sample ${count} more` : `Solve ${count} more rounds`;
}

/** What to say of a hand whose two best actions are too near each other to tell apart; '' where they are not, or nobody knows.
 *  @param {Array<number | null | undefined>} evs of its actions @param {number | null | undefined} aboutEqual the decision's, in their unit @param {(x: number) => string} text */
export function tooNear(evs, aboutEqual, text) {
  const [best, second] = evs.filter((ev) => ev != null && Number.isFinite(ev)).map(Number).sort((one, other) => other - one);
  if (aboutEqual == null || second == null || !(best - second <= aboutEqual)) return '';
  return `Its two best actions are about equal: this solve tells EVs apart from ${text(aboutEqual)} on. How often it takes each is not settled.`;
}
