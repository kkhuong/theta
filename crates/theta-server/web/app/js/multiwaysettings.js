// theta app: the 3-way page's Advanced settings, as data (advancedmodel.js): what each sends to postflop_solve_multiway.
// The reasons are held to the server by tests/multiway_form.rs.
import { blindOf, hasMinBet, ownMinBet, shown, stepOf } from './amounts.js';
import { allInFrom, readOwnSizes, sendOwnSizes } from './betsizes.js';

/** @import { Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */

export const GROUPS = [['tree', 'Betting tree'], ['stop', 'When the solve stops'], ['memory', 'Memory'], ['device', 'Where it runs'], ['how', 'Algorithm']];

const NTH = ['1st', '2nd', '3rd', '4th'];
/** @param {Form} f */
const cards = (f) => String(f.board || '').replace(/\s+/g, '').length / 2;
/** @param {string} on @param {string} off @returns {Array<[string, string]>} */
const onOff = (on, off) => [['on', on], ['off', off]];
/** @param {string} arg @returns {Pick<Setting, 'send'>} */
const bool = (arg) => ({ send: (v, a) => { a[arg] = v === 'on'; } });
/** @param {Form} f */
const sampled = (f) => (f.algorithm === 'mccfr' ? 'not with sampling' : '');
/** @type {Record<string, (f: Form) => string>} */
const DEALT = { flop: (f) => (cards(f) > 3 ? 'the turn is dealt' : ''), turn: (f) => (cards(f) > 4 ? 'the river is dealt' : '') };

/** What is in the table of own sizes: a row for each player's bets, raises and donk bets. (Nobody acts behind the last one, who has no donk bet.)
 *  @type {import('./betsizes.js').OwnRows} */
const OWN_ROWS = Object.fromEntries([0, 1, 2, 3].flatMap((i) => [[`${i}bet`, [i, 'bet']], [`${i}raise`, [i, 'raise']], ...(i < 3 ? [[`${i}donk`, [i, 'donk']]] : [])]));
/** @param {{ players?: Array<{ name: string }> }} args */
const namesOf = (args) => (args.players || []).map((p) => p.name);

/** @type {Setting[]} */
export const MULTIWAY_SETTINGS = [
  { key: 'ownSizes', arg: 'bets', group: 'tree', label: 'Sizes of one player, and leads', kind: 'grid', def: '',
    rows: [0, 1, 2, 3].flatMap((i) => /** @type {Array<[string, string]>} */ ([[`${i}bet`, `${NTH[i]} to act bets`], [`${i}raise`, `${NTH[i]} raises`], ...(i < 3 ? [[`${i}donk`, `${NTH[i]} leads`]] : [])])), cols: [['flop', 'Flop'], ['turn', 'Turn'], ['river', 'River']],
    rowOff: (r, f) => (Number(r[0]) >= (f.live?.length || 3) ? 'no such player' : r.endsWith('donk') && Number(r[0]) === (f.live?.length || 3) - 1 ? 'nobody acts after this player' : ''),
    colOff: DEALT,
    help: '% of the pot; blank: as above. A lead is a bet into the player who bet last, before they act. Every size grows the tree a lot',
    send: (v, args, f) => sendOwnSizes(v, args, namesOf(args), OWN_ROWS, (street) => DEALT[street]?.(f)),
    read: (args) => readOwnSizes(args, namesOf(args), OWN_ROWS) },
  { key: 'allinThreshold', arg: 'allin_threshold', group: 'tree', label: 'All-in if less than this stays behind', kind: 'num', def: '', unit: '% of the pot', min: 0, max: 1000, scale: 0.01, defText: () => 'off',
    help: 'A bet that leaves less than this behind is all-in instead. Makes the tree smaller' },
  ...allInFrom(DEALT),
  { key: 'maxBet', arg: 'caps.max_bet', group: 'tree', label: 'Max bet', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, defText: () => 'none', help: 'Live cap on one bet or raise' },
  { key: 'maxBetTotal', arg: 'caps.max_bet_total', group: 'tree', label: 'Most per player on a street', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, defText: () => 'no cap', help: 'Live cap: the most one player can put in on a street' },
  { key: 'maxRaises', arg: 'caps.max_raises_per_street', group: 'tree', label: 'Raises a street', kind: 'num', def: '', min: 0, max: 20, int: true, defText: () => 'none', help: 'After the first bet; fewer make the tree smaller' },
  { key: 'increment', arg: 'caps.bet_increment', group: 'tree', label: 'Bet step', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, defText: () => 'any size', help: 'Bets are multiples of this' },
  { key: 'minBet', arg: 'caps.min_bet', group: 'tree', label: 'Min bet', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, only: hasMinBet, defText: (f) => String(shown(f, blindOf(f))), help: 'The smallest bet and raise of this game',
    read: (a) => ownMinBet(a.caps?.min_bet, a.big_blind) },
  { key: 'roundTo', arg: 'round_to', group: 'tree', label: 'Round bets to', kind: 'num', def: 0.01, always: true, blank: 'whole, or 0.01', unit: 'bb', min: 0.0001, chips: true, step: true, defText: (f) => String(shown(f, stepOf(blindOf(f)))),
    help: 'Every bet total is a multiple of this. Blank: whole chips unless that moves a first bet', read: (a) => a.round_to ?? '' },
  { key: 'spikeGuard', arg: 'spike_guard', group: 'stop', label: 'Spike guard', kind: 'select', def: '', how: true, options: [['', 'Auto', 'On with low memory, else off'], ...onOff('On', 'Off')], ...bool('spike_guard'),
    help: 'A solve that ends while its accuracy jumps goes on a little until it is back' },
  { key: 'spikeGrace', arg: 'spike_grace', group: 'stop', label: 'Guard goes on for', kind: 'num', def: '', unit: '% of the iterations', min: 0, max: 1000, scale: 0.01, how: true, defText: () => '25',
    off: (f) => (f.spikeGuard === 'off' || (!f.spikeGuard && f.lowMemory !== 'on') ? 'the spike guard is off' : ''), help: 'How much longer the guard may take. 0: only says that the solve was jumping' },
  { key: 'cache', arg: 'cache', group: 'stop', label: 'Saved answers', kind: 'select', def: 'on', how: true, options: onOff('Use them', 'Solve again'), ...bool('cache'),
    help: 'A spot solved before answers at once; Solve again takes the full time' },
  { key: 'storage', arg: 'compress', group: 'memory', label: 'Storage', kind: 'select', def: '16bit', how: true,
    options: [['16bit', '16-bit', 'Half the memory'], ['f32', '32-bit', 'Twice the memory'], ['auto', 'Auto', '16-bit only when 32-bit does not fit']],
    help: 'How numbers are kept', send: (v, a) => { a.compress = v === 'auto' ? 'auto' : v === '16bit'; }, read: (a) => (a.compress == null ? null : a.compress === 'auto' ? 'auto' : a.compress ? '16bit' : 'f32') },
  { key: 'lowMemory', arg: 'low_memory', group: 'memory', label: 'Low memory', kind: 'select', def: 'off', how: true, options: onOff('On', 'Off'), ...bool('low_memory'), off: sampled,
    help: 'Half the memory without averages, for about 1.25 times the iterations' },
  { key: 'memoryMb', arg: 'memory_limit_mb', group: 'memory', label: 'Memory limit', kind: 'num', def: '', unit: 'MB', min: 1, how: true, defText: () => 'the memory that is free', help: 'A tree that needs more is not solved' },
  { key: 'device', arg: 'device', group: 'device', label: 'Solve on', kind: 'select', def: 'auto', how: true,
    options: [['auto', 'Auto', 'The one measured fastest on this computer; the result says when it was not measured'], ['cpu', 'CPU'], ['gpu', 'GPU', 'What it cannot solve goes to the CPU; the result says why']], help: 'The GPU takes three players' },
  { key: 'algorithm', arg: 'algorithm', group: 'how', label: 'Algorithm', kind: 'select', def: 'dcfr', how: true,
    options: [['dcfr', 'DCFR'], ['cfr+', 'CFR+'], ['dcfr+', 'DCFR+'], ['vanilla', 'CFR'], ['mccfr', 'Sampled deals (MCCFR)', 'Deals cards at random: starts on trees too big for the others, never as accurate'],
      // Research methods (docs/reference/research-methods.md): not in the menu, a spot solved with one keeps it.
      ...[['dcfr-pf', 'DCFR, postflop-solver\'s'], ['pcfr+', 'PCFR+'], ['sapcfr+', 'SAPCFR+'], ['apcfr+', 'APCFR+'], ['apdcfr+', 'APDCFR+'], ['linear', 'Linear']].map(([v, l]) => /** @type {import('#types/settings').Option} */ ([v, l, null, null, true]))],
    help: 'How iterations are weighted. The default was the fastest measured' },
  { key: 'samples', arg: 'mccfr_samples', group: 'how', label: 'Deals an iteration', kind: 'num', def: '', min: 100, max: 1e8, int: true, how: true, defText: () => '10,000', off: (f) => (f.algorithm !== 'mccfr' ? 'only with sampled deals' : ''), help: 'Per player; more are slower and steadier' },
  { key: 'isomorphic', arg: 'isomorphism', group: 'how', label: 'Merge equal suits', kind: 'select', def: 'on', how: true, options: onOff('On', 'Off'), ...bool('isomorphism'),
    off: (f) => (cards(f) === 5 ? 'a river has no cards to come' : f.locks?.length ? 'nodelocks need every card' : sampled(f)), help: 'Cards that differ only by suit are solved once. Off: the same answer, more memory' },
];
