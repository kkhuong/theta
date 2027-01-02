// Run by tests/sims_about_equal.rs: the preflop Sims screen (web/app/js/simspre.js) of a real answer says of a hand that its two best actions are about equal
// where the answer tells no EVs that near apart, and of no other hand.
//
//   node tests/sims_about_equal.mjs CASE.json      CASE: { args, result (the server's) }
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Node } from './small_page.mjs';

const kept = new Map();
globalThis.localStorage = { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, value), removeItem: (key) => kept.delete(key) };
globalThis.sessionStorage = globalThis.localStorage;
globalThis.requestAnimationFrame = () => 0;

const { args, result } = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const idle = { state: 'idle', revision: 1, iterations: result.iterations };
globalThis.fetch = async (url) => ({ ok: true, status: 200, json: async () => (String(url).endsWith('/result') ? { ...idle, result: structuredClone(result) } : idle) });

const solver = await import('../web/app/js/solve.js');
const { preflopSims } = await import('../web/app/js/simspre.js');
const { handPanel } = await import('../web/app/js/simscreen.js');
solver.showSession('a-session', { args, kind: 'cash', engine: 'enumerated' });
assert.ok(await solver.restore(), 'the solve is shown');
const nothing = () => {};
const screen = preflopSims({ edit: nothing, save: nothing, classic: nothing, flop: nothing });
await screen.open('[]');

const { node } = screen;
const said = result.nodes.find((one) => one.path === '[]').quality;
assert.ok(said.about_equal_ev > 0, 'the answer says what it tells apart');
assert.equal(node.aboutEqual, said.about_equal_ev);
const counts = { near: 0, apart: 0 };
for (const [sel, cell] of Object.entries(node.cells)) {
  const [best, second] = cell.actionEv.filter((ev) => ev != null).sort((one, other) => other - one);
  const near = best - second <= said.about_equal_ev;
  counts[near ? 'near' : 'apart']++;
  assert.equal(/two best actions are about equal/.test(handPanel({ node, sel, cell }).textContent), near, `${sel}: ${best} and ${second}`);
}
assert.ok(counts.near && counts.apart, `both kinds of hands: ${JSON.stringify(counts)}`);
screen.dispose();
