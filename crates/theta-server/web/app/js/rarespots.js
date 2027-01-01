// theta app: what the pages say of a decision the solver hardly works on. No DOM (crates/theta-server/tests/rare_spots.mjs).
//
//   markOf(node, seats, taken) the server's mark of a rare decision in words: { kind, title, text }; null: none
//   aimedText(aimed, { from, to })   what became of a spot that was solved when it was opened (solve.js run.aimed)
//   passText(pass)             what the pass over all of a hand's rare spots did (the server's rare_pass)
//   unsolvedText(node, seat)   the hands without a strategy, in words; '' when there are none
//   NOT_SOLVED_HAND            the words for one such hand

import { pct } from './simsmodel.js';

/**
 * A decision of a nash or load answer, as far as it is said here.
 * @typedef {{ mark?: string, reached?: number, visits?: number, reached_text?: string, led_off?: { player: number, seat: string, at: string, action: string, frequency: number }, unsolved?: { share: number, hands: string } }} RareNode
 * What became of a spot that was solved when it was opened.
 * @typedef {{ error: string, refused?: undefined } | { error?: undefined, deals_each: number, finished: number, refused: Array<{ path?: string, seat: string, why: string }>, left: number, stopped: boolean }} Aimed
 * @typedef {{ finished: number, refused: number, left: number, deals_each: number }} RarePass
 */

/** What the server's marks (`mark` of a decision) are called on the pages. The server decides which one a decision has. @type {Record<string, [string, string]>} */
const MARKS = {
  not_solved_yet: ['Not solved yet', 'Too few deals came by, so the numbers here are not a strategy.'],
  rare_line: ['Rare line: depends on unlikely ranges', 'This spot is solved, but for ranges that hardly ever get here. Another solve can have other ranges on the way, and then another answer.'],
};

const NOBODY = 'Nobody gets here with the strategies before it, so there is nothing to solve it against: the numbers here are not a strategy.';

/** A rare line of a sampled hand: how far its own solve goes, and what it rests on. @param {number} visits */
const sampled = (visits) => `This spot itself is solved: ${visits.toLocaleString('en-US')} deals came by. But the ranges that get here rest on few deals, so another solve can have others, and give other frequencies here.`;

/** `seats`: the page's names, by the server's number of the seat; `taken`: its name of the action that led off the solution. @param {RareNode | null | undefined} node @param {ReadonlyArray<string>} seats @param {string} taken */
export function markOf(node, seats, taken) {
  if (!node?.mark || !MARKS[node.mark]) return null;
  const words = MARKS[node.mark];
  const rests = node.mark === 'rare_line' && node.visits ? sampled(node.visits) : words[1];
  const said = node.reached === 0 ? NOBODY : rests;
  const l = node.led_off;
  const left = l ? ` The solution leaves this line when ${seats[l.player] || l.seat} takes "${taken}" (${pct(l.frequency)} of the hands that get there).` : '';
  return { kind: node.mark, title: words[0], text: `${said} The hand gets here ${node.reached_text} of the time.${left}` };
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
  if (aimed.stopped) return 'Stopped early. The deals until then are kept.';
  const before = aimed.finished - 1;
  return aimed.finished > 0 ? `Theta solved it with ${aimed.deals_each.toLocaleString('en-US')} deals that all get here${before > 0 ? `, after ${before} unsolved ${before > 1 ? 'decisions' : 'decision'} on the way` : ''}.` : '';
}

/** '' without a pass. @param {RarePass | null | undefined} pass */
export function passText(pass) {
  if (!pass) return '';
  const { finished, refused, left } = pass;
  return [`${finished} rare spot${finished === 1 ? '' : 's'} solved`, refused ? `${refused} impossible` : '', left ? `${left} left` : ''].filter(Boolean).join(', ');
}

export const NOT_SOLVED_HAND = 'Not solved: no deal has reached this hand here';

/** The server's `unsolved` of a decision: hands the solver never updated there. The averages leave them out. @param {RareNode | null | undefined} node @param {string} seat */
export function unsolvedText(node, seat) {
  const u = node?.unsolved;
  if (!u) return '';
  if (!(u.share < 0.9995)) return `Not solved: no deal has reached ${seat} here with any hand of the range.`;
  return `Not solved: ${pct(u.share)} of ${seat}'s range. No deal has reached those hands here, and the averages leave them out.`;
}
