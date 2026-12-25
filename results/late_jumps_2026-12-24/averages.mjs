// Mode B against mode A, paired by spot, as real solves stop (guard_replay with the cap a turn has).
//   node averages.mjs REPLAY_BINARY TRACES.jsonl CAP A B [--by texture|stack]
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { texture, jumps } from './analyze.mjs';
const a = process.argv.slice(2), at = a.indexOf('--by'), by = at < 0 ? null : a.splice(at, 2)[1];
const [bin, file, cap, A, B] = a, lines = s => s.trim().split('\n').filter(Boolean).map(l => JSON.parse(l));
const key = r => r.board + ' ' + r.behind + 'bb', rows = lines(readFileSync(file, 'utf8')).filter(r => r.extra === 'none');
const group = r => by === 'stack' ? r.behind + 'bb' : by ? texture(r.board) : 'all';
const pairs = rows.filter(r => r.mode === A).map(r => [r, rows.find(x => x.mode === B && key(x) === key(r))]).filter(p => p[1]);
const cache = {};
const groups = Object.groupBy(pairs, p => group(p[0]));
const C = (n, k) => { let x = 1; for (let i = 0; i < k; i++) x = x * (n - i) / (i + 1); return x; };
const mcnemar = (x, y) => { const n = x + y, m = Math.min(x, y); let p = 0; for (let k = 0; k <= m; k++) p += C(n, k); return n ? Math.min(1, 2 * p / 2 ** n) : 1; };
// A run that goes on past its target: jumps that start below 0.5 % of the pot, and what a fixed iteration count returns.
const late = r => jumps(r.checks).jumps.filter(j => j.best < 0.5);
const inside = (r, lo) => { const c = r.checks; let best = Infinity, n = 0, k = 0, w = 1; for (const [i, e] of c) { best = Math.min(best, e); if (i >= lo) { n++; if (e >= 1.25 * best && e >= best + 0.02) k++; w = Math.max(w, e / best); } } return [k, n, w]; };
console.log(`| spots | late jump: ${A} | ${B} | only ${A} | only ${B} | p (McNemar) | stops from 100 on in a jump: ${A} | ${B} | worst, ${A} | worst, ${B} |\n|---|---|---|---|---|---|---|---|---|---|`);
for (const [g, P] of Object.entries(groups)) {
  const j = P.map(p => p.map(r => late(r).length > 0)), n = f => j.filter(f).length, s = [0, 1].map(k => P.map(p => inside(p[k], 100)).reduce((x, y) => [x[0] + y[0], x[1] + y[1], Math.max(x[2], y[2])], [0, 0, 1]));
  const w = [0, 1].map(k => P.flatMap(p => late(p[k]).map(x => ({ ...x, s: key(p[k]) }))).sort((x, y) => y.factor - x.factor)[0]), t = x => x ? `${x.best.toFixed(3)} to ${x.peak.toFixed(3)} % (${x.factor.toFixed(1)}x) ${x.s}` : '-';
  console.log(`| ${g} (${P.length}) | ${n(x => x[0])} | ${n(x => x[1])} | ${n(x => x[0] && !x[1])} | ${n(x => !x[0] && x[1])} | ${mcnemar(n(x => x[0] && !x[1]), n(x => !x[0] && x[1])).toFixed(3)} | ${(100 * s[0][0] / s[0][1]).toFixed(1)} % | ${(100 * s[1][0] / s[1][1]).toFixed(1)} % | ${t(w[0])} | ${t(w[1])} |`);
}
console.log(`\n| spots | target | reached: ${A} / ${B} | iterations, ${B} against ${A}: median, geometric mean | ${B} sooner / same / later | ${B} over 10 % slower | worst | median stop: ${A} / ${B} | median % there: ${A} / ${B} | stopped at the cap in a jump: ${A} / ${B} |\n|---|---|---|---|---|---|---|---|---|---|`);
const med = v => [...v].sort((x, y) => x - y)[v.length >> 1];
for (const [g, P] of Object.entries(groups)) for (const t of [0.5, 0.3, 0.1, 0.05]) {
  cache[t] ??= new Map(lines(execFileSync(bin, [file, String(t), cap], { maxBuffer: 1 << 28 }).toString()).map(r => [r.mode + key(r), r]));
  const S = P.map(p => [cache[t].get(A + key(p[0])), cache[t].get(B + key(p[1]))]).filter(s => s[0] && s[1]), both = S.filter(s => s[0].target && s[1].target), q = both.map(s => s[1].stopped / s[0].stopped);
  const w = [...both].sort((x, y) => y[1].stopped / y[0].stopped - x[1].stopped / x[0].stopped)[0], bad = k => S.filter(s => !s[k].target && s[k].pct >= 1.25 * s[k].best && s[k].pct >= s[k].best + 0.02).length;
  console.log(`| ${g} (${S.length}) | ${t} % | ${S.filter(s => s[0].target).length} / ${S.filter(s => s[1].target).length} | ${q.length ? `${med(q).toFixed(2)}x, ${Math.exp(q.reduce((x, y) => x + Math.log(y), 0) / q.length).toFixed(2)}x` : '-'} | ${q.filter(x => x < 1).length} / ${q.filter(x => x === 1).length} / ${q.filter(x => x > 1).length} | ${q.filter(x => x > 1.1).length} | ${w ? `${key(w[0])} ${w[0].stopped} to ${w[1].stopped}` : '-'} | ${both.length ? `${med(both.map(s => s[0].stopped))} / ${med(both.map(s => s[1].stopped))}` : '-'} | ${both.length ? `${med(both.map(s => s[0].pct)).toFixed(3)} / ${med(both.map(s => s[1].pct)).toFixed(3)}` : '-'} | ${bad(0)} / ${bad(1)} |`);
}
