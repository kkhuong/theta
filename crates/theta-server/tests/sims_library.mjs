// Run by tests/sims_library.rs: drives the Sims Library's model (web/app/js/librarymodel.js) and the strip's grouped
// folds (simsmodel.js groupFolds) in node and prints one JSON object: every check as {name, ok, got, want}. Synthetic
// answers only (no GTOW, Octopi or Range Library data).
//
//   node tests/sims_library.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const L = await import(pathToFileURL(path.join(jsDir, 'librarymodel.js')).href);
const S = await import(pathToFileURL(path.join(jsDir, 'simsmodel.js')).href);
const P = await import(pathToFileURL(path.join(jsDir, 'simspremodel.js')).href);
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });
const near = (name, got, want, tol = 1e-9) => checks.push({ name, ok: Math.abs(got - want) <= tol, got, want });

// Seats: the last n of U9 .. BB; heads-up SB BB.
eq('seats: 8-max', L.SEATS(8), ['U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB']);
eq('seats: heads-up', L.SEATS(2), ['SB', 'BB']);
eq('tokens', L.tokensOf('F-F-R2'), ['F', 'F', 'R2']);
eq('tokens: root', L.tokensOf(''), []);

// The tree: a synthetic answer of library_spots.
const tree = [
  { id: 'cash', label: 'Cash', count: 0, children: [] },
  { id: 'chipev', label: 'MTT ChipEV', count: 30, children: [{ id: '8', label: '8-max', players: 8, count: 30, children: [{ id: '25', label: '25bb', depth: 25, count: 20 }, { id: '40', label: '40bb', depth: 40, count: 10 }] }] },
  { id: 'icm', label: 'MTT ICM', count: 5, children: [{ id: 'bubble', label: 'Bubble', count: 5, children: [{ id: '6', label: '6-max', players: 6, count: 5, children: [{ id: '15', label: '15bb', depth: 15, count: 5 }] }] }] },
];
eq('selOf: chip EV 8-max 25bb', L.selOf(tree, ['chipev', '8', '25']), { format: 'chipev', players: 8, depth: 25 });
eq('selOf: ICM bubble 6-max', L.selOf(tree, ['icm', 'bubble', '6']), { format: 'icm', stage: 'bubble', players: 6 });
eq('crumbs', L.selCrumbs({ format: 'icm', stage: 'bubble', players: 8, depth: 25 }), ['MTT ICM', 'Bubble', '8-max', '25bb']);
eq('selOf before the tree', L.selOf(null, ['icm', 'bubble', '6', '15']), { format: 'icm', stage: 'bubble', players: 6, depth: 15 });
eq('crumbs: heads-up', L.selCrumbs({ format: 'chipev', players: 2 }), ['MTT ChipEV', 'Heads-up']);
eq('depths under 8-max', L.depthsAt(tree, { format: 'chipev', players: 8 }).map((d) => d.label), ['25bb', '40bb']);
eq('depths under ICM bubble 6-max', L.depthsAt(tree, { format: 'icm', stage: 'bubble', players: 6 }).map((d) => d.depth), [15]);

// The arguments of a search.
const folders = { library: '/t/library', reference: ['/r/packs'] };
eq('args: selection', L.spotsArgs({ sel: { format: 'chipev', players: 8, depth: 25 } }, folders),
  { library: '/t/library', reference: [{ path: '/r/packs' }], format: 'chipev', players: 8, depth: 25 });
eq('args: Theta only, downloaded off', L.spotsArgs({ view: 'theta' }, {}), { sources: ['theta'] });
eq('args: downloaded, a search', L.spotsArgs({ view: 'downloaded', query: ' BTN vs BB ' }, {}), { on_disk_only: true, query: 'BTN vs BB' });
eq('args: favourites drop the selection', L.spotsArgs({ favourites: true, sel: { format: 'icm' } }, {}), { favourites_only: true });

// Colours: all-in purple, raises red from the biggest, call green, fold blue.
const grid = { actions: [
  { code: 'R25', allin: true, freq: 10, shares: Array(169).fill(0.1) },
  { code: 'R6', allin: false, freq: 20, shares: Array(169).fill(0.2) },
  { code: 'C', allin: false, freq: 30, shares: Array(169).fill(0.3) },
  { code: 'F', allin: false, freq: 40, shares: Array(169).fill(0.4) },
] };
eq('colours', L.chartActions(grid).map((a) => a.color), [S.ACTION_COLORS.allin, S.ACTION_COLORS.raise[0], S.ACTION_COLORS.call, S.ACTION_COLORS.fold]);
near('chart freq 0..1', L.chartActions(grid)[3].freq, 0.4);
eq('mini cell parts', L.miniCell(grid, 0).map((p) => p.flex), [10, 20, 30, 40]);
// The compact chart: 2 % steps in 0-9A-Za-z.
const dec = L.decodeChart({ actions: [{ code: 'R2', allin: false }, { code: 'F', allin: false }], enc: ['P'.repeat(169), 'P'.repeat(169)] });
near('decode: P is 50%', dec.actions[0].shares[0], 0.5);
eq('decode: none', L.decodeChart(null), null);

// The table after a line: 8-max 25bb, BB ante 1bb from the stack; BTN opens to 2, SB folds.
const meta = { players: 8, depth: 25, ante: { type: 'bb', bb: 1, on_top: false } };
let st = L.lineState(meta, L.tokensOf('F-F-F-F-F-R2-F'));
near('BB behind after its ante and blind', st.stacks[7], 23);
near('BTN behind', st.stacks[5], 23);
near('pot: ante 1 + SB 0.5 + BB 1 + BTN 2', st.pot, 4.5);
eq('folded', st.folded, [true, true, true, true, true, false, true, false]);
eq('to act: BB', st.next, 7);
// 0.125 each on top: every stack is 25 after the ante.
st = L.lineState({ players: 8, depth: 25, ante: { type: 'each', bb: 0.125, on_top: true } }, []);
near('ante on top: the BTN keeps 25', st.stacks[5], 25);
near('ante on top: pot 1 + 1.5', st.pot, 2.5);
// A jam is all-in.
st = L.lineState({ players: 2, depth: 10, ante: { type: 'none' } }, ['R10']);
eq('heads-up jam: SB all-in', st.allIn, [true, false]);

// A reference decision as the Sims screen's node.
const answer = { node: { line: 'F-F-F-F-F-R2-F', seat: 7, actor: 'BB', reach: null, grid } };
const n = P.preflopNode(L.refNode(answer, { ...meta, line: 'F-F-F-F-F-R2-F' }));
eq('node: actor', n.actor, 'BB');
eq('node: actions most aggressive first', n.actions.map((a) => a.label), ['All-in 24bb', 'Raise 6bb', 'Call 2bb', 'Fold']); // the BB's ante came out of its 25bb
near('node: pot', n.pot, 4.5);
near('node: AA all-in share', n.cells.AA.strategy[0], 0.1);
near('node: 72o fold share', n.cells['72o'].strategy[3], 0.4);
eq('node: chart AA is server 168', L.CHART_CLASSES[0], 'AA');

// The strip: seats that folded one after another become one card.
const seat = (i, pos, label, freq, status = 'past') => ({ kind: 'seat', index: i, status, pos, stack: 25, acts: [{ label: 'Raise 2bb', freq: 1 - freq, chosen: label !== 'Fold' }, { label: 'Fold', freq, chosen: label === 'Fold' }] });
const cards = [seat(0, 'U8', 'Fold', 0.9), seat(1, 'U7', 'Fold', 0.8), seat(2, 'LJ', 'Fold', 0.5), seat(3, 'HJ', 'Raise', 0.7), seat(4, 'CO', 'Fold', 0.9), seat(5, 'BTN', 'Fold', 0.5, 'cur')];
const g = S.groupFolds(cards);
eq('folds: one card for U8..LJ', g.map((c) => c.kind), ['folds', 'seat', 'seat', 'seat']);
eq('folds: from, to, count', [g[0].from, g[0].to, g[0].count], ['U8', 'LJ', 3]);
near('folds: how often all fold', g[0].freq, 0.9 * 0.8 * 0.5);
eq('folds: a single fold stays a seat', g[2].pos, 'CO');
eq('folds: opened stays seats', S.groupFolds(cards, new Set([0])).map((c) => c.kind), ['seat', 'seat', 'seat', 'seat', 'seat', 'seat']);
eq('folds: the current card never joins', S.groupFolds([seat(0, 'U8', 'Fold', 0.9), seat(1, 'U7', 'Fold', 0.9, 'cur')]).map((c) => c.kind), ['seat', 'seat']);

console.log(JSON.stringify({ checks }));
