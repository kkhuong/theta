// Median and spread of a times.mjs file:  node summary.mjs FILE
import { readFileSync } from 'node:fs';
const rows = JSON.parse(readFileSync(process.argv[2], 'utf8')), key = r => `${r.spot}|${r.config}`, groups = {};
for (const r of rows) (groups[key(r)] ??= []).push(r);
const med = a => { const s = [...a].sort((x, y) => x - y), n = s.length; return n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2; };
console.log('| Spot | Setup | Runs | Solve, s: median (least to most) | Iterations | Per iteration, ms | Reached, % of the pot | Whole process, s | Peak memory, MB |\n|---|---|---|---|---|---|---|---|---|');
for (const [k, g] of Object.entries(groups)) { const t = g.map(r => r.solve), f = x => (x < 1 ? x.toFixed(3) : x.toFixed(2)), [s, c] = k.split('|'), it = med(g.map(r => r.iterations));
  console.log(`| ${s} | ${c} | ${g.length} | ${f(med(t))} (${f(Math.min(...t))} to ${f(Math.max(...t))}) | ${it} | ${(1000 * med(t) / it).toFixed(it && med(t) / it < 0.001 ? 3 : 1)} | ${med(g.map(r => r.exploit_pct)).toFixed(3)} | ${f(med(g.map(r => r.process)))} | ${med(g.map(r => r.peak_mb)).toFixed(0)} |`); }
