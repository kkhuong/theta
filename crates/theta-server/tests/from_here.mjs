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
eq('before and now', /^Solved on from here to 0\.1% of the pot here, as this hand was solved\. Accurate to [\d.]+% before, [\d.]+% now\.$/.test(lines[0]), true);
const at = { here, can_solve_on: true, solve_on: { accuracy: 0.1 } };
eq('nothing to do where it is that exact already', [at, { ...at, solve_on: { accuracy: 90 } }, { ...at, can_solve_on: false }].map(M.canGetExacter), [true, false, false]);
eq('the whole hand', /^The whole hand: [\d.]+% before, [\d.]+% now\./.test(lines.at(-1)), true);
eq('nothing is before the first decision', [on, { ...on, path: 'r:0' }].map((r) => /Everything before/.test(M.solvedOnLines(r).at(-1))), [true, false]);
eq('actions that moved', M.movedActions(on).length > 0 && M.movedActions(on).every((a) => a.label && a.before !== a.after), true);

eq('whose hands come here, of a hand that is not solved yet', [lines.includes(on.ranges_text), M.solvedOnLines({ ...on, ranges_text: null }).length], [true, lines.length - 1]);
const some = { ...on, reached: false, ran_out: false, guarded: true };
eq('only a guard leaves a rest on purpose', [some, { ...some, guarded: false }].map((r) => /on purpose/.test(M.solvedOnLines(r)[1])), [true, false]);
eq('out of iterations', M.solvedOnLines({ ...some, ran_out: true })[1], 'It ran out of iterations before it was as exact as it can be.');
eq('what is left is said', M.solvedOnLines(some).length, M.solvedOnLines({ ...on, reached: true }).length + 1);
eq('another ending in the words of the server', M.solvedOnLines({ ...on, ending: 'left_as_it_was', said: 'Left.', ranges_text: null }), ['Left.']);

const rare = (mark) => M.markHere({ ...here, mark, mark_text: 'What the server says it means.', reached_text: '<0.1%' });
eq('leftovers', [rare('not_solved_yet').title, rare('not_solved_yet').text], ['Not solved yet', 'What the server says it means. The hand gets here <0.1% of the time.']);
eq('nobody gets here', M.exactText({ ...here, gain: null, exploitability_pct: null }).text, 'How exact this is cannot be said: in the solution nobody gets here.');
eq('a rare line', rare('rare_line').title, 'Rare line: depends on unlikely ranges');

eq('sizes typed', ['33, 125', 'b50 200%', '25, 33,125', '33 %', '33;33', '', 'x', '-5'].map((t) => S.typedSizes(t).sizes || null), [[33, 125], [50, 200], [25, 33, 125], [33], [33], null, null, null]);
const rows = S.sizeRows(sizes, 40);
eq('the rows, most aggressive first', rows.map((a) => [a.label.replace(/ .*/, ''), a.isNew, !!a.tree]), [['b120', true, false], ['b50', false, true], ['b25', true, false], ['Check', false, true]]);
eq('every row has its numbers', rows.every((a) => Number.isFinite(a.tried.freq) && Number.isFinite(a.tried.ev)), true);
const worth = (worth_pct, verdict) => S.worthText({ worth: worth_pct / 5, worth_pct, verdict, to_do: 'Do this.', ranges_off_pct: 8 }, 'BB', (x) => `${x}bb`);
eq('worth', [worth(1.5, 'better'), worth(0.05, 'about_the_same'), worth(9, 'not_solved_enough')], ['With the new sizes BB has 0.3bb more (1.50% of the pot here).', "The new sizes change BB's EV by no more than the two solves are exact to (0.05% of the pot here): about the same.", 'Not solved well enough to tell the sizes apart: the numbers below are no verdict. Do this.']);
eq('what to do where nothing can be told', [worth(9, 'not_solved_enough').endsWith('Do this.'), /too little to tell \(1\.25% of the pot here\).* up to 8% of the pot more or less/.test(worth(1.25, 'too_close_to_tell')), sizes.verdict, sizes.to_do?.startsWith('Solve the whole hand')], [true, true, 'not_solved_enough', true]);
eq('how well it is solved is said', [sizes.solved.length, sizes.solved[0]], [4, 'Both were solved to 0.1% of the pot here, whatever the hand was solved to.']);

console.log(JSON.stringify({ checks }));
