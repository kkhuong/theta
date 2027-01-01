// theta app: how good an answer is, in everyday words, from its `quality` (the server makes the verdict: theta_runtime::quality). No DOM
// (crates/theta-server/tests/quality.mjs).

/** @import { Answers } from '#types/operations' */
/** @typedef {'solve_on' | 'solve_spot' | 'measure'} Do */
/** @typedef {{ do: Do, text: string, accuracy?: number | null, iterations?: number | null }} ToDo */
/**
 * @typedef {{ verdict: 'good' | 'rough' | 'not_measured' | 'not_converged', text: string, gain: { of: 'hand' | 'decision', pct: number, error_pct?: number | null, target_pct?: number | null } | null,
 *   moved?: { pp: number, target_pp: number, line: string } | null, about_equal_ev: number | null, not_good?: Array<{ what: string, text: string, line?: string | null, hands?: string | null }>, to_do?: ToDo | null }} Quality
 */

const WORDS = {
  rough: ['Rough', 'This shows which hands do what, not exactly how often.'],
  not_converged: ['Not solved far enough', 'Don\'t go by these numbers yet.'],
  not_measured: ['Not checked', 'Nobody has measured how good these numbers are.'],
};

/** A share of the pot: two digits that count. @param {number} x */
const pct = (x) => `${x >= 10 ? Math.round(x) : Number(Math.max(0, x).toPrecision(2))}%`;

/** What the limits go by: a sampled gain counts with two of its errors. @param {NonNullable<Quality['gain']>} g */
const held = (g) => g.pct + 2 * (g.error_pct ?? 0);

/** What was measured, in one sentence; '' where nothing was. @param {Quality} q */
export function measuredText(q) {
  const parts = [];
  if (q.gain) parts.push(`a player could still win ${q.gain.error_pct != null ? 'about ' : ''}${pct(held(q.gain))} of the pot${q.gain.of === 'decision' ? ' here' : ''} by playing differently`);
  if (q.moved && q.moved.pp > q.moved.target_pp) parts.push(`some actions were still changing by ${Math.round(q.moved.pp)} points`);
  const text = parts.join(', and ');
  return text && `${text[0].toUpperCase()}${text.slice(1)}.`;
}

/**
 * The note of an answer that is not good: { kind, title, text, more: what else is not good, todo }; null where it is, and where the server said nothing.
 * @param {Quality | null | undefined} q
 */
export function qualityWords(q) {
  if (!q || q.verdict === 'good') return null;
  const [title, lead] = WORDS[q.verdict];
  const more = (q.not_good || []).map((n) => `${n.text[0].toUpperCase()}${n.text.slice(1)}.`);
  return { kind: q.verdict, title, text: [lead, measuredText(q)].filter(Boolean).join(' '), more, todo: q.to_do || null };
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
