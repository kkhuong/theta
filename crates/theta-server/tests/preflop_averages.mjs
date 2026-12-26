// Run by tests/sims_preflop.rs: what the pages make of a real solve, against averages counted deal by deal.
//
//   node tests/preflop_averages.mjs WEB_APP_JS_DIR CASE.json      CASE: { args, result (the server's), counted: [[path, action, average EV]], near }
//
// The arrays come from the server on purpose: made by hand, they had the page's own wrong order of the 169 classes and proved nothing.
import path from 'node:path';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

globalThis.document ??= { addEventListener() {}, documentElement: { dataset: {}, style: {}, classList: { toggle() {} } } };
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };
const [jsDir, file] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const { actionsOf, fakeHand } = await load('handdata.js');
const { handTree } = await load('hand.js');
const { args, result, counted, near } = JSON.parse(readFileSync(file, 'utf8'));

const nodes = new Map(result.nodes.map((n) => [n.path, n]));
const spot = { args, kind: 'cash' };
const tree = handTree(fakeHand(spot, { nodes, result }, 'test'));
const bad = [];
let checked = 0;
for (const [at, action, want] of counted) {
  const node = nodes.get(at);
  const got = actionsOf(spot, tree, node, nodes)[node.actions.findIndex((a) => a.action === action)].evAvg;
  checked++;
  if (want == null ? got != null : !(Math.abs(got - want) < near)) bad.push(`${at} ${action}: the page says ${got}, counted ${want}`);
}
if (bad.length || !checked) { console.error(bad.join('\n') || 'nothing checked'); process.exit(1); }
console.log(`ok ${checked}`);
