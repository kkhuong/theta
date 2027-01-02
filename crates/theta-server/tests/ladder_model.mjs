// Run by tests/ladder_model.rs: drives the exploit ladder's model (web/app/js/laddermodel.js) in node on a ladder the
// test ran through theta-api and prints one JSON object: every check as {name, ok, got, want}.
//
//   node tests/ladder_model.mjs WEB_APP_JS_DIR LADDER_JSON
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, file] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'laddermodel.js')).href);
const { ladder, node, root } = JSON.parse(fs.readFileSync(file, 'utf8'));
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });
const near = (name, got, want, tol = 1e-6) => checks.push({ name, ok: got != null && Math.abs(got - want) <= tol, got, want });
const throws = (name, fn) => { let ok = false; try { fn(); } catch { ok = true; } checks.push({ name, ok, got: ok ? 'threw' : 'no error', want: 'threw' }); };

// ---------- steps ----------
eq('parseSteps: +5 +10 +20', M.parseSteps('+5 +10 +20'), [5, 10, 20]);
eq('parseSteps: commas, unsorted, repeated, %', M.parseSteps('20,5, 10% 5'), [5, 10, 20]);
throws('parseSteps: 0 is refused', () => M.parseSteps('0 5'));
throws('parseSteps: over 100 is refused', () => M.parseSteps('150'));
throws('parseSteps: empty is refused', () => M.parseSteps('  '));

// ---------- names and leaks ----------
const names = { oop: 'BB', ip: 'BTN' };
eq('playerName: OOP is BB', M.playerName('OOP', names), 'BB');
eq('playerName: without names', M.playerName('ip', null), 'IP');
eq('leaksFor: facing a bet, all four', M.leaksFor(node.actions).map((l) => l[0]), ['overfold', 'overcall', 'underbluff', 'passive']);
eq('leaksFor: check or bet, no fold leaks', M.leaksFor(root.actions).map((l) => l[0]), ['underbluff', 'passive']);
eq('ladderArgs', M.ladderArgs({ handle: 'h', line: 'r:0:c:b30', leak: 'overfold', steps: '+20 +5', earlier: false, accuracy: '0.3', maxIterations: 250 }),
  { handle: 'h', line: 'r:0:c:b30', leak: 'overfold', steps: [5, 20], earlier_at_theory: false, accuracy: 0.3, max_iterations: 250 });

// ---------- columns ----------
const cols = M.ladderColumns(ladder, names);
eq('columns: Theory, +5, +20', cols.map((c) => c.label), ['Theory', '+5', '+20']);
eq('columns: keys', cols.map((c) => c.key), ['theory', '+5', '+20']);
const fold = (c) => M.leakFrequency(c, ladder);
near('leakFrequency: theory is the node\'s fold', fold(cols[0]), node.actions.find((a) => a.action === 'fold').frequency, 1e-4);
near('leakFrequency: +5 folds 5 points more', fold(cols[1]) - fold(cols[0]), 0.05, 2e-3);
near('leakFrequency: +20 folds 20 points more', fold(cols[2]) - fold(cols[0]), 0.2, 2e-3);
eq('theory: no change', cols[0].change, { oop: 0, ip: 0 });
near('+20: the change is the record\'s', cols[2].change.ip, ladder.rows[1].change.ip);
near('+20: EV OOP + change = theory + change', cols[2].ev.oop - cols[0].ev.oop, cols[2].change.oop, 1e-4);
eq('replies: BTN (IP) before, in our names', [cols[0].replies[0].player, cols[0].replies[0].at], ['BTN', 'before']);
eq('replies: the line in our names', cols[0].replies[0].line, 'BB x');
eq('replies: before, and after the all-in by its short name', cols[0].replies.map((r) => r.when), ['before', 'after allin']);
eq('replies: a grid per hand class', Object.keys(cols[2].replies[0].grid).length > 20, true);
eq('replies: each class sums to 1', Object.values(cols[2].replies[0].grid).every((g) => Math.abs(g.strategy.reduce((a, b) => a + (b ?? 0), 0) - 1) < 1e-3), true);
eq('no trees kept: no files', cols.map((c) => c.file), [null, null, null]);
eq('not capped', cols.map((c) => c.capped), [false, false, false]);

// ---------- lines that change most ----------
const lines = M.changedLines(ladder, names, 5);
eq('changedLines: at most 5', lines.length <= 5 && lines.length > 0, true);
eq('changedLines: one change per step', lines.every((l) => l.change.length === 2), true);
const size = (l) => Math.max(...l.change.map((x) => Math.abs(x ?? 0)));
eq('changedLines: largest first', lines.every((l, i) => i === 0 || size(lines[i - 1]) >= size(l)), true);
eq('changedLines: our names', lines.every((l) => ['BB', 'BTN'].includes(l.player)), true);
eq('a line in words', [M.lineWords('OOP x, IP b33, BB allin', { oop: 'BB', ip: 'BTN' }), M.lineWords('root', null), M.actionWord('f'), M.actionWord('r55')], ['BB check, BTN b33, BB all-in', 'first decision', 'fold', 'r55']);
eq('fmtPoints', [M.fmtPoints(5), M.fmtPoints(2.5)], ['5', '2.5']);

process.stdout.write(JSON.stringify({ checks }));
