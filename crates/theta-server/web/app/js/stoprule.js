// theta app: when a 2-way solve is exact enough, one setting for every page (settings.js `accuracyOf`, this browser): the operations'
// `accuracy_of`. api.js puts it into every call that starts a new solve, so no page can forget it; a call that names a rule keeps it. A spot that is
// open goes on by its own rule (a file keeps the one it was solved by): its nodelocks, trust, models, ladders and re-solves name none.

export const LARGEST = 'largest gain';
export const MEAN = 'mean gain';

/** Value, label, tooltip. */
export const STOP_RULES = [
  [LARGEST, 'Each player', 'Stops when the mistake of each player is within the accuracy'],
  [MEAN, 'Average', 'Stops when the average of the two mistakes is within the accuracy: a little faster, and one player can be less exact. The rule until December 2026'],
];
export const STOP_RULE_HELP = 'For new solves; an open spot and a file go on by the rule they were solved by, until you choose another here. In 2-way pots: two players left in the hand, at any table size. Pots with three and more always stop by the worst player. Pio\'s own algorithms and text commands keep Pio\'s rule, the average.';

/** The setting as it is now. settings.js says where it is kept; until then, and in a test without a page, the default. */
let kept = () => LARGEST;
export const keptIn = (read) => { kept = read; };
export const ruleNow = () => kept();

/** Operations that take it themselves, and those whose spot does. */
const OWN = ['postflop_solve', 'postflop_auto_sizing', 'my_hands', 'play_new'];
const IN_SPOT = ['postflop_report', 'postflop_patterns', 'postflop_best_size'];

/** The arguments of a call with the setting in them. */
export function withStopRule(name, args, rule) {
  const put = (x) => (x.accuracy_of == null ? { ...x, accuracy_of: rule } : x);
  if (OWN.includes(name)) return put(args || {});
  if (IN_SPOT.includes(name) && args?.spot) return { ...args, spot: put(args.spot) };
  if (name === 'nash' && args?.postflop?.type === 'realization') return { ...args, postflop: put(args.postflop) };
  return args;
}

/** The number a solve's accuracy is held against, % of the pot: `r` an answer or a progress event with both. */
export const heldPct = (r, rule) => (rule === LARGEST ? r?.worst_gain?.gain_pct : null) ?? r?.exploitability_pct ?? null;

/** " for each player", " on average", or '' where nobody said: behind a target. */
export const ruleWords = (rule) => ({ [LARGEST]: ' for each player', [MEAN]: ' on average' }[rule] || '');

/** Whether `r` (an answer, a report's row) is above `target` by `rule`'s number. */
export const above = (r, rule, target) => target > 0 && heldPct(r, rule) > target;
