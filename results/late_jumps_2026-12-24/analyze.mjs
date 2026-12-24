// Jumps in the traces of late_jumps (README, "Definitions"). node analyze.mjs FILE.jsonl ... [--by mode,street,stack,board,extra] [--list N] [--current]
import { readFileSync } from 'node:fs';
export const FROM = 20;
/** The jumps of a trace [[iteration, pct], ...]: {jumps:[{at,best,peak,factor,peakAt,end,large}], inside, points}. */
export function jumps(c) {
  const out = []; let best = Infinity, now = null, inside = 0, points = 0;
  for (const [i, e] of c) {
    if (i < FROM) { best = Math.min(best, e); continue; }
    points++;
    if (now) {
      if (e > now.peak) { now.peak = e; now.peakAt = i; }
      if (e <= 1.05 * now.best) { now.end = i; now = null; } else inside++;
    } else if (e >= 1.25 * best && e >= best + 0.02) {
      now = { at: i, best, peak: e, peakAt: i, end: null }; out.push(now); inside++;
    }
    best = Math.min(best, e);
  }
  for (const j of out) { j.factor = j.peak / j.best; j.large = j.factor >= 2 && j.peak >= j.best + 0.05; }
  return { jumps: out, inside, points };
}
export const first = (c, t) => c.find(([i, e]) => e <= t)?.[0] ?? null;
export const texture = b => { const f = b.slice(0, 6); const s = new Set([f[1], f[3], f[5]]).size, r = new Set([f[0], f[2], f[4]]).size;
  return (r < 3 ? 'paired' : ['', 'monotone', 'two-tone', 'rainbow'][s]) + ('AKQJ'.includes(f[0]) ? ' high' : 'T9'.includes(f[0]) ? ' middle' : ' low'); };
const median = v => { v = [...v].sort((a, b) => a - b); return v.length ? v[v.length >> 1] : NaN; };
if (import.meta.url === `file://${process.argv[1]}`) {
  const a = process.argv.slice(2), files = [], o = { by: 'kind,street,mode,extra', list: 0 };
  while (a.length) { const x = a.shift(); if (x === '--by') o.by = a.shift(); else if (x === '--list') o.list = +a.shift(); else if (x === '--current') o.current = 1; else files.push(x); }
  const rows = files.flatMap(f => readFileSync(f, 'utf8').trim().split('\n').filter(Boolean).map(JSON.parse)).map(r => {
    const c = o.current ? r.current : r.checks;
    return { ...r, c, stack: r.behind, street: ['flop', 'turn', 'river'][r.board.length / 2 - 3], texture: texture(r.board), ...jumps(c) };
  }).filter(r => r.c.length);
  const groups = new Map();
  for (const r of rows) { const k = o.by.split(',').map(x => r[x]).join(' | '); groups.set(k, [...(groups.get(k) ?? []), r]); }
  console.log(`| ${o.by.replaceAll(',', ' | ')} | solves | with a jump | with a large one | stops in a jump | worst factor | worst peak % | jumps from below 0.5 % | end, median % |`);
  console.log('|' + '---|'.repeat(o.by.split(',').length + 8));
  for (const [k, g] of groups) {
    const j = g.flatMap(r => r.jumps), n = f => g.filter(f).length;
    console.log(`| ${k} | ${g.length} | ${n(r => r.jumps.length)} | ${n(r => r.jumps.some(x => x.large))} | ${(100 * g.reduce((s, r) => s + r.inside, 0) / g.reduce((s, r) => s + r.points, 0)).toFixed(1)} % | ${j.length ? Math.max(...j.map(x => x.factor)).toFixed(1) + 'x' : '-'} | ${j.length ? Math.max(...j.map(x => x.peak)).toFixed(2) : '-'} | ${n(r => r.jumps.some(x => x.best < 0.5))} | ${median(g.map(r => r.c.at(-1)[1])).toFixed(3)} |`);
  }
  rows.flatMap(r => r.jumps.map(j => ({ r, j }))).sort((x, y) => y.j.factor - x.j.factor).slice(0, o.list)
    .forEach(({ r, j }) => console.log(`${r.kind} ${r.board} ${r.behind}bb ${r.mode} ${r.extra}: ${j.best.toFixed(3)} -> ${j.peak.toFixed(3)} % (${j.factor.toFixed(1)}x), starts ${j.at}, peak ${j.peakAt}, back ${j.end}`));
}
