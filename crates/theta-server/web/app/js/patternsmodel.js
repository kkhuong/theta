// theta app: study patterns (postflop_patterns), without the page: what each level asks, its settings, and its answer as
// rows. No DOM; tested in node (tests/report_settings.rs).
import { sendSettings } from './advancedmodel.js';

/** @import { Arguments, Answers } from '#types/operations' */
/** @typedef {Answers['postflop_patterns']} Patterns */
/** Where the page is. @typedef {{ flopClass?: string, turnClass?: string }} Place */

/** @type {Record<string, string>} */
export const TURN_CLASSES = { overcard: 'Overcard', pairs_top: 'Pairs the top card', pairs_lower: 'Pairs a lower card', flush: 'Flush card', straight: 'Straight card', blank: 'Blank' };
export const PATTERN_GROUPS = [['line', 'The line'], ['how', 'How many']];

/** @param {string} level @returns {(f: { level: string }) => string} */
const below = (level) => (f) => (f.level === 'flop' ? 'counts for turn and river cards' : level === 'river' && f.level !== 'river' ? 'counts for river cards' : '');
export const PATTERN_SETTINGS = [
  { key: 'line', arg: 'line', group: 'line', label: 'Flop line', kind: 'text', def: '', off: below('turn'), defText: () => 'check, bet, call', help: 'The actions up to the turn card, like "check, bet 33, call" or "check, check". Blank: OOP checks, IP bets the size it uses most, OOP calls' },
  { key: 'turnLine', arg: 'turn_line', group: 'line', label: 'Turn line', kind: 'text', def: '', off: below('river'), defText: () => 'check, bet, call', help: 'The actions up to the river card, the same way' },
  { key: 'minFlops', arg: 'min_flops', group: 'how', label: 'Flops a class needs', kind: 'num', def: '', int: true, min: 1, max: 1755, defText: () => '2', help: 'A pattern from fewer flops is left out' },
  { key: 'maxFlops', arg: 'max_flops', group: 'how', label: 'Flops solved for a turn', kind: 'num', def: '', int: true, min: 1, max: 1755, off: below('turn'), defText: () => '12', help: 'The class\'s most common flops. Time and memory on disk grow with it' },
  { key: 'maxTurnCards', arg: 'max_turn_cards', group: 'how', label: 'Turn cards a flop', kind: 'num', def: '', int: true, min: 1, max: 49, off: below('river'), defText: () => 'all of the class', help: 'Fewer: faster' },
];

/** The arguments of a level. `report` = the flop report's own (reportArgs); `at` = { flopClass, turnClass }; `more` the changed settings.
 *  @param {Record<string, any>} report @param {Place} [at] @param {Record<string, any>} [more] (any: the settings of both forms, by name) */
export function patternArgs(report, at = {}, more = {}) {
  const level = at.turnClass ? 'river' : at.flopClass ? 'turn' : 'flop';
  /** @type {Record<string, any>} (any: as above) */
  const args = { spot: report.spot, flops: report.flops, level };
  for (const k of ['sizes', 'lead_raise', 'device', 'refresh', 'cache']) if (report[k] !== undefined) args[k] = report[k];
  if (at.flopClass) args.flop_class = at.flopClass;
  if (at.turnClass) args.turn_class = at.turnClass;
  return sendSettings(PATTERN_SETTINGS, { ...more, level }, args);
}

/** @type {Record<string, string>} */
const PASSIVE = { check: 'Check', call: 'Call', fold: 'Fold', allin: 'All-in' };
/** "b33" -> "Bet 33%". @param {string} k */
export const actionName = (k) => (PASSIVE[k] || (/^b\d/.test(k) ? `Bet ${k.slice(1)}%` : /^r\d/.test(k) ? `Raise ${k.slice(1)}%` : k));
/** @param {string} c @param {string} level */
export const className = (c, level) => (level === 'flop' ? c : TURN_CLASSES[c] || c);

/** The class table: the average first, then the classes; a class of the same flops as another one is left out. @param {Patterns} r */
export function patternRows(r) {
  /** @param {Patterns['overall']} c */
  const row = (c) => ({ class: c.class, name: c.class === 'all' ? (r.level === 'flop' ? 'All flops' : `All ${r.level} cards`) : className(c.class, r.level), flops: c.flops, share: c.share, oop: r.actions.oop.map((k) => c.oop?.[k] ?? null), ip: r.actions.ip.map((k) => c.ip?.[k] ?? null), eq: c.eq, eqr: c.eqr, ev: c.ev });
  return [row(r.overall), ...r.classes.filter((c) => !c.same_as).map(row)];
}
/** Where the page is: "All flops", "K-high rainbow flops, check, bet 33, call", ...
 *  @param {Place} at @param {{ turn?: { line?: string } | null, river?: { turn_line?: string } | null }} answers */
export const crumbs = (at, answers) => [
  ['All flops', {}],
  ...(at.flopClass ? [[`${at.flopClass}${answers.turn?.line ? `: ${answers.turn.line}` : ''}`, { flopClass: at.flopClass }]] : []),
  ...(at.turnClass ? [[`${TURN_CLASSES[at.turnClass] || at.turnClass}${answers.river?.turn_line ? `: ${answers.river.turn_line}` : ''}`, at]] : []),
];
