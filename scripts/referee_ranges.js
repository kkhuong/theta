#!/usr/bin/env node
// Ranges for the referee test, from poker-coach's kk/1 files (same tree, ante and stacks on both sides):
// the CO's open (line F-F-F-F, action R2) and the BB's call vs it (F-F-F-F-R2-F-F, action C).
// The BB range also carries every other hand at weight FLOOR, so the solver reports what calling would make
// with hands the solver folds or raises (a tiny weight does not move the opponent's strategy).
//   node referee_ranges.js <out.json>
const fs = require('fs'), path = require('path');
const C = path.join(__dirname, '..', '..', 'poker-coach', 'reports', 'charts');
const FILES = { octopi: path.join(C, 'octopi', 'octopi_cev_8max_20bb.json'), gtow: path.join(C, 'gtow', 'gtow_octopitree_8max_20bb_2026-12-13.json') };
const FLOOR = 0.002;
const out = { floor: FLOOR, note: 'weights 0-1 per hand class; bb = call frequency, floored at FLOOR', sources: FILES };
for (const [k, f] of Object.entries(FILES)) {
  const j = JSON.parse(fs.readFileSync(f, 'utf8')), order = j.meta.order;
  const freq = (line, code) => { const n = Object.values(j.nodes).find((x) => x.line === line); const q = n.actions.findIndex((a) => a.code === code); if (q < 0) throw new Error(k + ' ' + line + ' ' + code); return n.f[q].map((v) => v / 100); };
  const co = freq('F-F-F-F', 'R2'), bb = freq('F-F-F-F-R2-F-F', 'C');
  const str = (w, floor) => order.map((h, i) => [h, Math.max(w[i], floor)]).filter(([, v]) => v > 0).map(([h, v]) => v >= 0.9995 ? h : `${h}:${v.toFixed(3)}`).join(',');
  const combos = (h) => (h.length === 2 ? 6 : h[2] === 's' ? 4 : 12);
  out[k] = { co: str(co, 0), bb: str(bb, FLOOR), coFreq: co, bbCall: bb, order,
    coPct: +(100 * order.reduce((s, h, i) => s + combos(h) * co[i], 0) / 1326).toFixed(2),
    bbCallPct: +(100 * order.reduce((s, h, i) => s + combos(h) * bb[i], 0) / 1326).toFixed(2) };
}
fs.writeFileSync(process.argv[2], JSON.stringify(out));
console.log('octopi CO open', out.octopi.coPct, 'BB call', out.octopi.bbCallPct, '| gtow CO open', out.gtow.coPct, 'BB call', out.gtow.bbCallPct);
