#!/usr/bin/env node
// Summarise the referee runs: for each hand class, the BB's EV of calling the CO's 2bb open (bb, against folding = 0),
// averaged over the flop set (flops weighted by how often they come, combos by how many are left on each flop).
//   node referee_report.js <dir with ranges.json, octopi.jsonl, gtow.jsonl> [--out report.json]
// Call EV = postflop EV (share of the 5.5bb pot won, net of postflop bets) - 1bb (the call). Folding = 0.
// For each solver's own ranges: calls that lose (called hands with call EV < 0) and folds that win (hands it doesn't
// call with call EV > 0; they may be raising instead, so only "fold" hands count as missed calls). Then the
// disputed hands: GTOW calls >= 20 points more (or less) than Octopi.
const fs = require('fs'), path = require('path');
const dir = process.argv[2];
const R = JSON.parse(fs.readFileSync(path.join(dir, 'ranges.json'), 'utf8'));
const order = R.octopi.order;
const RK = 'AKQJT98765432';
const cls = (h) => { // "AsKd" -> "AKo"
  const [r1, s1, r2, s2] = h;
  const [a, b] = RK.indexOf(r1) <= RK.indexOf(r2) ? [r1, r2] : [r2, r1];
  return a === b ? a + b : a + b + (s1 === s2 ? 's' : 'o');
};
const combos = (h) => (h.length === 2 ? 6 : h[2] === 's' ? 4 : 12);
const lib = JSON.parse(fs.readFileSync(R.sources.octopi, 'utf8'));
const libG = JSON.parse(fs.readFileSync(R.sources.gtow, 'utf8'));
const node = (j, line) => Object.values(j.nodes).find((x) => x.line === line);
const freqOf = (j, line) => { const n = node(j, line); return Object.fromEntries(n.actions.map((a, q) => [a.code, n.f[q].map((v) => v / 100)])); };
const BBF = { octopi: freqOf(lib, 'F-F-F-F-R2-F-F'), gtow: freqOf(libG, 'F-F-F-F-R2-F-F') };
const out = {};
for (const sc of ['octopi', 'gtow']) {
  const f = path.join(dir, sc + '.jsonl');
  if (!fs.existsSync(f)) continue;
  const lines = fs.readFileSync(f, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  const sum = {}, wt = {};
  for (const L of lines) {
    const per = {};
    L.bb.hands.forEach((h, i) => { const c = cls(h); (per[c] ||= []).push(L.bb.ev[i] / 1000 - 1); });
    for (const [c, v] of Object.entries(per)) { const w = L.flopWeight * v.length; sum[c] = (sum[c] || 0) + L.flopWeight * v.reduce((s, x) => s + x, 0); wt[c] = (wt[c] || 0) + w; }
  }
  const ev = order.map((c) => (wt[c] ? sum[c] / wt[c] : null));
  const call = R[sc].bbCall, fold = BBF[sc].F;
  const W = (pred) => order.reduce((s, c, i) => s + (pred(i) ? combos(c) : 0), 0);
  const losing = order.map((c, i) => [c, call[i], ev[i]]).filter(([, p, e]) => p > 0.05 && e < 0);
  const missed = order.map((c, i) => [c, fold[i], ev[i]]).filter(([, p, e]) => p > 0.05 && e > 0);
  const lossBB = order.reduce((s, c, i) => s + (ev[i] < 0 ? combos(c) * call[i] * -ev[i] : 0), 0) / 1326;
  const missBB = order.reduce((s, c, i) => s + (ev[i] > 0 ? combos(c) * fold[i] * ev[i] : 0), 0) / 1326;
  out[sc] = { flops: lines.length, ev, losing, missed, lossBB, missBB, maxExpl: Math.max(...lines.map((l) => l.expl_pct_pot)), secs: lines.reduce((s, l) => s + l.secs, 0) };
  console.log(`\n== ${sc}'s ranges, ${lines.length} flops (worst exploitability ${out[sc].maxExpl.toFixed(2)}% pot)`);
  console.log(`calls that lose: ${losing.length} classes, ${(100 * W((i) => call[i] > 0.05 && ev[i] < 0) / 1326).toFixed(1)}% of hands; cost ${(1000 * lossBB).toFixed(1)} mbb per BB hand dealt`);
  console.log('  ' + losing.sort((a, b) => a[2] - b[2]).slice(0, 20).map(([c, p, e]) => `${c} (calls ${(100 * p).toFixed(0)}%, ${e.toFixed(2)}bb)`).join(', '));
  console.log(`folds that would win as calls: ${missed.length} classes; worth ${(1000 * missBB).toFixed(1)} mbb per BB hand dealt`);
  console.log('  ' + missed.sort((a, b) => b[2] - a[2]).slice(0, 20).map(([c, p, e]) => `${c} (folds ${(100 * p).toFixed(0)}%, +${e.toFixed(2)}bb)`).join(', '));
}
if (out.octopi && out.gtow) {
  const d = order.map((c, i) => ({ c, o: R.octopi.bbCall[i], g: R.gtow.bbCall[i], evO: out.octopi.ev[i], evG: out.gtow.ev[i] })).filter((x) => Math.abs(x.g - x.o) >= 0.2);
  console.log(`\n== Disputed hands (call frequency differs by >= 20 points): ${d.length}`);
  console.log('hand  Octopi calls  GTOW calls  call EV in Octopi\'s world  in GTOW\'s world');
  for (const x of d.sort((a, b) => (b.g - b.o) - (a.g - a.o))) console.log(`${x.c.padEnd(5)} ${(100 * x.o).toFixed(0).padStart(8)}% ${(100 * x.g).toFixed(0).padStart(10)}% ${x.evO == null ? '   -' : x.evO.toFixed(2).padStart(18)} ${x.evG == null ? '   -' : x.evG.toFixed(2).padStart(15)}`);
  const gMore = d.filter((x) => x.g > x.o), right = gMore.filter((x) => x.evG > 0 && x.evO > 0).length, wrong = gMore.filter((x) => x.evG < 0 && x.evO < 0).length;
  console.log(`\nHands GTOW calls more: ${gMore.length}; profitable calls in both worlds ${right}, losing in both ${wrong}, mixed ${gMore.length - right - wrong}`);
}
const oi = process.argv.indexOf('--out');
if (oi > 0) fs.writeFileSync(process.argv[oi + 1], JSON.stringify(out));
