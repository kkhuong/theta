// theta app: the bet sizes of a spot after the flop, for two players and for more. The fields hold the text as it is typed, and it goes to the solver
// as it is ("33,75", "33,55 | a"): what it means is the solver's to say (theta-study's spots/bets.rs). The fields themselves: betsizeform.js.
import { SOLVER } from './defaults.js';
import { afterFlop, SEATS } from './positions.js';
import { POT_RAISES, POT_SIZES, readSizes } from './typed.js';

/** @import { Grid, GridValue, Setting } from '#types/settings' */
/** @typedef {import('./amounts.js').Form} Form */
/** The sizes of a form: by street [bets, raises]. @typedef {Record<string, [string, string]>} FormSizes */
/** The `bets` of a request. @typedef {Record<string, any>} Bets (any: sizes, or a street's or a player's object of them) */
/** Which player (in the order they act) and which kind of size a row of the table of own sizes is. @typedef {Record<string, [number, string]>} OwnRows */

export const STREETS = ['flop', 'turn', 'river'];

/** How a field looks at the sizes of a kind as they are typed (ui.js listField): why a part is none. The solver reads them the same (bets.rs `SizeList`). @param {string} kind */
export const looksAt = (kind) => (/** @type {string} */ typed) => readSizes(typed, kind === 'raise' ? POT_RAISES : POT_SIZES);

/** `bets` of a request: the form's sizes of the streets that are played, as typed. @param {FormSizes | null | undefined} sizes @param {number} cards on the board */
export const betsArg = (sizes, cards) => Object.fromEntries(STREETS.slice(cards - 3).map((street) => [street, { bet: String(sizes?.[street]?.[0] ?? ''), raise: String(sizes?.[street]?.[1] ?? '') }]));

/** What two players are called in `bets` and `runout_bets`: by their seats where a request says them, else out of position and in position. As the
 *  solver reads them (theta-study's spots/bunching.rs `of_two`; tests/one_reading_of_seats.rs holds the two together).
 *  @param {{ oop?: string | null, ip?: string | null, in_pot?: string[] | null, players?: number | null } | null | undefined} seats
 *  @param {{ table_stacks?: number[] | null } | null} [table] says how many were dealt in where the seats do not @returns {string[]} */
export function twoNames(seats, table) {
  if (seats?.oop && seats.ip) return [seats.oop, seats.ip].map((name) => name.toUpperCase());
  const dealtIn = seats?.players ?? table?.table_stacks?.length;
  const two = (seats?.in_pot || []).map((name) => name.toUpperCase());
  return two.length === 2 && two.every((name) => SEATS.includes(name)) ? two.sort((a, b) => afterFlop(a, dealtIn) - afterFlop(b, dealtIn)) : ['oop', 'ip'];
}

/** A list of sizes as the solver takes it (text, a number, a list, lists by raise level) as text. @param {unknown} x */
export function sizeText(x) {
  if (x == null) return '';
  if (!Array.isArray(x)) return String(x);
  return x.some(Array.isArray) ? x.map((level) => [level].flat().join(',')).join(' | ') : x.join(',');
}

/** The sizes of `kind` at one place of `bets`: an object by its names, sizes alone as its bets. @param {any} place @param {string} kind (any: as Bets) */
const ofKind = (place, kind) => (place == null ? null : typeof place === 'object' && !Array.isArray(place) ? place[kind] : kind === 'bet' ? place : null);

/** Everybody's sizes of a request by street: [bets, raises]. What is left out is as the spot was solved with it (`solved`: a street's place and a kind to
 *  the sizes of an opened file's tree), else as the solver fills it.
 *  @param {Bets | null | undefined} bets @param {(street: number, kind: 'bet' | 'raise') => number[] | undefined} [solved] @returns {FormSizes} */
export function formSizes(bets, solved = () => undefined) {
  /** @param {number} at @param {'bet' | 'raise'} kind */
  const text = (at, kind) => sizeText(ofKind(bets?.[STREETS[at]], kind) ?? bets?.[kind] ?? (solved(at, kind)?.length ? solved(at, kind) : SOLVER.sizes[kind]));
  return Object.fromEntries(STREETS.map((street, at) => [street, [text(at, 'bet'), text(at, 'raise')]]));
}

/** The cells of a table of own sizes that say something: [row, street, text]. @param {GridValue | null | undefined} grid @returns {Array<[string, string, string]>} */
export function cellsText(grid) {
  return Object.entries(grid || {}).flatMap(([row, cols]) => Object.entries(cols || {}).map(([col, text]) => /** @type {[string, string, string]} */ ([row, col, String(text ?? '').trim()]))).filter((x) => x[2] !== '');
}

/** Puts the sizes of single players into a request's `bets`, under their names. @param {GridValue | null | undefined} grid @param {{ bets?: Bets }} args
 *  @param {string[]} names in the order they act @param {OwnRows} rows @param {(street: string) => unknown} isDealt */
export function sendOwnSizes(grid, args, names, rows, isDealt) {
  const bets = args.bets ??= {};
  for (const [row, street, text] of cellsText(grid)) {
    const [player, kind] = rows[row] ?? [];
    if (player === undefined || !names[player] || isDealt(street) || (kind === 'donk' && player === names.length - 1)) continue;
    ((bets[names[player]] ??= {})[street] ??= {})[kind] = text;
  }
}

/** The reverse. Donk bets for everybody are those of everybody who can make one: not of the last to act, behind whom nobody is left. @param {{ bets?: Bets }} args @param {string[]} names @param {OwnRows} rows @returns {GridValue} */
export function readOwnSizes(args, names, rows) {
  /** @type {GridValue} */
  const grid = {};
  for (const [row, [player, kind]] of Object.entries(rows)) {
    if (kind === 'donk' && player >= names.length - 1) continue;
    for (const street of STREETS) {
      const own = args.bets?.[names[player]];
      const sizes = ofKind(own?.[street], kind) ?? own?.[kind] ?? (kind === 'donk' ? ofKind(args.bets?.[street], kind) ?? args.bets?.[kind] : null);
      if (names[player] && sizes != null) (grid[row] ??= {})[street] = sizeText(sizes);
    }
  }
  return grid;
}

/** The first Advanced settings of a betting tree, one list for both pages: the sizes of single players, and when a bet becomes all-in.
 *  @param {{ arg: string, rows: Grid['rows'], rowOff?: Grid['rowOff'], off?: (f: Form) => string, help: string, names: (args: any) => string[], own: OwnRows, dealt: Record<string, (f: Form) => string> }} page (any: a request)
 *  what differs: the rows of the table and whose they are (`own`), the players' names in a request, why a street has no sizes
 *  @returns {Setting[]} */
export const treeSettings = ({ names, own, dealt, ...table }) => [
  { key: 'ownSizes', group: 'tree', label: 'Sizes of one player, and leads', kind: 'grid', def: '', ...table,
    look: (row) => looksAt(own[row]?.[1] ?? 'bet'),
    cols: [['flop', 'Flop'], ['turn', 'Turn'], ['river', 'River']], colOff: dealt,
    send: (v, args, f) => sendOwnSizes(v, args, names(args), own, (street) => dealt[street]?.(f)),
    read: (args) => readOwnSizes(args, names(args), own) },
  { key: 'allinThreshold', arg: 'allin_threshold', group: 'tree', label: 'All-in if less than this stays behind', kind: 'num', def: '', unit: '% of the pot', min: 0, max: 1000, scale: 0.01, defText: () => 'off',
    help: 'A bet that leaves less than this behind is all-in instead. Makes the tree smaller' },
  ...STREETS.map((street) => /** @type {Setting} */ ({
    key: `commit${street[0].toUpperCase()}${street.slice(1)}`, arg: `allin_commit.${street}`, group: 'tree', label: `All-in from, ${street}`, kind: 'num', def: '', unit: '% of the stack', min: 1, max: 100, scale: 0.01, defText: () => 'off',
    off: dealt[street],
    help: 'A bet or raise of at least this much of the stack is all-in; GTO Wizard uses 65',
    read: (/** @type {any} (any: a question) */ args) => { const c = args.allin_commit; const x = typeof c === 'object' ? c?.[street] : c; return x == null ? null : Number((x * 100).toPrecision(10)); },
  })),
];
