// theta app: the 3-way page's Advanced settings, as data (advancedmodel.js): what each sends to postflop_solve_multiway.
// The reasons are held to the server by tests/multiway_form.rs.
import { blindOf, hasMinBet, ownMinBet, shown, stepOf } from './amounts.js';
import { boardCards } from './boardtext.js';
import { POT_SIZES, sizeAs, sizeParts } from './typed.js';

/** @import { GridValue, Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */
/** Sizes of a street: % of the pot. @typedef {{ bet?: number[], raise?: number[], allin?: boolean }} Menu */

export const GROUPS = [['tree', 'Betting tree'], ['stop', 'When the solve stops'], ['memory', 'Memory'], ['device', 'Where it runs'], ['how', 'Algorithm']];

const NTH = ['1st', '2nd', '3rd', '4th'];
/** @param {Form} f */
const cards = (f) => boardCards(f.board).length;
/** @param {string} on @param {string} off @returns {Array<[string, string]>} */
const onOff = (on, off) => [['on', on], ['off', off]];
/** @param {string} arg @returns {Pick<Setting, 'send'>} */
const bool = (arg) => ({ send: (v, a) => { a[arg] = v === 'on'; } });
/** @param {Form} f */
const sampled = (f) => (f.algorithm === 'mccfr' ? 'not with sampling' : '');
/** @param {unknown} x */
const blank = (x) => String(x ?? '').trim() === '';

/** "33,75" and "a" as the 3-way solver takes a street's sizes: { bet, raise, allin }. Throws on what it cannot take.
 *  @param {unknown} bet @param {unknown} raise @param {string} what */
export function menuOf(bet, raise, what) {
  if (/\|/.test(`${bet}${raise}`)) throw Object.assign(new Error(`${what}: a 3-way tree has one list of raises, without "|".`), { arg: 'bets' });
  const [bets, raises] = [bet, raise].map((text) => sizeParts(text).map((part) => {
    const size = sizeAs(part, POT_SIZES);
    if (!size) throw Object.assign(new Error(`${what}: "${part}" is no size: % of the pot, or "a" for all-in.`), { arg: 'bets' });
    return size;
  }));
  /** @param {typeof bets} list */
  const numbers = (list) => list.flatMap((x) => (x.allIn ? [] : [x.size]));
  return { bet: numbers(bets), raise: numbers(raises), allin: [...bets, ...raises].some((x) => x.allIn) };
}
/** The reverse; a menu that does not say all-in has none, as the solver reads it.
 *  @param {{ bet?: number | number[], raise?: number | number[], allin?: boolean } | null | undefined} m */
export const menuText = (m) => [m?.bet, m?.raise].map((x) => [...[x ?? []].flat(), ...(m?.allin ? ['a'] : [])].join(','));

/** @type {Setting[]} */
export const MULTIWAY_SETTINGS = [
  { key: 'ownSizes', arg: 'players.bets', group: 'tree', label: 'Sizes of one player', kind: 'grid', def: '',
    rows: [0, 1, 2, 3].flatMap((i) => [[`${i}bet`, `${NTH[i]} to act bets`], [`${i}raise`, `${NTH[i]} raises`]]), cols: [['flop', 'Flop'], ['turn', 'Turn'], ['river', 'River']],
    rowOff: (r, f) => (Number(r[0]) >= (f.live?.length || 3) ? 'no such player' : ''),
    colOff: { flop: (f) => (cards(f) > 3 ? 'the turn is dealt' : ''), turn: (f) => (cards(f) > 4 ? 'the river is dealt' : '') },
    help: '% of the pot, "a" all-in; blank: as above. Every size grows the tree a lot',
    // A street given for one player is a whole menu: what is blank comes from the sizes above.
    send(v, args, f) {
      args.players.forEach((/** @type {{ name: string, bets?: Record<string, Menu> }} */ p, /** @type {number} */ i) => {
        for (const [street, at] of /** @type {Array<[string, number]>} */ ([['flop', 3], ['turn', 4], ['river', 5]])) {
          const [bet, raise] = [v[`${i}bet`]?.[street], v[`${i}raise`]?.[street]];
          if (cards(f) > at || (blank(bet) && blank(raise))) continue;
          (p.bets ??= {})[street] = menuOf(blank(bet) ? f.bets[street][0] : bet, blank(raise) ? f.bets[street][1] : raise, `${p.name}, ${street}`);
        }
      });
    },
    read(args) {
      /** @type {GridValue} */
      const out = {};
      (args.players || []).forEach((/** @type {{ bets?: Record<string, Menu> }} */ p, /** @type {number} */ i) => { for (const [street, m] of Object.entries(p.bets || {})) { const [b, r] = menuText(m); (out[`${i}bet`] ??= {})[street] = b; (out[`${i}raise`] ??= {})[street] = r; } });
      return out;
    } },
  { key: 'allinThreshold', arg: 'allin_threshold', group: 'tree', label: 'All-in if less than this stays behind', kind: 'num', def: '', unit: '% of the pot', min: 0, max: 1000, scale: 0.01, defText: () => 'off',
    help: 'A bet that leaves less than this behind is all-in instead. Makes the tree smaller' },
  { key: 'maxBet', arg: 'caps.max_bet', group: 'tree', label: 'Max bet', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, defText: () => 'none', help: 'Live cap on one bet or raise' },
  { key: 'maxBetTotal', arg: 'caps.max_bet_total', group: 'tree', label: 'Most per player on a street', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, defText: () => 'no cap', help: 'Live cap: the most one player can put in on a street' },
  { key: 'maxRaises', arg: 'caps.max_raises_per_street', group: 'tree', label: 'Raises a street', kind: 'num', def: '', min: 0, max: 20, int: true, defText: () => 'none', help: 'After the first bet; fewer make the tree smaller' },
  { key: 'increment', arg: 'caps.bet_increment', group: 'tree', label: 'Bet step', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, defText: () => 'any size', help: 'Bets are multiples of this' },
  { key: 'minBet', arg: 'caps.min_bet', group: 'tree', label: 'Min bet', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, only: hasMinBet, defText: (f) => String(shown(f, blindOf(f))), help: 'The smallest bet and raise of this game',
    read: (a) => ownMinBet(a.caps?.min_bet, a.big_blind) },
  { key: 'roundTo', arg: 'round_to', group: 'tree', label: 'Round bets to', kind: 'num', def: 0.01, unit: 'bb', min: 0.0001, chips: true, step: true, defText: (f) => String(shown(f, stepOf(blindOf(f)))), help: 'Every bet total is a multiple of this' },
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
