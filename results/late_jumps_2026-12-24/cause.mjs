// The on/off experiment (jump_cause, cause_jobs.txt): after the change at iteration T, the largest rise of the average and of the
// current strategy over their value at T.   node cause.mjs cause.jsonl
import { readFileSync } from 'node:fs';
import { texture } from './analyze.mjs';
const m = {};
for (const r of readFileSync(process.argv[2], 'utf8').trim().split('\n').map(JSON.parse)) (m[r.board + ' ' + r.behind] ??= []).push(r);
console.log('| spot | T | average at T | unchanged: peak | regrets x4 | regrets x0.25 | no discount from T | current strategy, peak: unchanged | x4 | x0.25 | no discount |\n|' + '---|'.repeat(11));
const rise = { base: [], 4: [], 0.25: [], nodisc: [] };
for (const [k, v] of Object.entries(m)) {
  const T = +v.find(r => r.experiment.startsWith('scale')).experiment.split(':')[1], row = { };
  for (const r of v) { const [n, , f] = r.experiment.split(':'), key = n === 'scale' ? f : n, base = r.checks.findLast(c => c[0] <= T), a = r.checks.filter(c => c[0] > T);
    // Worst against the best since T (the average) and the peak of the current strategy.
    let best = base[1], w = 1, pk = base[1]; for (const c of a) { if (c[1] / best > w) { w = c[1] / best; pk = c[1]; } best = Math.min(best, c[1]); }
    row[key] = { at: base[1], w, pk, cur: Math.max(...a.map(c => c[2])) }; rise[key]?.push(w); }
  const s = x => x ? (x.w >= 1.25 ? `${x.pk.toFixed(3)} (${x.w.toFixed(1)}x)` : 'no jump') : '-', c = x => x ? x.cur.toFixed(2) : '-';
  console.log(`| ${k}bb, ${texture(k.split(' ')[0])} | ${T} | ${row.base?.at.toFixed(3)} | ${s(row.base)} | ${s(row[4])} | ${s(row[0.25])} | ${s(row.nodisc)} | ${c(row.base)} | ${c(row[4])} | ${c(row[0.25])} | ${c(row.nodisc)} |`);
}
console.log(Object.entries(rise).map(([k, v]) => `${k}: ${v.filter(x => x >= 1.25).length} of ${v.length} jump`).join('; '));
