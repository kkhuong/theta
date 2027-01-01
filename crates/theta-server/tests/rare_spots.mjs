// Run by tests/rare_spots.rs: what the pages show of a decision the solver hardly works on (web/app/js/rarespots.js), and of the hands
// it never updated there (handdata.js, simspremodel.js, simsmodel.js). Prints { checks: [{ name, ok, got, want }] }.
//
//   node tests/rare_spots.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const [R, P, M] = [await load('rarespots.js'), await load('simspremodel.js'), await load('simsmodel.js')];
const { CLASS_NAMES } = await load('range.js');
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });

// The marks, in the page's names of the seats.
const seats = ['U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
const page = { seats, unit: { each: 0.5, name: 'bb' } };
const rare = (mark) => R.markOf({ mark, mark_text: 'What the server says it means.', reached_text: '<0.1%', led_off: { player: 2, seat: 'LJ', action: 'C1237.5', frequency: 0.012 } }, page, 'Call 12.38bb');
eq('no mark', R.markOf({ reached_text: '12.0%' }, page), null);
eq('not solved yet', [rare('not_solved_yet').title, rare('not_solved_yet').text], ['Not solved yet', 'What the server says it means. The hand gets here <0.1% of the time. The solution leaves this line when LJ takes "Call 12.38bb" (1.2% of the hands that get there).']);
eq('a rare line', rare('rare_line').title, 'Rare line: depends on unlikely ranges');
const sampled = (more) => R.markOf({ mark: 'rare_line', mark_text: 'It is solved.', visits: 100000, ...more, reached: 0.0001, reached_text: '<0.1%' }, page, '').text;
eq('a sampled one says its deals and what it could gain, in the page\'s unit', sampled({ gain: 0.0942, gain_text: 'About {gain} more.' }), 'It is solved. 100,000 deals came by. About 0.047bb more. The hand gets here <0.1% of the time.');
eq('no gain is not spoken of', sampled({}), 'It is solved. 100,000 deals came by. The hand gets here <0.1% of the time.');
eq('a pass that was stopped', R.passOver({ finished: 7, refused: 0, left: 2, deals_each: 1 }), '7 rare spots solved, 2 left. Those left are as they were: start again to go on.');

// What became of a spot solved when it was opened. The server says UTG for the page's U8, BU for BTN.
const names = { from: ['UTG', 'UTG1', 'LJ', 'HJ', 'CO', 'BU', 'SB', 'BB'], to: seats };
const done = { deals_each: 100000, learned: 1, finished: 1, refused: [], left: 0, stopped: false };
eq('nothing done', [R.aimedText(undefined, names), R.aimedText({ ...done, finished: 0 }, names)], ['', '']);
eq('solved', R.aimedText(done, names), 'Theta solved it with 100,000 deals that get here.');
eq('solved with others', R.aimedText({ ...done, learned: 3, finished: 2 }, names).endsWith('The 2 other rare decisions of this line went on learning with it, each against what the others play now.'), true);
eq('stopped', R.aimedText({ ...done, finished: 0, left: 1, stopped: true }, names), 'Stopped early, so this spot is as it was before.');
eq('refused, in the page\'s names', R.aimedText({ ...done, finished: 0, refused: [{ seat: 'BB', why: 'the ranges of UTG (AA 97%, KK 3%) and BU (AA 100%) never fit together' }] }, names), 'BB\'s decision could not be solved: the ranges of U8 (AA 97%, KK 3%) and BTN (AA 100%) never fit together');

eq('one reason for two decisions', R.aimedText({ ...done, finished: 0, refused: [{ seat: 'CO', why: 'no deal fits' }, { seat: 'BU', why: 'no deal fits' }] }, names), "BTN's decision could not be solved: no deal fits");
const pass = { seed: 1, deals_each: 100000, under_visits: 10000, finished: 140, refused: 0, left: 0 };
eq('the pass', [R.passText(null), R.passText(pass), R.passText({ ...pass, finished: 1, refused: 3, left: 2 })], ['', '140 rare spots solved', '1 rare spot solved, 3 impossible, 2 left']);

eq('all solved: nothing to say', R.unsolvedText({ actions: [] }, 'BB'), '');
eq('a part', R.unsolvedText({ unsolved: { share: 0.125, hands: '22', why: 'the reason' } }, 'BB'), 'Not solved: 12.5% of BB\'s range (the reason). The averages leave these hands out.');
eq('next to nothing', R.unsolvedText({ unsolved: { share: 0.0001 } }, 'BB').startsWith('Not solved: <0.1% of'), true);
eq('nothing solved', R.unsolvedText({ unsolved: { share: 1, why: 'the reason' } }, 'BB'), 'Not solved: all of BB\'s range (the reason).');

// A decision of two actions: AA (168) solved, KK (154) not. No action has KK in it.
const k = (name) => CLASS_NAMES.indexOf(name);
const row = (aa) => { const s = new Array(169).fill(0); s[k('AA')] = aa; return s; };
const missing = new Array(169).fill(0);
missing[k('KK')] = 1;
const reach = new Array(169).fill(0);
reach[k('AA')] = 1; reach[k('KK')] = 1;
const ev = new Array(169).fill(null);
ev[k('AA')] = 2;
const state = { stacks: [900, 900], bets: [0, 100], folded: [false, false], pot: 150, to_call: 50, still_to_act: [1] };
const node = P.preflopNode({
  path: '[]', seats: ['SB', 'BB'], actor: 0, bb: 100, state, reach, unsolved: missing,
  acts: [{ token: 'F', kind: 'fold', frequency: 0, strategy: row(0), ev: null }, { token: 'R1000', kind: 'allin', amount: 10, frequency: 1, strategy: row(1), ev }],
});
eq('a solved hand', [node.cells.AA.unsolved, node.cells.AA.ev], [undefined, 2]);
eq('a hand without a strategy', [node.cells.KK.unsolved, node.cells.KK.ev], [true, null]);
const drawn = M.cellView(node.cells.KK, node.actions, { view: 'ev' });
eq('its cell has no action in it', [drawn.inRange, drawn.unsolved, drawn.parts, drawn.num], [true, true, [], '']);
eq('its neighbour is drawn', M.cellView(node.cells.AA, node.actions).parts.length, 1);
const none = P.preflopNode({ path: '[]', seats: ['SB', 'BB'], actor: 0, bb: 100, state, reach, acts: [{ token: 'F', kind: 'fold', frequency: null, strategy: row(0) }] });
eq('no hand solved: no frequency', [none.actions[0].freq, M.pct(none.actions[0].freq)], [null, '–']);

// The page's hand (solve.js) over a server that only answers: a spot is solved when it is opened, once; after more deals it is a new question.
globalThis.document ??= { addEventListener() {}, documentElement: { dataset: {}, style: {}, classList: { toggle() {} } } };
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };
const [V, A] = [await load('solve.js'), await load('api.js')];
const runs = [];
let refused = [];
Object.assign(A.live, {
  create: async () => 's1', status: async () => ({ state: 'idle', revision: runs.length, deals: 1 }), cancel: async () => {}, close: async () => {},
  run: async (_, body) => { runs.push(body); return { revision: runs.length, deals: 1, result: body.rare_spots ? { rare_spots: { ...done, refused } } : {} }; },
  result: async () => ({ result: { nodes: [], file_info: { contents: 'strategy' } } }),
});
await V.solve({ engine: 'monte_carlo', args: { stacks: [1, 1] }, iterations: 10, work: 'w', memoryChecked: true });
const spot = { path: '[F]', mark: 'not_solved_yet', solvable: true };
const asked = () => runs.filter((r) => r.rare_spots).length;
const open = async () => { V.opened(spot); await new Promise((r) => { setTimeout(r, 20); }); };
await open(); await open();
eq('opened twice, solved once', [asked(), runs.at(-1).rare_spots, V.current.aimed.get('[F]').finished], [1, { node: '[F]' }, 1]);
refused = [{ seat: 'BB', why: 'no deal fits' }];
await V.cont(10, null, { reset: 'all' });
eq('more deals: what was said before is gone', V.current.aimed, null);
await open();
eq('and it is solved again', [asked(), V.current.aimed.get('[F]').refused.length], [2, 1]);
await V.applySteps([{ unlock: {} }]);
eq('a change of the hand too', V.current.aimed, null);
A.fs.info = async () => ({ work: '/w', separator: '/' });
let told = 0;
V.on((what) => { told += what === 'compare' ? 1 : 0; });
await V.startCompare();
eq('the chip EV twin is followed the same way', [V.current.compare.state, V.current.compare.error, V.current.compare.revision, told > 2], ['idle', null, runs.length, true]);
eq('a hand with its regrets can be dealt on', V.canAim(), true);
await V.view('[]');
eq('one that has strategies only cannot', V.canAim(), false);

console.log(JSON.stringify({ checks }));
