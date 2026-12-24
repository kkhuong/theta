// t^2 against t^4 as real solves stop: checks every quarter of the iterations (10 to 50), stop at the target or the cap.
//   node averages.mjs TRACES.jsonl CAP [A B] [--by texture|stack]
import { readFileSync } from 'node:fs';
import { texture, first } from './analyze.mjs';
const a = process.argv.slice(2), at = a.indexOf('--by'), by = at < 0 ? null : a.splice(at, 2)[1];
const [file, cap, A = 'avg', B = 'g4'] = a, rows = readFileSync(file, 'utf8').trim().split('\n').map(JSON.parse).filter(r => r.extra === 'none');
const solve = (c, t) => { const m = new Map(c); let i = 0, best = Infinity, e; const last = c.at(-1);
  while (i < +cap) { i = Math.min(+cap, i + Math.min(50, Math.max(10, i >> 2))); const j = i % 2 ? i + 1 : i;
    e = m.get(j) ?? (j > last[0] ? last[1] : NaN); if (e <= t) return { i, e, hit: 1, best: Math.min(best, e) }; best = Math.min(best, e); }
  return { i, e, hit: 0, best }; };
const spots = rows.filter(r => r.mode === A).map(r => ({ a: r, b: rows.find(x => x.mode === B && x.board === r.board && x.behind === r.behind) })).filter(s => s.b);
const groups = by ? Object.groupBy(spots, s => by === 'stack' ? s.a.behind + 'bb' : texture(s.a.board)) : { all: spots };
console.log(`| spots | target | reached: ${A} / ${B} | iterations ${B} / ${A}: median (geometric) | worst for ${B} | ${B} over 10 % slower | sooner / same / later | stopped by the cap in a jump: ${A} / ${B} |\n|---|---|---|---|---|---|---|---|`);
for (const [g, S] of Object.entries(groups)) for (const t of [0.5, 0.3, 0.1, 0.05]) {
  const p = S.map(s => [solve(s.a.checks, t), solve(s.b.checks, t), s]), both = p.filter(([x, y]) => x.hit && y.hit), q = both.map(([x, y]) => y.i / x.i).sort((x, y) => x - y);
  const bad = k => p.filter(x => !x[k].hit && x[k].e >= 1.25 * x[k].best && x[k].e >= x[k].best + 0.02).length, w = both.sort((x, y) => y[1].i / y[0].i - x[1].i / x[0].i)[0];
  console.log(`| ${g} (${S.length}) | ${t} % | ${p.filter(x => x[0].hit).length} / ${p.filter(x => x[1].hit).length} | ${q.length ? `${q[q.length >> 1].toFixed(2)}x (${Math.exp(q.reduce((s, x) => s + Math.log(x), 0) / q.length).toFixed(2)}x)` : '-'} | ${w ? `${(w[1].i / w[0].i).toFixed(2)}x ${w[2].a.board} ${w[2].a.behind}bb ${w[0].i}->${w[1].i}` : '-'} | ${q.filter(x => x > 1.1).length} | ${q.filter(x => x < 1).length} / ${q.filter(x => x === 1).length} / ${q.filter(x => x > 1).length} | ${bad(0)} / ${bad(1)} |`);
}
