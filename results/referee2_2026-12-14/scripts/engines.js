#!/usr/bin/env node
// theta's engine vs postflop-solver on the same flop, tree a (the referee tree): BB pot share and per-class call EV.
// postflop-solver side: runs/<sc>_a.jsonl if it has the flop, else the first referee's run (same tree, 0.5% pot).
//   node scripts/engines.js   (from results/referee2_2026-12-14)
const fs = require('fs');
const RK = 'AKQJT98765432';
const cls = (h) => { const [r1, s1, r2, s2] = h; const [a, b] = RK.indexOf(r1) <= RK.indexOf(r2) ? [r1, r2] : [r2, r1]; return a === b ? a + b : a + b + (s1 === s2 ? 's' : 'o'); };
const load = (f) => fs.existsSync(f) ? fs.readFileSync(f, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)) : [];
const per = (p) => { const s = {}, n = {}; p.hands.forEach((h, i) => { const c = cls(h); s[c] = (s[c] || 0) + p.ev[i] / 1000 - 1; n[c] = (n[c] || 0) + 1; }); return Object.fromEntries(Object.keys(s).map((c) => [c, s[c] / n[c]])); };
const share = (p) => p.w.reduce((s, w, i) => s + w * p.ev[i], 0) / p.w.reduce((s, w) => s + w, 0) / 5500;
const FOCUS = ['43o', '53o', '63o', '64o', '74o', 'J2o', 'J3o', 'J4o', 'Q2o', 'Q3o', 'Q4o', 'K2o', 'K3o', '73s', '43s'];
for (const sc of ['octopi', 'gtow']) for (const t of load(`runs/theta_${sc}_a.jsonl`)) {
  const p = load(`runs/${sc}_a.jsonl`).find((l) => l.flop === t.flop) || load(`../referee_bb_vs_co_20bb/${sc}.jsonl`).find((l) => l.flop === t.flop);
  if (!p) continue;
  const [et, ep] = [per(t.bb), per(p.bb)];
  // combo-weighted mean |diff| over BB classes the solver calls (weight > 0.01)
  const called = new Set(t.bb.hands.filter((h, i) => t.bb.w[i] > 0.01).map(cls));
  const diffs = [...called].filter((c) => ep[c] != null).map((c) => Math.abs(et[c] - ep[c]));
  console.log(`${sc} ${t.flop}: theta ${t.iters} its ${t.expl_pct_pot.toFixed(2)}% pot ${t.secs.toFixed(0)}s ${t.mem_gb.toFixed(2)} GB | postflop-solver ${p.iters} its ${p.expl_pct_pot.toFixed(2)}% | BB pot share theta ${(100 * share(t.bb)).toFixed(2)}% pf ${(100 * share(p.bb)).toFixed(2)}% | per-class call EV mean |diff| ${(diffs.reduce((s, x) => s + x, 0) / diffs.length).toFixed(3)}bb, max ${Math.max(...diffs).toFixed(3)}bb`);
  console.log('   ' + FOCUS.filter((c) => et[c] != null).map((c) => `${c} ${et[c].toFixed(2)}/${ep[c].toFixed(2)}`).join('  '));
}
