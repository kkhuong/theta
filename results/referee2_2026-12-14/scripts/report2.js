#!/usr/bin/env node
// Summarise referee2: per range set and tree, over the solved flops (flop weights from flops44.json, renormalised
// over the flops present in EVERY tree of that range set, so trees are compared on the same flops):
// BB realization (pot share / (equity x pot)), BB pot share, per-class call EV (bb) = pot share - 1bb, the losing
// called classes, cost per BB hand dealt, and the bottom-offsuit table across trees. Also the original 44-flop
// referee value and the same 12 flops from the original referee run (tree a at 0.5%, for the subset bias).
//   node scripts/report2.js [--subset] [--json out.json]   (from results/referee2_2026-12-14)
const fs = require('fs'), path = require('path');
const R = JSON.parse(fs.readFileSync('ranges2.json', 'utf8'));
const OLD = '../referee_bb_vs_co_20bb';
const rep44 = JSON.parse(fs.readFileSync(path.join(OLD, 'report.json'), 'utf8'));
const RK = 'AKQJT98765432';
const cls = (h) => { const [r1, s1, r2, s2] = h; const [a, b] = RK.indexOf(r1) <= RK.indexOf(r2) ? [r1, r2] : [r2, r1]; return a === b ? a + b : a + b + (s1 === s2 ? 's' : 'o'); };
const combos = (h) => (h.length === 2 ? 6 : h[2] === 's' ? 4 : 12);
const load = (f) => fs.existsSync(f) ? fs.readFileSync(f, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)) : [];
const FOCUS = ['43o', '42o', '32o', '52o', '53o', '63o', '64o', '74o', '84o', 'J2o', 'J3o', 'J4o', 'Q2o', 'Q3o', 'Q4o', 'K2o', 'K3o', 'T3o', 'T4o', 'T5o', '95o', '94o', '73s', '43s', '42s', '83s'];
const out = {};
function summarise(lines, order, call, flopSet) {
  const L = lines.filter((l) => flopSet.has(l.flop));
  const sum = {}, wt = {};
  let share = 0, eqp = 0, W = 0, coShare = 0, coEq = 0;
  for (const l of L) {
    const per = {};
    l.bb.hands.forEach((h, i) => { const c = cls(h); (per[c] ||= []).push(l.bb.ev[i] / 1000 - 1); });
    for (const [c, v] of Object.entries(per)) { sum[c] = (sum[c] || 0) + l.flopWeight * v.reduce((s, x) => s + x, 0); wt[c] = (wt[c] || 0) + l.flopWeight * v.length; }
    const avg = (p, k) => p.w.reduce((s, w, i) => s + w * p[k][i], 0) / p.w.reduce((s, w) => s + w, 0);
    share += l.flopWeight * avg(l.bb, 'ev') / 5500; W += l.flopWeight;
    if (l.bb.equity) { eqp += l.flopWeight * avg(l.bb, 'equity'); coEq += l.flopWeight * avg(l.co, 'equity'); }
    coShare += l.flopWeight * avg(l.co, 'ev') / 5500;
  }
  const ev = order.map((c) => (wt[c] ? sum[c] / wt[c] : null));
  const losing = order.map((c, i) => [c, call[i], ev[i]]).filter(([, p, e]) => p > 0.05 && e != null && e < 0).sort((a, b) => a[2] - b[2]);
  const lossBB = order.reduce((s, c, i) => s + (ev[i] != null && ev[i] < 0 ? combos(c) * call[i] * -ev[i] : 0), 0) / 1326;
  const lossPct = 100 * order.reduce((s, c, i) => s + (call[i] > 0.05 && ev[i] != null && ev[i] < 0 ? combos(c) * call[i] : 0), 0) / 1326;
  return { flops: L.length, bbShare: share / W, bbEq: eqp / W, R: share / eqp, Rco: coShare / coEq, ev, losing, lossBB, lossPct,
    maxExpl: Math.max(...L.map((l) => l.expl_pct_pot)), secs: L.reduce((s, l) => s + l.secs, 0) };
}
for (const sc of ['octopi', 'gtow']) {
  const { order, bbCall: call } = R[sc];
  const runs = Object.fromEntries(['a', 'b', 'c'].map((t) => [t, load(`runs/${sc}_${t}.jsonl`)]));
  const old = load(path.join(OLD, sc + '.jsonl'));
  // trees with fewer flops than the most complete one are left out of the comparison (reported as partial)
  // --subset: compare every tree that has any flops on the flops ALL of them have (e.g. a partial tree b)
  if (process.argv.includes('--subset')) { const ss = Object.values(runs).filter((x) => x.length).map((x) => new Set(x.map((l) => l.flop))); const cm = [...ss[0]].filter((f) => ss.every((q) => q.has(f))); for (const t of Object.keys(runs)) runs[t] = runs[t].filter((l) => cm.includes(l.flop)); }
  const most = Math.max(...Object.values(runs).map((x) => new Set(x.map((l) => l.flop)).size));
  const sets = Object.values(runs).filter((x) => x.length && new Set(x.map((l) => l.flop)).size === most).map((x) => new Set(x.map((l) => l.flop)));
  if (!sets.length) continue;
  const common = new Set([...sets[0]].filter((f) => sets.every((s) => s.has(f))));
  out[sc] = { flops: [...common], trees: {} };
  out[sc].trees.old12 = summarise(old, order, call, common);
  for (const t of ['a', 'b', 'c']) if (runs[t].length && [...common].every((f) => runs[t].some((l) => l.flop === f))) out[sc].trees[t] = summarise(runs[t], order, call, common);
  const T = out[sc].trees;
  console.log(`\n== ${sc}'s ranges: ${common.size} flops (${[...common].join(' ')}); old12 = the first referee's tree-a runs (0.5% pot) on these flops`);
  console.log('tree     flops  BB R    CO R    BB pot share  worst expl  losing calls (% hands)  cost mbb/hand  solve s');
  for (const [t, s] of Object.entries(T)) console.log(`${t.padEnd(8)} ${String(s.flops).padStart(5)}  ${s.R.toFixed(3)}  ${s.Rco.toFixed(3)}  ${(100 * s.bbShare).toFixed(2).padStart(8)}%  ${s.maxExpl.toFixed(2).padStart(8)}%  ${String(s.losing.length).padStart(5)} (${s.lossPct.toFixed(1)}%)  ${(1000 * s.lossBB).toFixed(1).padStart(12)}  ${s.secs.toFixed(0).padStart(7)}`);
  for (const [t, s] of Object.entries(T)) console.log(`  ${t}: ` + s.losing.slice(0, 24).map(([c, p, e]) => `${c} ${e.toFixed(2)}`).join(', '));
  // est44 (per tree): the 44-flop referee value moved by this tree's change on the 12 flops (tree - old12), i.e. the
  // richer tree's effect carried onto the full flop sample.
  for (const [t, s] of Object.entries(T)) if (t !== 'old12') {
    s.est44 = order.map((c, i) => rep44[sc].ev[i] == null || s.ev[i] == null || T.old12.ev[i] == null ? null : rep44[sc].ev[i] + s.ev[i] - T.old12.ev[i]);
    const l = order.map((c, i) => [c, call[i], s.est44[i]]).filter(([, p, e]) => p > 0.05 && e != null && e < 0).sort((a, b) => a[2] - b[2]);
    const cost = order.reduce((z, c, i) => z + (s.est44[i] != null && s.est44[i] < 0 ? combos(c) * call[i] * -s.est44[i] : 0), 0) / 1326;
    const pct = 100 * l.reduce((z, [c, p]) => z + combos(c) * p, 0) / 1326;
    s.est44Losing = l; s.est44Cost = cost;
    console.log(`  est44 ${t}: ${l.length} losing called classes (${pct.toFixed(1)}% of hands), ${(1000 * cost).toFixed(1)} mbb per BB hand dealt: ` + l.map(([c, p, e]) => `${c} ${e.toFixed(2)}`).join(', '));
  }
  console.log('\nclass  call%  44-flop ref  ' + Object.keys(T).map((t) => t.padStart(7)).join(' ') + '  ' + Object.keys(T).filter((t) => t !== 'old12').map((t) => ('est44 ' + t).padStart(8)).join(' '));
  for (const c of FOCUS) { const i = order.indexOf(c); console.log(`${c.padEnd(5)} ${(100 * call[i]).toFixed(0).padStart(5)}  ${rep44[sc].ev[i] == null ? '' : rep44[sc].ev[i].toFixed(2).padStart(11)}  ` + Object.values(T).map((s) => s.ev[i] == null ? '      -' : s.ev[i].toFixed(2).padStart(7)).join(' ') + '  ' + Object.values(T).filter((s) => s.est44).map((s) => s.est44[i] == null ? '       -' : s.est44[i].toFixed(2).padStart(8)).join(' ')); }
}
const j = process.argv.indexOf('--json'); if (j > 0) fs.writeFileSync(process.argv[j + 1], JSON.stringify(out));
