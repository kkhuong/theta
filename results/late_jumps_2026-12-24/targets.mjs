// Iterations to a target for modes A and B on the same spots: node targets.mjs A B FILE.jsonl ...
import { readFileSync } from 'node:fs';
import { first } from './analyze.mjs';
const [A, B, ...files] = process.argv.slice(2), m = new Map();
for (const r of files.flatMap(f => readFileSync(f, 'utf8').trim().split('\n').filter(Boolean).map(JSON.parse))) m.set([r.kind, r.board, r.behind, r.extra, r.mode].join(' '), r);
const street = b => ['flop', 'turn', 'river'][b.length / 2 - 3];
const out = {};
for (const [k, a] of m) if (a.mode === A) {
  const b = m.get([a.kind, a.board, a.behind, a.extra, B].join(' ')); if (!b) continue;
  for (const t of [0.5, 0.3, 0.1, 0.05]) {
    const x = first(a.checks, t), y = first(b.checks, t), g = `${a.kind} ${street(a.board)} ${a.extra} to ${t} %`;
    const o = out[g] ??= { r: [], onlyA: 0, onlyB: 0, none: 0, slow: [] };
    if (x && y) { o.r.push(y / x); if (y > 1.1 * x) o.slow.push(`${a.board} ${a.behind}bb ${x}->${y}`); } else if (x) o.onlyA++; else if (y) o.onlyB++; else o.none++;
  }
}
console.log(`| ${B} against ${A} | spots | median | all together (geometric) | range | over 10 % slower | only ${A} got there | only ${B} | neither |\n|---|---|---|---|---|---|---|---|---|`);
for (const [g, o] of Object.entries(out)) { const v = o.r.sort((a, b) => a - b), n = v.length; if (!n) continue;
  console.log(`| ${g} | ${n} | ${v[n >> 1].toFixed(2)}x | ${Math.exp(v.reduce((s, x) => s + Math.log(x), 0) / n).toFixed(2)}x | ${v[0].toFixed(2)}-${v[n - 1].toFixed(2)}x | ${o.slow.length} | ${o.onlyA} | ${o.onlyB} | ${o.none} |`); }
