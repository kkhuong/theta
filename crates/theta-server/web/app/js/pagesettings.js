// theta app: the Advanced settings of the smaller pages, as data (advancedmodel.js says how one is described): Auto sizes, My
// hands, Play, a model from VAULT, Play as model. Each page keeps what differs from the defaults in its own saved settings.
// Held to the server by tests/page_settings.rs. `pageAdvanced` (pageadvanced.js) draws them.
import { SOLVER } from './defaults.js';
import { amountIn } from './typed.js';

/** @import { Setting } from '#types/settings' */

/** @param {string} on @param {string} off @returns {Array<[string, string]>} */
const onOff = (on, off) => [['on', on], ['off', off]];
/** @param {string} arg @returns {Pick<Setting, 'send' | 'read'>} */
const bool = (arg) => ({ send: (v, a) => { a[arg] = v === 'on'; }, read: (a) => (a[arg] == null ? null : a[arg] ? 'on' : 'off') });
const ALL = ['flop', 'turn', 'river'];

export const AUTO_SIZE_SETTINGS = [
  { key: 'allin', arg: 'allin', label: 'All-in', kind: 'select', def: 'always', options: [['always', 'Always kept'], ['choose', 'A size like the others', 'It counts toward the most sizes and can be dropped']], help: 'GTO Wizard\'s trees always have it' },
  { key: 'chooseRaises', arg: 'choose_raises', label: 'Raises', kind: 'select', def: 'on', options: onOff('Chosen too', 'Fixed: 55% and all-in'), ...bool('choose_raises'), help: 'Choosing them too takes about twice as long' },
  { key: 'rounds', arg: 'rounds', label: 'Rounds', kind: 'num', def: '', int: true, min: 1, max: 10, defText: () => '2', help: 'Choose, solve with the chosen sizes and their neighbours, choose again. Stops when two rounds agree' },
  { key: 'minUse', arg: 'min_use', label: 'Drop sizes used less than', kind: 'num', def: '', unit: '% of the time', min: 0, max: 100, scale: 0.01, defText: () => '0.2', help: 'Dropped before anything is measured. Higher: faster' },
];

/** The preflop roles my_hands assumes flop ranges for: key, label, default share. @type {Array<[string, string, number]>} */
export const ROLES = [['open_early', 'Opens early', 15], ['open_middle', 'Opens middle', 22], ['open_late', 'Opens late', 42], ['open_sb', 'Opens SB', 40], ['call_open', 'Calls an open', 14], ['defend_bb', 'BB defends', 40], ['three_bet', '3-bets', 8], ['call_three_bet', 'Calls a 3-bet', 14], ['four_bet', '4-bets', 3], ['limp', 'Limps', 35]];
/** "42" (%) -> 0.42; what is no number is a range as text. @param {string} t */
const share = (t) => { const x = amountIn(t.trim().replace(/%$/, '')); return Number.isFinite(x) ? Number(x) / 100 : t.trim(); };
/** @param {import('./amounts.js').Form} f */
const noFlops = (f) => (f.postflop ? '' : 'no flops are solved');
/** @type {Setting[]} */
export const MY_HANDS_SETTINGS = [
  { key: 'accuracy', arg: 'accuracy', label: 'Accuracy of the flops', kind: 'num', def: '', unit: '% of the pot', min: 0.05, max: 20, off: noFlops, defText: () => String(SOLVER.review.accuracy), help: 'Lower finds smaller mistakes and takes longer' },
  { key: 'maxIterations', arg: 'max_iterations', label: 'Most iterations', kind: 'num', def: '', int: true, min: 10, max: 100000, off: noFlops, defText: () => String(SOLVER.review.iterations), help: 'A flop stops here even when the accuracy is not reached' },
  { key: 'bunching', arg: 'bunching', label: 'Bunching', kind: 'select', def: '', options: [['', 'On', 'The hand says who folded'], ['none', 'Off']], off: noFlops, help: 'The cards of the players who folded' },
  { key: 'why', arg: 'why', label: 'Explain the bets', kind: 'select', def: 'on', options: onOff('Yes', 'No'), off: noFlops, ...bool('why'), help: 'What each bet gains and costs. Without it the review is faster' },
  { key: 'ranges', arg: 'ranges', label: 'Flop ranges', kind: 'grid', rows: ROLES.map(([k, l, d]) => [k, `${l} (${d}%)`]), cols: [['range', 'Top %, or range']], off: noFlops,
    help: 'The ranges a player is given by what they did before the flop. Blank: the share in brackets. A number alone is a share: 22 is 22%',
    check: (v) => { const x = ROLES.find(([k]) => { const t = String(v?.[k]?.range ?? ''); const s = t.trim() && share(t); return typeof s === 'number' && !(s > 0 && s <= 1); }); return x ? `Flop ranges, ${x[1]}: more than 0 and at most 100, or a range like 22+,A2s+.` : ''; },
    send(v, a) { a.ranges = Object.fromEntries(ROLES.map(([k]) => ({ k, t: String(v?.[k]?.range ?? '') })).filter(({ t }) => t.trim()).map(({ k, t }) => [k, share(t)])); } },
];

/** @type {Setting[]} */
export const PLAY_SETTINGS = [
  { key: 'firstButton', arg: 'first_button', label: 'First button', kind: 'select', def: 'human', options: [['human', 'You'], ['theta', 'Theta']], help: 'Who has the button in the first hand; it alternates' },
  { key: 'duplicate', arg: 'duplicate', label: 'Each deck twice', kind: 'select', def: 'off', options: onOff('Yes, the cards swapped', 'No'), ...bool('duplicate'), help: 'You play both sides of every deal: less luck in the result' },
  { key: 'iterations', arg: 'iterations', label: 'Fixed iterations', kind: 'num', def: '', int: true, min: 1, max: 100000, defText: () => 'by time', help: 'Theta thinks this many iterations after the flop, not for a time: the same seed plays the same way' },
  { key: 'resolve', arg: 'resolve', label: 'A bet size it did not expect', kind: 'select', def: 'resolve', options: [['resolve', 'Safe re-solve', 'Its answer cannot be exploited by the odd size'], ['refined', 'Safe re-solve, refined', 'The same, then improved against your likely range'], ['unsafe', 'Solve the street again', 'With your size added: stronger if you play well, exploitable']], help: 'How Theta answers it on the flop and river' },
];

/** @type {Setting[]} */
export const VAULT_SETTINGS = [
  { key: 'until', arg: 'until', label: 'Before', kind: 'text', def: '', defText: () => 'YYYY-MM-DD', help: 'Only hands played before this day', check: (v) => (/^\d{4}-\d\d-\d\d$/.test(String(v).trim()) ? '' : 'Before: a day like 2026-12-01.') },
  { key: 'includeHero', arg: 'include_hero', label: 'Your own hands', kind: 'select', def: 'off', options: onOff('Count too', 'Left out'), ...bool('include_hero'), off: (f) => (String(f.player || '').trim() ? 'one player is chosen' : ''), help: 'In the population' },
  { key: 'corrections', arg: 'corrections', label: 'By raise size and stack', kind: 'select', def: 'on', options: onOff('Yes', 'No'), ...bool('corrections'), help: 'How the player answers raises of other sizes and at other stacks' },
];

/** @type {Setting[]} */
export const AS_MODEL_SETTINGS = [
  { key: 'streets', arg: 'streets', label: 'Streets', kind: 'select', def: '', options: [['', 'All'], ['flop', 'Flop'], ['turn', 'Turn'], ['river', 'River'], ['flop,turn', 'Flop and turn'], ['turn,river', 'Turn and river']], help: 'On the other streets the player adapts like the other one',
    send: (v, a) => { a.streets = v.split(','); }, read: (a) => (a.streets && a.streets.length < ALL.length ? a.streets.join(',') : null) },
  { key: 'accuracy', arg: 'accuracy', label: 'Accuracy', kind: 'num', def: '', unit: '% of the pot', min: 0.01, max: 20, defText: () => 'as the spot', help: 'Of the solve against the model' },
  { key: 'maxIterations', arg: 'max_iterations', label: 'Most iterations', kind: 'num', def: '', int: true, min: 0, max: 100000, defText: () => 'as the spot, at least ' + `${SOLVER.flopIterations} on a flop, ${SOLVER.laterIterations} later`, help: '0 only locks: solve later with Re-solve' },
];

