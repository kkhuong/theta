// theta app: what the pages say of a decision the solver hardly works on. No DOM (crates/theta-server/tests/rare_spots.mjs).
//
//   markOf(node, page, taken)  the server's mark of a rare decision in words: { kind, title, text }; null: none
//   aimedText(aimed, { from, to })   what became of a spot that was solved when it was opened (solve.js run.aimed)
//   passText(pass)             what the pass over all of a hand's rare spots did (the server's rare_pass)
//   unsolvedText(node, seat)   the hands without a strategy, in words; '' when there are none
//   NOT_SOLVED_HAND            the words for one such hand

import { bb, pct } from './simsmodel.js';

/**
 * A decision of a nash or load answer, as far as it is said here.
 * @typedef {{ mark?: string, mark_text?: string, reached?: number, visits?: number, gain?: number, reached_text?: string, led_off?: { player: number, seat: string, at: string, action: string, frequency: number }, unsolved?: { share: number, hands: string } }} RareNode
 * How a page names and writes what is said here: its seats by the server's number, and the unit of its EVs: what one of the answer's is in it (`each`), and its name.
 * @typedef {{ seats: ReadonlyArray<string>, unit: { each: number, name: string } }} Page
 * What became of a spot that was solved when it was opened.
 * @typedef {{ error: string, refused?: undefined } | { error?: undefined, deals_each: number, learned: number, finished: number, refused: Array<{ path?: string, seat: string, why: string }>, left: number, stopped: boolean }} Aimed
 * @typedef {{ finished: number, refused: number, left: number, deals_each: number }} RarePass
 */

/** What the server's marks (`mark` of a decision) are called on the pages. The server decides which one a decision has, and says what it means (`mark_text`). @type {Record<string, string>} */
const MARKS = { not_solved_yet: 'Not solved yet', rare_line: 'Rare line: depends on unlikely ranges' };

/** How far the solve of a rare line of a sampled hand goes. The gain is what it learnt itself, so the true one can be larger; '' says none was found. @param {number} visits @param {string} gain */
const sampled = (visits, gain) => ` ${visits.toLocaleString('en-US')} deals came by${gain ? `, and by what they taught, other play would win at least ${gain} more a hand` : ''}.`;

/** A gain smaller than this is none: amounts have three decimals. */
const A_GAIN = 0.0005;

/** `taken`: the page's name of the action that led off the solution. @param {RareNode | null | undefined} node @param {Page} page @param {string} taken */
export function markOf(node, { seats, unit }, taken) {
  if (!node?.mark || !MARKS[node.mark]) return null;
  const gain = (node.gain ?? 0) * unit.each;
  const deals = node.mark === 'rare_line' && node.visits ? sampled(node.visits, gain >= A_GAIN ? bb(gain, unit.name) : '') : '';
  const l = node.led_off;
  const left = l ? ` The solution leaves this line when ${seats[l.player] || l.seat} takes "${taken}" (${pct(l.frequency)} of the hands that get there).` : '';
  return { kind: node.mark, title: MARKS[node.mark], text: `${node.mark_text}${deals} The hand gets here ${node.reached_text} of the time.${left}` };
}

/** `from`, `to`: the server's names of the seats in its words, and the page's. '' : nothing was done. @param {Aimed | null | undefined} aimed @param {{ from: ReadonlyArray<string>, to: ReadonlyArray<string> }} names */
export function aimedText(aimed, { from, to }) {
  if (!aimed) return '';
  if (aimed.error !== undefined) return `This spot could not be solved: ${aimed.error}`;
  /** @param {string} text */
  const ours = (text) => text.replace(/\b[A-Z][A-Z0-9+]*\b/g, (w) => (from.includes(w) ? to[from.indexOf(w)] : w));
  // (A reason above it is the reason here too: said once, of the lowest decision.)
  const no = [...new Map(aimed.refused.map((r) => [r.why, r])).values()].map((r) => `${ours(r.seat)}'s decision could not be solved: ${ours(r.why)}`);
  if (no.length) return no.join(' ');
  if (aimed.stopped) return 'Stopped early, so this spot is as it was before.';
  const others = aimed.learned - 1;
  const together = others > 0 ? ` The ${others === 1 ? 'other rare decision' : `${others} other rare decisions`} of this line went on learning with it, each against what the others play now.` : '';
  return aimed.finished > 0 ? `Theta solved it with ${aimed.deals_each.toLocaleString('en-US')} deals that get here.${together}` : '';
}

/** '' without a pass. @param {RarePass | null | undefined} pass */
export function passText(pass) {
  if (!pass) return '';
  const { finished, refused, left } = pass;
  return [`${finished} rare spot${finished === 1 ? '' : 's'} solved`, refused ? `${refused} impossible` : '', left ? `${left} left` : ''].filter(Boolean).join(', ');
}

export const NOT_SOLVED_HAND = 'Not solved: at most one deal has reached this hand here';

/** The server's `unsolved` of a decision: hands the solver knows nothing of there. The averages leave them out. @param {RareNode | null | undefined} node @param {string} seat */
export function unsolvedText(node, seat) {
  const u = node?.unsolved;
  if (!u) return '';
  if (!(u.share < 0.9995)) return `Not solved: no hand of ${seat}'s range came by here more than once.`;
  return `Not solved: ${pct(u.share)} of ${seat}'s range. Those hands came by here once at most, and the averages leave them out.`;
}
