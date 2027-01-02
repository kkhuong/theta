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

/** How much can still be won, and by whom. @param {NonNullable<Quality['gain']>} g */
function gainText(g) {
  const who = g.of.startsWith('all_seats') ? 'the players together' : 'a player';
  const bound = g.bound ? { at_most: 'at most ', at_least: 'at least ' }[g.bound] : '';
  return `${who} could still win ${bound}${g.bb != null ? `${bigBlinds(g.bb)}, ` : ''}${pct(g.pct)} of the pot${g.of === 'decision' ? ' here' : ''} by playing differently${g.of === 'all_seats_before_the_flop' ? ' before the flop' : ''}`;
}

/** Said where a loss is within what the solve can tell apart (`too_close` of an answer). */
export const TOO_CLOSE = 'Too close to call: the loss is smaller than what this solve can tell apart.';

/** One quiet line for an answer that is good, which has no note: how exact it is (a sampled one can always go on); '' for any other. @param {Quality | null | undefined} q */
export const goodText = (q) => (q?.verdict === 'good' ? `${q.moved ? 'Good so far.' : 'Solved.'} ${measuredText(q)}` : '');

/** What was measured, in one sentence; '' where nothing was. @param {Quality} q */
export function measuredText(q) {
  const parts = [];
  if (q.gain) parts.push(gainText(q.gain));
  if (q.moved && q.moved.pp > q.moved.target_pp) parts.push(`some actions were still changing by ${Math.round(q.moved.pp)} points`);
  const text = parts.join(', and ');
  return text && `${text[0].toUpperCase()}${text.slice(1)}.`;
}

/** What the mark of a rare decision says (rarespots.js), in the server's words. */
const OF_THE_MARK = ['rare_line', 'decision'];
/** What is so of every decision of a hand, and stands at its first. */
const OF_THE_HAND = ['later_streets', 'fewer_hands'];

/**
 * The note of an answer that is not good: { kind, title, text, more: what else is not good, todo }; null where it is, and where the server said nothing.
 * @param {Quality | null | undefined} q
 * @param {{ marked?: boolean, gain?: boolean }} [beside] what stands beside the note: the mark of a rare decision; `gain` false: how much can still be won
 */
export function qualityWords(q, { marked = false, gain = true } = {}) {
  if (!q || q.verdict === 'good') return null;
  const others = (q.not_good || []).filter((n) => !(marked && OF_THE_MARK.includes(n.what)));
  const measured = q.gain && q.gain.pct <= q.gain.good_pct && !(q.moved && q.moved.pp > q.moved.target_pp);
  if (marked && measured && others.every((n) => OF_THE_HAND.includes(n.what))) return null;
  const [title, lead] = WORDS[q.verdict];
  const more = others.map((n) => `${n.text[0].toUpperCase()}${n.text.slice(1)}.`);
  return { kind: q.verdict, title, text: [lead, gain ? measuredText(q) : ''].filter(Boolean).join(' '), more, todo: q.to_do || null };
}

/** What the button that helps is called; '' where nothing on this page does. @param {ToDo | null} todo @param {boolean} [sampled] */
export function helpLabel(todo, sampled = false) {
  if (!todo) return '';
  if (todo.do === 'solve_spot') return 'Solve on from here';
  if (todo.do === 'measure') return '';
  if (todo.iterations == null) return todo.accuracy != null ? `Solve on to ${pct(todo.accuracy)}` : 'Solve on';
  const n = todo.iterations;
  const count = n >= 1e6 ? `${Number((n / 1e6).toPrecision(2))} million` : `${Number(n.toPrecision(2))}`;
  return sampled ? `Sample ${count} more` : `Solve ${count} more rounds`;
}

/** What to say of a hand whose two best actions are too near each other to tell apart; '' where they are not, or nobody knows.
 *  @param {Array<number | null | undefined>} evs of its actions @param {number | null | undefined} aboutEqual the decision's, in their unit @param {(x: number) => string} text */
export function tooNear(evs, aboutEqual, text) {
  const [best, second] = evs.filter((x) => x != null && Number.isFinite(x)).map(Number).sort((a, b) => b - a);
  if (aboutEqual == null || second == null || !(best - second <= aboutEqual)) return '';
  return `Its two best actions are about equal: this solve tells EVs apart from ${text(aboutEqual)} on. How often it takes each is not settled.`;
}
