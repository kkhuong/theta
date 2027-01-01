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
const rare = (mark) => R.markOf({ mark, reached_text: '<0.1%', led_off: { player: 2, seat: 'LJ', action: 'C1237.5', frequency: 0.012 } }, seats, 'Call 12.38bb');
eq('no mark', R.markOf({ reached_text: '12.0%' }, seats), null);
eq('not solved yet', [rare('not_solved_yet').title, rare('not_solved_yet').text], ['Not solved yet', 'Too few deals came by, so the numbers here are not a strategy. The hand gets here <0.1% of the time. The solution leaves this line when LJ takes "Call 12.38bb" (1.2% of the hands that get there).']);
eq('a rare line', rare('rare_line').title, 'Rare line: depends on unlikely ranges');
eq('a rare line is solved', rare('rare_line').text.startsWith('This spot is solved, but for ranges that hardly ever get here.'), true);

eq('all solved: nothing to say', R.unsolvedText({ actions: [] }, 'BB'), '');
eq('a part', R.unsolvedText({ unsolved: { share: 0.125, hands: '22' } }, 'BB'), 'Not solved: 12.5% of BB\'s range. No deal has reached those hands here, and the averages leave them out.');
eq('next to nothing', R.unsolvedText({ unsolved: { share: 0.0001 } }, 'BB').startsWith('Not solved: <0.1% of'), true);
eq('nothing solved', R.unsolvedText({ unsolved: { share: 1 } }, 'BB'), 'Not solved: no deal has reached BB here with any hand of the range.');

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

console.log(JSON.stringify({ checks }));
