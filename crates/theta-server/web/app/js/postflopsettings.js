// theta app: the Postflop page's Advanced settings, as data (advancedmodel.js says how one is described): what each sends
// to postflop_solve, its default, its limits, and with which other setting it has no effect. The reasons are held to the
// server by tests/postflop_settings.rs: what the form lets through is solved, what it stops is refused or changes nothing.
import { blindOf, shown, stepOf } from './amounts.js';
import { boardCards } from './boardtext.js';
import { isTournament } from './payouts.js';

/** @import { GridValue, Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */

/** The groups, in order: id, title. */
export const GROUPS = [
  ['tree', 'Betting tree'], ['stop', 'When the solve stops'], ['memory', 'Memory'], ['device', 'Where it runs'], ['how', 'Algorithm'],
];

/** @param {Form} f */
const cards = (f) => boardCards(f.board).length;
/** @param {Form} f */
const pio = (f) => (f.algorithm && f.algorithm !== 'theta' ? 'only with Theta\'s algorithm' : '');
/** The answer is the last iterate, not an average: low memory and compact storage. @param {Form} f */
const lastIterate = (f) => f.storage === 'compact' || (f.lowMemory === 'on' && !['16bit', 'compact_avg'].includes(f.storage));
/** @param {Form} f */
const settling = (f) => (f.settle === 'off' ? 'the settled check is off' : '');
/** @param {number} n @param {string} street @returns {(f: Form) => string} */
const gone = (n, street) => (f) => (cards(f) > n ? `the ${street} is dealt` : '');
const LAST_ITERATE = ['dcfr+', 'pcfr+', 'pdcfr+', 'sapcfr+', 'apcfr+', 'apdcfr+', 'sapdcfr+', 'iro-prm+'];
/** How much late iterations count in the average strategy: `cfr_variant` ('' leaves it to the solver). @type {Array<[string, string, string?]>} */
export const AVERAGING = [['', 'Automatic', 't⁴ on turns and on flops with an SPR of 1 or more; t² on flops with an SPR under 1 and on rivers; DCFR+ with low memory and compact storage'],
  ['dcfr', 't²'], ['dcfr-g3', 't³'], ['dcfr-g4', 't⁴']];
/** Research methods (docs/reference/research-methods.md): not in the menu, a spot solved with one keeps it. @type {Array<[string, string]>} */
const RESEARCH = [['dcfr-pf', 'DCFR, postflop-solver\'s'], ['linear', 'Linear'], ['pcfr+', 'PCFR+'], ['pdcfr+', 'PDCFR+'], ['sapcfr+', 'SAPCFR+'], ['apcfr+', 'APCFR+'], ['apdcfr+', 'APDCFR+'], ['sapdcfr+', 'SAPDCFR+'], ['iro-prm+', 'IRO-PRM+']];
/** @param {string} v @returns {(f: Form) => string} */
const variantOff = (v) => (f) => ((lastIterate(f) || f.storage === 'compact_avg') && !LAST_ITERATE.includes(v) ? 'low memory and compact storage need DCFR+' : '');
/** @param {string} on @param {string} off @returns {Array<[string, string]>} */
const onOff = (on, off) => [['on', on], ['off', off]];
/** One threshold of the settled check: `settle` becomes an object that holds it ("early": { early: true }).
 *  @param {string} k @returns {Pick<Setting, 'send'>} */
const settlePart = (k) => ({ send(v, a) { if (typeof a.settle !== 'object') a.settle = a.settle === 'early' ? { early: true } : {}; a.settle[k] = Number(v); } });
/** @param {string} arg @returns {Pick<Setting, 'send'>} */
const bool = (arg) => ({ send: (v, a) => { a[arg] = v === 'on'; } });

/** A choice of the averaging menu. @type {(value: string, label: string, hidden: boolean) => import('#types/settings').Option} */
const averaging = (value, label, hidden) => [value, label, null, variantOff(value), hidden];
/** Which streets of a menu are over. @type {Record<string, (f: Form) => string>} */
const DEALT = { flop: gone(3, 'turn'), turn: gone(4, 'river') };
/** @type {Record<string, string>} */
const UNPRUNED = { linear: 'linear converges far more slowly with it', 'iro-prm+': 'IRO-PRM+ skips no actions' };
/** @type {Setting[]} */
export const POSTFLOP_SETTINGS = [
  // ---------- betting tree ----------
  { key: 'treePreset', arg: 'tree_preset', group: 'tree', label: 'Tree preset', kind: 'select', def: '',
    options: [['', 'The sizes above'], ['gtow_library', 'GTO Wizard library', 'Single-raised pots: flop b20 to b125 with a b33 lead, turn b20 to b200, rivers by SPR']],
    help: 'GTO Wizard\'s library sizes instead of the ones above; a much bigger tree' },
  { key: 'ownSizes', arg: 'bets.oop', group: 'tree', label: 'Sizes of one player, and leads', kind: 'grid', def: '',
    rows: [['oopBet', 'OOP bets'], ['oopRaise', 'OOP raises'], ['donk', 'OOP leads'], ['ipBet', 'IP bets'], ['ipRaise', 'IP raises']],
    cols: [['flop', 'Flop'], ['turn', 'Turn'], ['river', 'River']],
    colOff: DEALT,
    off: (f) => (f.treePreset ? 'the whole tree is chosen above' : ''),
    help: '% of the pot; blank: as above. A lead is OOP\'s bet into the player who bet last. Every size grows the tree',
    send(v, args, f) {
      /** @type {Record<string, [string, string]>} */
      const part = { oopBet: ['oop', 'bet'], oopRaise: ['oop', 'raise'], donk: ['oop', 'donk'], ipBet: ['ip', 'bet'], ipRaise: ['ip', 'raise'] };
      args.bets ??= {};
      for (const [col, street, text] of cellsText(v)) {
        if (DEALT[street]?.(f)) continue;
        const [who, kind] = part[col];
        ((args.bets[who] ??= {})[street] ??= {})[kind] = text;
      }
    },
    read(args) {
      /** @type {GridValue} */
      const out = {};
      for (const [who, kinds] of Object.entries({ oop: { bet: 'oopBet', raise: 'oopRaise', donk: 'donk' }, ip: { bet: 'ipBet', raise: 'ipRaise' } })) {
        for (const [street, b] of Object.entries(args.bets?.[who] || {})) for (const [k, col] of Object.entries(kinds)) if (b?.[k] != null) (out[col] ??= {})[street] = sizeText(b[k]);
      }
      // A lead given for both players is OOP's: IP never leads.
      for (const street of ['flop', 'turn', 'river']) if (args.bets?.[street]?.donk != null) (out.donk ??= {})[street] ??= sizeText(args.bets[street].donk);
      return out;
    } },
  { key: 'allinThreshold', arg: 'allin_threshold', group: 'tree', label: 'All-in if less than this stays behind', kind: 'num', def: '', unit: '% of the pot', min: 0, max: 1000, scale: 0.01, defText: () => 'off',
    help: 'A bet that leaves less than this behind is all-in instead. Makes the tree smaller' },
  ...Object.entries({ flop: 3, turn: 4, river: 5 }).map(([street, n]) => /** @type {Setting} */ ({
    key: `commit${street[0].toUpperCase()}${street.slice(1)}`, arg: `allin_commit.${street}`, group: 'tree', label: `All-in from, ${street}`, kind: 'num', def: '', unit: '% of the stack', min: 1, max: 100, scale: 0.01, defText: () => 'off',
    off: n < 5 ? gone(n, street === 'flop' ? 'turn' : 'river') : undefined,
    help: 'A bet or raise of at least this much of the stack is all-in; GTO Wizard uses 65',
    read: (/** @type {any} (any: a question) */ args) => { const c = args.allin_commit; const x = typeof c === 'object' ? c?.[street] : c; return x == null ? null : Number((x * 100).toPrecision(10)); },
  })),
  { key: 'maxBetTotal', arg: 'caps.max_bet_total', group: 'tree', label: 'Most per player on a street', kind: 'num', def: '', unit: 'bb', min: 0.01, chips: true, defText: () => 'no cap',
    help: 'Live cap: the most one player can put in on a street' },
  // The server's own rounding is to whole chips, or to 0.01 when a first bet would move by more than 3 %; a form in big blinds
  // always says 0.01. A spot that did not say it keeps the server's rule: blank here.
  { key: 'chipUnit', arg: 'chip_unit', group: 'tree', label: 'Round bets to', kind: 'num', def: 0.01, always: true, blank: 'whole, or 0.01', unit: 'bb', min: 0.0001, chips: true, step: true, defText: (f) => String(shown(f, stepOf(blindOf(f)))),
    help: 'Every bet total is a multiple of this. GTO Wizard: 0.05. Blank: whole chips unless that moves a first bet',
    read: (a, chips) => (a.chip_unit != null ? Number((a.chip_unit / chips).toPrecision(10)) : chips > 1 ? Number((1 / chips).toPrecision(10)) : '') },
  { key: 'runoutBets', arg: 'runout_bets', group: 'tree', label: 'Sizes by runout', kind: 'json', def: '', lines: true,
    off: (f) => (cards(f) === 5 ? 'the river is dealt' : ''),
    placeholder: '[{"street": "river", "cards": "4h 9s", "oop": {"bet": "75"}, "ip": {"bet": "33"}}]',
    help: 'A list of rules: other bets on some turn or river cards, lines or SPRs. The first rule that fits counts' },
  // ---------- when it stops ----------
  { key: 'timeLimit', arg: 'time_limit', group: 'stop', label: 'Time limit', kind: 'num', def: '', unit: 'seconds', min: 1, how: true, defText: (f) => (f.fast ? '60 in Fast mode' : 'none'),
    help: 'Stops here even when the accuracy is not reached; the result says so' },
  { key: 'settle', arg: 'settle', group: 'stop', label: 'Settled check', kind: 'select', def: 'early', how: true,
    options: [['early', 'Stop early', 'Stops at the accuracy, or before it once the first decisions no longer move'], ['on', 'Wait for it', 'Goes on past the accuracy until the first decisions no longer move'], ['off', 'Off', 'Stops at the accuracy only']],
    help: 'Whether the first decisions must stop moving. Early is fastest, Wait takes longest',
    send: (v, a) => { a.settle = v === 'on'; },
    read: (args) => { const s = args.settle; return s == null || s === false ? 'off' : s === true || (typeof s === 'object' && !s.early) ? 'on' : 'early'; } },
  { key: 'settleBand', arg: 'settle.band_pp', ...settlePart('band_pp'), group: 'stop', label: 'Frequencies may still move by', kind: 'num', def: '', unit: 'points', min: 0.1, max: 100, how: true, off: settling, defText: (f) => (f.settle === 'on' ? '5' : '2'),
    help: 'How far a first decision\'s frequency may still move. Lower: more iterations' },
  { key: 'settleFloor', arg: 'settle.floor_pct', ...settlePart('floor_pct'), group: 'stop', label: 'No early stop above', kind: 'num', def: '', unit: '% of the pot', min: 0.01, max: 100, how: true, off: (f) => settling(f) || (f.settle === 'on' ? 'only with Stop early' : ''), defText: () => '0.5',
    help: 'No early stop while the solve is less accurate than this' },
  { key: 'settleMin', arg: 'settle.min_iterations', ...settlePart('min_iterations'), group: 'stop', label: 'Settled after', kind: 'num', def: '', unit: 'iterations', min: 1, max: 1e6, int: true, how: true, off: settling, defText: () => '100',
    help: 'No solve counts as settled before this many iterations' },
  { key: 'spikeGuard', arg: 'spike_guard', group: 'stop', label: 'Spike guard', kind: 'select', def: '', how: true,
    options: [['', 'Auto', 'On with low memory and compact storage, else off'], ...onOff('On', 'Off')], ...bool('spike_guard'),
    help: 'A solve that ends while its accuracy jumps goes on a little until it is back' },
  { key: 'spikeGrace', arg: 'spike_grace', group: 'stop', label: 'Guard goes on for', kind: 'num', def: '', unit: '% of the iterations', min: 0, max: 1000, scale: 0.01, how: true, defText: () => '25',
    off: (f) => (f.spikeGuard === 'off' ? 'the spike guard is off' : !f.spikeGuard && !lastIterate(f) && f.storage && f.storage !== 'auto' ? 'the spike guard is off with this storage' : ''),
    help: 'How much longer the guard may take. 0: only says that the solve was jumping' },
  { key: 'cache', arg: 'cache', group: 'stop', label: 'Saved answers', kind: 'select', def: 'on', how: true,
    options: onOff('Use them', 'Solve again'), ...bool('cache'),
    help: 'A spot solved before answers at once; Solve again takes the full time' },
  // ---------- memory ----------
  { key: 'storage', arg: 'storage', group: 'memory', label: 'Storage', kind: 'select', def: 'auto', how: true, off: pio,
    options: [['auto', 'Auto', 'The first of 32-bit, 16-bit and compact that fits the memory'], ['f32', '32-bit', '8 bytes a number pair: the fastest'],
      ['16bit', '16-bit', 'Half the memory, on the CPU, or a GPU without bunching. No nodelocks', (f) => (f.lowMemory === 'on' ? 'low memory is on' : '')],
      ['compact', 'Compact', 'About an eighth of the memory on a flop; more iterations'],
      ['compact_avg', 'Compact, averaged', 'A prototype: compact with averages, CPU only', (f) => (f.lowMemory === 'on' ? 'low memory is on' : '')]],
    help: 'How numbers are kept. Smaller storage fits bigger trees and takes longer' },
  { key: 'lowMemory', arg: 'low_memory', group: 'memory', label: 'Low memory', kind: 'select', def: 'off', how: true, ...bool('low_memory'),
    options: onOff('On', 'Off'), off: (f) => pio(f) || (f.storage === 'compact' ? 'compact storage already is' : ''),
    help: 'Half the memory without averages; 1.15 to 1.7 times the time' },
  { key: 'memoryMb', arg: 'memory_mb', group: 'memory', label: 'Memory limit', kind: 'num', def: '', unit: 'MB', min: 1, how: true, defText: () => 'the memory that is free',
    help: 'A tree that needs more is not solved; auto storage picks what fits' },
  // ---------- device ----------
  { key: 'device', arg: 'device', group: 'device', label: 'Solve on', kind: 'select', def: 'auto', how: true, off: pio,
    options: [['auto', 'Auto', 'The one measured fastest on this computer'], ['cpu', 'CPU'], ['gpu', 'GPU'], ['both', 'CPU and GPU', 'One solve shared by both']],
    help: 'What the GPU cannot solve goes to the CPU; the result says which and why' },
  { key: 'gpuShare', arg: 'gpu_share', group: 'device', label: 'GPU\'s share', kind: 'num', def: '', unit: '% of the work', min: 1, max: 99, scale: 0.01, how: true, defText: () => 'measured in the solve',
    off: (f) => pio(f) || (f.device !== 'both' ? 'only with CPU and GPU' : ''), help: 'How much of each iteration the GPU takes' },
  // ---------- algorithm ----------
  { key: 'algorithm', arg: 'algorithm', group: 'how', label: 'Algorithm', kind: 'select', def: 'theta', how: true, off: (f) => (isTournament(f) ? 'tournament payouts need Theta\'s algorithm' : ''),
    options: [['theta', 'Theta'], ['auto', 'Pio, auto'], ['original_pio', 'Pio, original'], ['pio_cfr', 'Pio CFR'], ['v4_large', 'Pio v4, large trees'], ['v4_small', 'Pio v4, small trees']],
    help: 'Pio\'s own algorithms, to compare; slower, without bunching and tournament payouts' },
  { key: 'variant', arg: 'cfr_variant', group: 'how', label: 'Averaging', kind: 'select', def: '', how: true, off: pio,
    options: [AVERAGING[0],
      ...[...AVERAGING.slice(1), ['dcfr+', 'DCFR+']].map(([v, l]) => averaging(v, l, false)), ...RESEARCH.map(([v, l]) => averaging(v, l, true))],
    help: 'How iterations are weighted. A higher power usually takes fewer iterations to the same accuracy, but more on some polar rivers. t², t³ and t⁴ run on the GPU too, the others on the CPU' },
  { key: 'prune', arg: 'prune', group: 'how', label: 'Skip dead actions', kind: 'select', def: 'off', how: true, off: (f) => pio(f) || (UNPRUNED[f.variant] || ''), ...bool('prune'), options: onOff('On', 'Off'),
    help: '8 to 16 % less work on a turn, slower for a very accurate solve; CPU' },
  { key: 'isomorphic', arg: 'isomorphic', group: 'how', label: 'Merge equal suits', kind: 'select', def: 'on', how: true, ...bool('isomorphic'), options: onOff('On', 'Off'),
    off: (f) => pio(f) || (cards(f) === 5 ? 'a river has no cards to come' : ''),
    help: 'Cards that differ only by suit are solved once. Off: the same answer, up to 3 times the memory' },
];

/** @param {GridValue | null | undefined} v */
function cellsText(v) {
  return Object.entries(v || {}).flatMap(([r, cols]) => Object.entries(cols || {}).map(([c, t]) => [r, c, String(t ?? '').trim()])).filter((x) => x[2] !== '');
}

/** The size text of the form for a street's bets or raises as postflop_solve takes them (text, list or lists by level). @param {unknown} x */
export function sizeText(x) {
  if (x == null) return '';
  if (!Array.isArray(x)) return String(x);
  return x.some(Array.isArray) ? x.map((level) => [level].flat().join(',')).join(' | ') : x.join(',');
}

/** Why a form's bunching does not reach the solver, or '': Pio's algorithms do not take it (the 3-way form has none of them). @param {Form} f */
export const bunchingOff = (f) => (f.live ? '' : pio(f));
