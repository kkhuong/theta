// theta app: when a 2-way solve is exact enough, one setting for every page (settings.js `accuracyOf`, this browser): the operations'
// `accuracy_of`. api.js puts it into every call that starts a new solve, so no page can forget it; a call that names a rule keeps it. A spot that is
// open goes on by its own rule (a file keeps the one it was solved by): its nodelocks, trust, models, ladders and re-solves name none.

export const LARGEST = 'largest gain';
export const MEAN = 'mean gain';

/** Value, label, tooltip. @type {Array<[string, string, string]>} */
export const STOP_RULES = [
  [LARGEST, 'Each player', 'Stops when the mistake of each player is within the accuracy'],
  [MEAN, 'Average', 'Stops when the average of the two mistakes is within the accuracy: a little faster, and one player can be less exact. The rule until December 2026'],
];
export const STOP_RULE_HELP = 'For new solves; an open spot and a file go on by the rule they were solved by, until you choose another here. In 2-way pots: two players left in the hand, at any table size. Pots with three and more always stop by the worst player. Pio\'s own algorithms and text commands keep Pio\'s rule, the average.';

/** The setting as it is now. settings.js says where it is kept; until then, and in a test without a page, the default. */
let kept = () => LARGEST;
/** @param {() => string} read */
export const keptIn = (read) => { kept = read; };
export const ruleNow = () => kept();

/** Operations that take it themselves, and those whose spot does. */
const OWN = ['postflop_solve', 'postflop_auto_sizing', 'my_hands', 'play_new'];
const IN_SPOT = ['postflop_report', 'postflop_patterns', 'postflop_best_size'];

/** The arguments of a call with the setting in them.
 *  @param {string} name @param {any} args (any: of whichever operation; api.js `call` has checked them) @param {string} rule */
export function withStopRule(name, args, rule) {
  /** @param {{ accuracy_of?: string | null }} x */
  const put = (x) => (x.accuracy_of == null ? { ...x, accuracy_of: rule } : x);
  if (OWN.includes(name)) return put(args || {});
  if (IN_SPOT.includes(name) && args?.spot) return { ...args, spot: put(args.spot) };
  if (name === 'nash' && args?.postflop?.type === 'realization') return { ...args, postflop: put(args.postflop) };
  return args;
}

/** The number a solve's accuracy is held against, % of the pot: `r` an answer or a progress event with both.
 *  @param {import('./problem.js').Sides | null | undefined} r @param {string | null | undefined} rule */
export const heldPct = (r, rule) => (rule === LARGEST ? r?.worst_gain?.gain_pct : null) ?? r?.exploitability_pct ?? null;

/** " for each player", " on average", or '' where nobody said: behind a target. @param {string | null | undefined} rule */
export const ruleWords = (rule) => (rule === LARGEST ? ' for each player' : rule === MEAN ? ' on average' : '');

/** What the next solve of an open spot goes to, % of the pot: the number its request names (`typed`: postflopform.js againArgs), else the spot's own (`own`: the server's `target`). Null: not known yet.
 *  @param {{ accuracy?: number }} typed @param {{ accuracy_pct: number } | null | undefined} own @returns {number | null} */
export const goesTo = (typed, own) => typed.accuracy ?? own?.accuracy_pct ?? null;

/** How much of the way to its target a solve has gone, 0 to 1, by the numbers of its progress event; null: nothing is known. `start`: `heldPct` of the first event.
 *  @param {import('./problem.js').Sides & { accuracy_of?: string, target_exploitability_pct?: number }} event @param {number | null} start */
export function wayGone(event, start) {
  const [held, target] = [heldPct(event, event.accuracy_of), event.target_exploitability_pct ?? 0];
  if (held == null || !(held > 0 && target > 0)) return null;
  if (held <= target) return 1;
  const from = Math.max(held, start ?? held) * 1.0001;
  return Math.log(from / held) / Math.log(from / target);
}

/** Whether `r` (an answer, a report's row) is above `target` by `rule`'s number.
 *  @param {import('./problem.js').Sides | null | undefined} r @param {string | null | undefined} rule @param {number} target */
export const above = (r, rule, target) => target > 0 && (heldPct(r, rule) ?? 0) > target;
