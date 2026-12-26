// Mode B against mode A at the same iteration on the same spot (paired). Beside the jump counts, which measure a solve against its own best.
//   node paired.mjs A B [--from 100] [--at 100,200,...] [--by texture|stack] [--extra none|icm|...] FILES
// "Clearly worse": at least 1.25x the other's exploitability and at least 0.02 % of the pot above it.
// A trace ends once it is under its floor, so a spot leaves the comparison when either of its two traces has ended.
import { readFileSync } from 'node:fs';
import { texture } from './analyze.mjs';
const a = process.argv.slice(2), opt = (n, d) => { const i = a.indexOf('--' + n); return i < 0 ? d : a.splice(i, 2)[1]; };
const from = +opt('from', 100), at = opt('at', '100,200,300,400,600,1000').split(',').map(Number), by = opt('by'), extra = opt('extra', 'none');
const [A, B, ...files] = a, key = r => `${r.kind} ${r.board} ${r.behind}bb`;
const rows = files.flatMap(f => readFileSync(f, 'utf8').trim().split('\n').map(l => JSON.parse(l))).filter(r => r.extra === extra);
const pick = m => new Map(rows.filter(r => r.mode === m).map(r => [key(r), r]));
const [ma, mb] = [pick(A), pick(B)], spots = [...ma.keys()].filter(k => mb.has(k));
const med = v => [...v].sort((x, y) => x - y)[v.length >> 1], geo = v => Math.exp(v.reduce((s, x) => s + Math.log(x), 0) / v.length);
const worse = (x, y) => x >= 1.25 * y && x >= y + 0.02;
const g = k => by === 'stack' ? ma.get(k).behind + 'bb' : by ? texture(ma.get(k).board) : 'all';
for (const [name, S] of Object.entries(Object.groupBy(spots, g))) {
  const P = S.map(k => { const b = new Map(mb.get(k).checks); return [k, ma.get(k).checks.filter(c => c[0] >= from && b.has(c[0])).map(([i, e]) => [i, e, b.get(i)])]; });
  console.log(`\n${name}: ${S.length} spots, ${B} against ${A}\n\n| iteration | spots | ${B} better / same / worse | ratio: median, geometric mean | best, worst ratio | ${B} clearly worse | ${A} clearly worse |\n|---|---|---|---|---|---|---|`);
  for (const t of at) {
    const q = P.map(([k, c]) => [k, c.find(x => x[0] === t)]).filter(x => x[1]).map(([k, x]) => [k, x[2] / x[1], x]);
    if (!q.length) continue;
    const r = q.map(x => x[1]).sort((x, y) => x - y), w = q.find(x => x[1] === r.at(-1));
    console.log(`| ${t} | ${q.length} | ${r.filter(x => x < 1).length} / ${r.filter(x => x === 1).length} / ${r.filter(x => x > 1).length} | ${med(r).toFixed(2)}, ${geo(r).toFixed(2)} | ${r[0].toFixed(2)}, ${r.at(-1).toFixed(2)} (${w[0]}) | ${q.filter(x => worse(x[2][2], x[2][1])).length} | ${q.filter(x => worse(x[2][1], x[2][2])).length} |`);
  }
  const all = P.flatMap(([k, c]) => c.map(x => [k, ...x])), cnt = f => { const h = all.filter(f); return `${h.length} on ${new Set(h.map(x => x[0])).size} spots`; };
  const tail = (n, d) => { const h = all.filter(x => worse(x[n], x[d])).sort((x, y) => y[n] / y[d] - x[n] / x[d])[0]; return h ? `${h[n].toFixed(3)} against ${h[d].toFixed(3)} % (${h[0]}, iteration ${h[1]})` : 'none'; };
  const abs = (n, d) => { const h = all.filter(x => worse(x[n], x[d])).sort((x, y) => (y[n] - y[d]) - (x[n] - x[d]))[0]; return h ? `${h[n].toFixed(3)} against ${h[d].toFixed(3)} % (${h[0]}, iteration ${h[1]})` : 'none'; };
  console.log(`\nAll common checks from ${from} on: ${all.length}; ${B} lower at ${(100 * all.filter(x => x[3] < x[2]).length / all.length).toFixed(1)} %. Clearly worse: ${B} at ${cnt(x => worse(x[3], x[2]))}, ${A} at ${cnt(x => worse(x[2], x[3]))}.`);
  console.log(`Largest ratio: ${B} ${tail(3, 2)}; ${A} ${tail(2, 3)}. Largest gap: ${B} ${abs(3, 2)}; ${A} ${abs(2, 3)}.`);
}
