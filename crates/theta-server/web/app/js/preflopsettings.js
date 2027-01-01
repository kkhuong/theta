// theta app: the Preflop page's Advanced settings, as data (advancedmodel.js says how one is described): what each sends to
// nash, its default, its limits, and with which engine, tree or payouts it has no effect. The reasons are held to the
// server by tests/preflop_settings.rs. No DOM.
//
// The three setup forms (Quick MTT, Tournament, Cash) keep the values in `form.more`; what the reasons need to know of
// the rest of a form is its context: { mc, tree: 'push_fold' | 'script' | 'full', post, chip, field, left }.
//
//   preflopSettings({ unit, chips })   the settings; caps are entered in `unit`, `chips` to one
//   contextOf(args, engine)            the context of a request (also of a saved one)
//   applySettings(args, engine, more, opts)   puts the changed settings into nash arguments; throws the first mistake
//   notSampledOn(args)                     why the hand cannot be sampled on ('' when it can): its flop values are not kept
import { chipsOf, exact, NO_MIN_BET, ofTheFile, ownMinBet } from './amounts.js';
import { changedOf, readSettings, sendSettings } from './advancedmodel.js';

/** @import { Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */
/** Why a setting does not count here. @typedef {(f: Form) => string} Why */
/** A nash question. @typedef {Record<string, any>} Hand (any: read and changed by the settings' own names) */
/** How amounts are typed: the unit's name and its chips. @typedef {{ unit?: string, chips?: number }} Units */

/** @type {Array<[string, string]>} */
export const PREFLOP_GROUPS = [
  ['how', 'Algorithm'], ['flop', 'Values after the flop'], ['tree', 'Betting tree'], ['icm', 'Payouts'], ['where', 'Where it runs'],
];

/** @param {Form} f */
const exactOnly = (f) => (f.mc ? 'only the enumerated engine' : '');
/** @param {Form} f */
const mcOnly = (f) => (f.mc ? '' : 'only Monte Carlo');
/** @param {Form} f */
const valued = (f) => mcOnly(f) || (f.tree === 'push_fold' ? 'push or fold has no play after the flop' : '');
/** @param {...string} kinds @returns {Why} */
const values = (...kinds) => (f) => valued(f) || (!f.flopValues ? 'the betting tree plays after the flop' : kinds.includes(f.flopValues) ? '' : f.flopValues === 'leafnet' ? 'the leaf net solves no flops' : 'only with the leaf net');
const both = values('realization', 'leafnet');
const solves = values('realization');
/** Rounds given, 2 unless changed. @param {Form} f */
const rounds = (f) => (f.flopRounds === '' || f.flopRounds == null ? 2 : Number(f.flopRounds));
/** @param {Why} of @returns {Why} */
const inRounds = (of) => (f) => of(f) || (rounds(f) === 0 ? 'there are no rounds' : '');
/** @param {Why} of @returns {Why} */
const laterRounds = (of) => (f) => of(f) || (rounds(f) < 2 ? 'from the second round on' : '');
/** @param {string} on @param {string} off @returns {Array<[string, string]>} */
const onOff = (on, off) => [['on', on], ['off', off]];
/** @param {string} key @returns {Pick<Setting, 'send'>} */
const bool = (key) => ({ send: (v, a) => { a.postflop[key] = v === 'on'; } });
/** @type {Array<[string, string]>} */
const SIZES = [['flop', 'Flop'], ['turn', 'Turn'], ['river', 'River'], ['raise', 'Raises'], ['donk', 'Leads']];
/** @param {unknown} text */
const numbers = (text) => String(text).split(/[,;\s]+/).filter(Boolean).map((x) => Number(x.replace(/%$/, '')));

/** @param {Units} [options] @returns {Setting[]} */
export function preflopSettings({ unit = 'bb', chips = 100 } = {}) {
  return [
    // ---------- algorithm ----------
    { key: 'algorithm', arg: 'algorithm', group: 'how', label: 'Algorithm', kind: 'select', def: 'fictitious_play', how: true, off: exactOnly,
      options: [['fictitious_play', 'Fictitious play', 'As HRC'], ['cfr_plus', 'CFR+', 'Another way to the same equilibrium; random partial updates']],
      help: 'How the enumerated engine learns' },
    { key: 'sampling', arg: 'sampling', group: 'how', label: 'Sampling', kind: 'select', def: 'pruned', how: true, off: mcOnly,
      options: [['pruned', 'Pruned', 'Skips some of a player\'s bad alternatives, as HRC'], ['explore', 'Explore', 'Adds random actions now and then: rare lines are learned better, common ones slower'], ['plain', 'Plain', 'Follows the strategy only']],
      help: 'Which hands Monte Carlo deals. Pruned is fastest' },
    { key: 'runouts', arg: 'runouts', group: 'how', label: 'Boards per showdown', kind: 'num', def: '', int: true, min: 1, max: 1000, how: true, off: mcOnly, defText: () => '8',
      help: 'An all-in is averaged over this many boards: less noise per deal, slower deals. HRC: 1' },
    { key: 'seed', arg: 'seed', group: 'how', label: 'Random seed', kind: 'num', def: '', int: true, min: 0, max: 4294967295, how: true, off: (f) => (f.mc || f.algorithm === 'cfr_plus' ? '' : 'fictitious play draws no random numbers'), defText: () => '1',
      help: 'Another seed deals other hands: solve twice to see the noise' },
    { key: 'rareSpots', arg: 'rare_spots', group: 'how', label: 'Rare spots', kind: 'select', def: 'off', how: true, off: mcOnly,
      options: [['off', 'When opened', 'A spot hardly any deal comes by is solved when you open it'], ['all', 'All, after the solve', 'Each gets deals of its own before the solve is done: many times the time of the solve at a table with raises. How long is said when it begins. They are solved in groups of spots that lead to each other: Stop keeps the groups that are finished, and a small table can be one group']],
      help: 'Lines the solution almost never takes. Their ranges stay unlikely ones either way' },
    { key: 'bunching', arg: 'bunching', group: 'how', label: 'Bunching', kind: 'select', def: 'folded', off: (f) => (f.mc ? 'Monte Carlo deals every seat a hand, so it is always in' : ''),
      options: [['folded', 'On', 'The cards of the players who folded leave the deck, as in GTO Wizard'], ['none', 'Off', 'Only the live hands leave the deck, as in HRC']],
      help: 'The hands of the players who folded, in 2-way showdowns. Costs little' },
    // ---------- values after the flop ----------
    { key: 'flopValues', arg: 'postflop.type', group: 'flop', label: 'After the flop', kind: 'select', def: '', off: valued,
      options: [['', 'The betting tree'], ['realization', 'Exact flop solves', '2-way flops are valued by real postflop solves with the ranges that get there. Minutes to hours; the hand cannot be sampled on'], ['leafnet', 'Leaf net', 'Experiment: 2-way flops are valued by a small neural net trained on flop solves. Fast; the hand cannot be sampled on']],
      help: 'Where the value of seeing a flop comes from',
      send: (v, a) => { a.postflop = { type: v }; delete a.abstraction; },
      read: (a) => (['realization', 'leafnet'].includes(a.postflop?.type) ? a.postflop.type : null) },
    { key: 'flopRounds', arg: 'postflop.rounds', group: 'flop', under: 'flopValues', label: 'Rounds', kind: 'num', def: '', int: true, min: 0, max: 50, off: both, defText: () => '2',
      help: 'Solve preflop, value the flops with those ranges, again. 0: flops are checked down' },
    { key: 'roundSamples', arg: 'postflop.round_iterations', group: 'flop', under: 'flopValues', label: 'Samples per round', kind: 'num', def: '', int: true, min: 0, max: 1e12, off: inRounds(both), defText: () => 'as the solve',
      help: 'Deals before each round\'s flops. Fewer: rougher ranges, faster' },
    { key: 'flops', arg: 'postflop.flops', group: 'flop', under: 'flopValues', label: 'Flops per spot', kind: 'num', def: '', int: true, min: 1, max: 44, off: inRounds(solves), defText: () => '8',
      help: 'Drawn from 44 flop classes; 44 is all of them. Time grows with it' },
    { key: 'maxSpots', arg: 'postflop.max_spots', group: 'flop', under: 'flopValues', label: 'Spots per round', kind: 'num', def: '', int: true, min: 0, max: 10000, off: inRounds(solves), defText: () => '16',
      help: 'The most frequent 2-way pots are solved, the others take their average. Time grows with it' },
    { key: 'minFrequency', arg: 'postflop.min_frequency', group: 'flop', under: 'flopValues', label: 'Skip spots rarer than', kind: 'num', def: '', unit: '% of the deals', min: 0, max: 100, scale: 0.01, off: inRounds(solves), defText: () => '0.2',
      help: 'They take the average of the solved ones' },
    { key: 'flopBets', arg: 'postflop.bets', group: 'flop', under: 'flopValues', label: 'Sizes of the flop solves', kind: 'grid', rows: SIZES, cols: [['size', '% of the pot']], off: inRounds(solves),
      help: 'Blank: flop 33, turn 75, river and raises all-in only, leads as the bets',
      check: (v) => (SIZES.some(([c]) => numbers(v?.[c]?.size ?? '').some((x) => !(x > 0))) ? 'Sizes of the flop solves: numbers above 0, like 33, 75.' : ''),
      send(v, a) { a.postflop.bets ??= {}; for (const [c] of SIZES) { const x = numbers(v?.[c]?.size ?? ''); if (x.length) a.postflop.bets[c] = x; } },
      read: (a) => { const b = a.postflop?.bets; if (!b) return null; const own = Object.fromEntries(SIZES.filter(([c]) => b[c]?.length).map(([c]) => [c, { size: b[c].join(', ') }])); return Object.keys(own).length ? own : null; } },
    { key: 'flopAllin', arg: 'postflop.bets.allin', group: 'flop', under: 'flopValues', label: 'All-in in the flop solves', kind: 'select', def: 'on', options: onOff('Always possible', 'Only as a size'), off: inRounds(solves),
      help: 'All-in beside the sizes on every street. Without it, a street with no size is checked',
      send: (v, a) => { (a.postflop.bets ??= {}).allin = v === 'on'; } },
    { key: 'flopCap', arg: 'postflop.bets.cap', group: 'flop', under: 'flopValues', label: 'Bets and raises per street', kind: 'num', def: '', int: true, min: 1, max: 6, off: inRounds(solves), defText: () => '2', help: 'In the flop solves. More: bigger trees' },
    // Offered to nobody (a bet under a big blind is not legal): a hand that came with its own keeps it.
    { key: 'flopMinBet', arg: 'postflop.caps.min_bet', group: 'flop', under: 'flopValues', label: 'Smallest bet in the flop solves', kind: 'text', def: '', unit: 'bb', off: inRounds(solves), only: (f) => !!f.flopMinBet,
      defText: () => '1', help: 'A size of the flop solves that comes to less is lifted to it. "none": bets under a big blind too, as in hands solved before 30 December 2026',
      check: (v) => (v === NO_MIN_BET || Number(v) >= 1 ? '' : 'Smallest bet in the flop solves: at least 1 big blind, or none.'),
      send: (v, a) => { (a.postflop.caps ??= {}).min_bet = v === NO_MIN_BET ? v : chipsOf(v, a.big_blind); },
      read: (a) => { const x = ownMinBet(a.postflop?.caps?.min_bet, a.big_blind); return typeof x === 'number' ? exact(x / a.big_blind) : x; } },
    { key: 'flopTarget', arg: 'postflop.target_pct', group: 'flop', under: 'flopValues', label: 'Accuracy of the flop solves', kind: 'num', def: '', unit: '% of the pot', min: 0.01, max: 100, off: inRounds(solves), defText: () => '2', help: 'Each flop solve stops here. Lower takes longer' },
    { key: 'flopIterations', arg: 'postflop.max_iterations', group: 'flop', under: 'flopValues', label: 'Most iterations of a flop solve', kind: 'num', def: '', int: true, min: 20, max: 100000, off: inRounds(solves), defText: () => '60', help: 'Stops here even when the accuracy is not reached' },
    { key: 'flopFloor', arg: 'postflop.floor', group: 'flop', under: 'flopValues', label: 'Least weight of a hand', kind: 'num', def: '', unit: '%', min: 0, max: 100, scale: 0.01, off: inRounds(solves), defText: () => '0.2',
      help: 'Hands that do not get there yet still get a value' },
    { key: 'flopSmooth', arg: 'postflop.smooth', group: 'flop', under: 'flopValues', label: 'Smoothing', kind: 'num', def: '', unit: '%', min: 0, max: 100, scale: 0.01, off: inRounds(solves), defText: () => '0',
      help: 'Evens out what few flops leave as noise between similar hands. 100: only the smooth fit' },
    { key: 'flopAverage', arg: 'postflop.average', group: 'flop', under: 'flopValues', label: 'Average the rounds', kind: 'select', def: 'off', options: onOff('On', 'Off'), off: laterRounds(both), ...bool('average'),
      help: 'Each round uses the average of all rounds so far: steadier, covers more flops' },
    { key: 'flopDamping', arg: 'postflop.damping', group: 'flop', under: 'flopValues', label: 'Damping', kind: 'num', def: '', unit: '%', min: 0, max: 95, scale: 0.01, off: (f) => laterRounds(solves)(f) || (f.flopAverage === 'on' ? 'the rounds are averaged' : ''), defText: () => '0',
      help: 'Keeps this much of the round before: against swings' },
    { key: 'flopTournament', arg: 'postflop.tournament', group: 'flop', under: 'flopValues', label: 'Payouts in the flop solves', kind: 'select', def: 'off', options: onOff('On', 'Off'), off: (f) => inRounds(solves)(f) || (f.chip ? 'chip EV has no payouts' : ''), ...bool('tournament'),
      help: 'Flops are solved for prize money, not for chips: the risk of busting after the flop counts. Slower' },
    { key: 'leafIcm', arg: 'postflop.icm', group: 'flop', under: 'flopValues', label: 'Which leaf net', kind: 'select', def: 'auto', off: (f) => inRounds(values('leafnet'))(f) || (f.chip ? 'chip EV has no payouts' : ''),
      options: [['auto', 'Auto (the net for payouts)'], ['on', 'The net for payouts', 'Trained on flops solved for prize money'], ['off', 'The net for chips', 'It does not know the payouts: far off, most in satellites']],
      send: (v, a) => { a.postflop.icm = v === 'on'; },
      help: 'Experiment. The answer says which net it was and how far it is off. With two players left or one prize, prize money counts as chips and Auto takes the net for chips' },
    { key: 'flopThreeWay', arg: 'postflop.three_way', group: 'flop', under: 'flopValues', label: '3-way flops by a net', kind: 'select', def: 'off', options: onOff('On', 'Off'), off: (f) => inRounds(both)(f) || (f.chip ? '' : 'the 3-way net knows chip EV only'), ...bool('three_way'),
      help: 'Experiment: 3-way flops get their own values. Needs a net file on the server (THETA_LEAFNET3); without it the solve is refused' },
    // ---------- betting tree ----------
    { key: 'maxTotal', arg: 'tree.max_bet_total', group: 'tree', label: 'Most in before the flop', kind: 'num', def: '', unit, min: 0.01, scale: chips, defText: () => 'no cap', off: (f) => (f.tree === 'push_fold' ? 'push or fold has no other sizes' : ''),
      help: 'Live cap: the most one player can put in before the flop, blinds included' },
    { key: 'maxTotalPost', arg: 'postflop.postflop_max_bet_total', group: 'tree', label: 'Most in a street after the flop', kind: 'num', def: '', unit, min: 0.01, scale: chips, defText: () => 'no cap',
      off: (f) => mcOnly(f) || (f.tree === 'push_fold' || (f.post === 'off' && f.tree !== 'script') ? 'nobody bets after the flop' : f.flopValues ? 'the flops are not played in this tree' : ''),
      help: 'Live cap: the most one player can put in on the flop, turn or river',
      // A tree script holds the caps after the flop too: it has no postflop argument.
      send: (v, a) => { const x = Number((Number(v) * chips).toPrecision(12)); if (a.tree?.type === 'script') a.tree.postflop_max_bet_total = x; else a.postflop.postflop_max_bet_total = x; },
      read: (a) => { const x = a.postflop?.postflop_max_bet_total ?? a.tree?.postflop_max_bet_total; return x == null ? null : Number((x / chips).toPrecision(10)); } },
    // ---------- payouts ----------
    { key: 'method', arg: 'equity.method', group: 'icm', label: 'ICM of the field', kind: 'select', def: 'auto', off: (f) => (f.field ? '' : f.chip ? 'chip EV has no payouts' : 'only ICM with other tables'),
      options: [['auto', 'Automatic', 'Decided anew for every solve: DE-ICM with more than 20 players left, HRC\'s exact integral up to 20'], ['de', 'DE-ICM', 'Chosen by hand, whatever the field: accurate at any size and fastest in a big field'], ['hrc', 'As HRC', 'Chosen by hand, whatever the field: HRC\'s numbers: an approximation from 100 players at other tables']],
      help: 'How the prize money of a big field is computed' },
    // ---------- where ----------
    { key: 'device', arg: 'device', group: 'where', label: 'Device', kind: 'select', def: 'auto', how: true, off: (f) => (f.mc ? 'Monte Carlo runs on the CPU' : ''),
      options: [['auto', 'Automatic', 'What was measured fastest here'], ['cpu', 'CPU'],
        ['gpu', 'GPU', 'The CPU goes on when the GPU cannot', (f) => (f.bunching === 'none' ? '' : 'needs bunching off')],
        ['gpu_only', 'GPU only', 'An error when the GPU cannot', (f) => (f.bunching === 'none' ? '' : 'needs bunching off')]],
      help: 'Where the 3-way pots are computed' },
    { key: 'memory', arg: 'memory_mb', group: 'where', label: 'Memory limit', kind: 'num', def: '', unit: 'MB', int: true, min: 1, max: 1e9, how: true, off: mcOnly, defText: () => 'what is free',
      help: 'A bigger tree is refused before it is built' },
  ];
}

/** The settings that can count in the Quick MTT form: it is always the enumerated engine, push or fold. @param {Units} [units] */
export const quickSettings = (units) => preflopSettings(units).filter((s) => !s.off?.({ mc: false, tree: 'push_fold', post: 'off', chip: false, field: true, algorithm: 'cfr_plus' }));

/** What the reasons need to know of a request. `engine`: 'monte_carlo' or 'enumerated'. @param {Hand} args @param {string} engine */
export function contextOf(args, engine) {
  const type = args.tree?.type;
  return {
    mc: engine === 'monte_carlo', tree: !type || type === 'push_fold' ? 'push_fold' : type === 'script' ? 'script' : 'full', post: args.postflop?.type || 'off',
    chip: (args.equity?.model || 'chip_ev') === 'chip_ev', field: args.equity?.model === 'mtt_icm',
  };
}

/** Puts the changed settings of a form into its nash arguments.
 *  @template {Hand} A @param {A} args @param {string} engine @param {Form | null | undefined} more @param {Units} [options] */
export function applySettings(args, engine, more, { unit = 'bb', chips = 100 } = {}) {
  Object.assign(args, ofTheFile(more));
  return sendSettings(preflopSettings({ unit, chips }), { ...(more || {}), ...contextOf(args, engine) }, args);
}

/** A request's settings as `form.more` (only the changed ones, so a form stays small). @param {Hand} args @param {Units} [options] */
export function moreFrom(args, { unit = 'bb', chips = args.big_blind || 100 } = {}) {
  const list = preflopSettings({ unit, chips });
  const all = readSettings(list, args);
  const ctx = { ...all, ...contextOf(args, args.engine || 'enumerated') };
  return { ...Object.fromEntries(changedOf(list, ctx).map((s) => [s.key, all[s.key]])), ...ofTheFile(args) };
}

/** Flop values are made while the hand is solved and not kept: such a hand is solved in one go, not sampled on. @param {Hand | null | undefined} args */
export const notSampledOn = (args) => (['realization', 'leafnet'].includes(args?.postflop?.type)
  ? `Solved with ${args?.postflop.type === 'leafnet' ? 'the leaf net' : 'exact flop solves'}: its flop values are not kept, so it cannot be sampled on. Solve it again with more samples.` : '');

/** The same hand under chip EV: what counts only with payouts is left out (a leaf net for payouts is refused there). @param {Hand} args */
export function chipTwin(args) {
  /** @type {Hand} */
  const out = { ...args, equity: { model: 'chip_ev' } };
  if (out.postflop?.icm || out.postflop?.tournament) { const { icm, tournament, ...rest } = out.postflop; void icm; void tournament; out.postflop = rest; }
  return out;
}
