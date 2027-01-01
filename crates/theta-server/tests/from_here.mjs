// Run by tests/from_here.rs: what the Sims screen says of how exact one decision is, of solving on from there and of other sizes there
// (web/app/js/fromheremodel.js, othersizesmodel.js).
// Prints { checks: [{ name, ok, got, want }] }.
//
//   node tests/from_here.mjs WEB_APP_JS_DIR ANSWERS_JSON   (ANSWERS_JSON: { here, solved_on, sizes } as the server answers them)
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, answers] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'fromheremodel.js')).href);
const P = await import(pathToFileURL(path.join(jsDir, 'problem.js')).href);
const S = await import(pathToFileURL(path.join(jsDir, 'othersizesmodel.js')).href);
const { here, solved_on: on, sizes } = JSON.parse(readFileSync(answers, 'utf8'));
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });

eq('shares of the pot', [0.1234, 12.34, 0.0004, -1e-9, 1, NaN].map(P.potPct), ['0.12%', '12%', '<0.001%', '<0.001%', '1%', '–']);

// The server's own answers: every field the words need is there.
eq('the exactness has a number', /^Accurate to [\d.]+% of the pot here \(weaker side: .+, [\d.]+%\)$/.test(M.exactText(here).text), true);
eq('no mark where hands come', M.markHere(here), null);
eq('it was put in', on.ending, 'put_in');
const lines = M.solvedOnLines(on);
eq('before and now', /^Solved on from here: accurate to [\d.]+% of the pot before, [\d.]+% now\.$/.test(lines[0]), true);
eq('the whole hand', /^The whole hand: [\d.]+% before, [\d.]+% now\./.test(lines.at(-1)), true);
eq('actions that moved', M.movedActions(on).length > 0 && M.movedActions(on).every((a) => a.label && a.before !== a.after), true);

const some = { ...on, reached: false, ran_out: false };
eq('out of iterations', M.solvedOnLines({ ...some, ran_out: true })[1], 'It ran out of iterations before it was as exact as it can be.');
eq('what is left is said', M.solvedOnLines(some).length, M.solvedOnLines({ ...on, reached: true }).length + 1);
eq('another ending in the words of the server', M.solvedOnLines({ ...on, ending: 'left_as_it_was', said: 'Left.' }), ['Left.']);

const rare = (mark) => M.markHere({ ...here, mark, reached_text: '<0.1%' });
eq('leftovers', [rare('not_solved_yet').title, rare('not_solved_yet').text], ['Not solved yet', 'Almost nobody gets here, so the solver hardly worked on it: the numbers are leftovers, not a strategy. The hand gets here <0.1% of the time.']);
eq('nobody gets here', M.exactText({ ...here, gain: null, exploitability_pct: null }).text, 'How exact this is cannot be said: in the solution nobody gets here.');
eq('a rare line', rare('rare_line').title, 'Rare line: depends on unlikely ranges');

eq('sizes typed', ['33, 125', 'b50 200%', '25, 33,125', '33 %', '33;33', '', 'x', '-5'].map((t) => S.typedSizes(t).sizes || null), [[33, 125], [50, 200], [25, 33, 125], [33], [33], null, null, null]);
const rows = S.sizeRows(sizes, 40);
eq('the rows, most aggressive first', rows.map((a) => [a.label.replace(/ .*/, ''), a.isNew, !!a.tree]), [['b120', true, false], ['b50', false, true], ['b25', true, false], ['Check', false, true]]);
eq('every row has its numbers', rows.every((a) => Number.isFinite(a.tried.freq) && Number.isFinite(a.tried.ev)), true);
const worth = (worth_pct, verdict) => S.worthText({ worth: worth_pct / 5, worth_pct, verdict }, 'BB', (x) => `${x}bb`);
eq('worth', [worth(1.5, 'better'), worth(0.05, 'about_the_same'), worth(9, 'not_solved_enough')], ['With the new sizes BB has 0.3bb more (1.50% of the pot here).', "The new sizes change BB's EV by no more than the two solves are exact to (0.05% of the pot here): about the same.", 'Not solved well enough to tell the sizes apart: the numbers below are no verdict. What is open is said under them.']);
eq('how well it is solved is said', sizes.solved.length, 3);

console.log(JSON.stringify({ checks }));
