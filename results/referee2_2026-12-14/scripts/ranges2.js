#!/usr/bin/env node
// Ranges for referee2: the referee's ranges (results/referee_bb_vs_co_20bb/ranges.json), with the BB's floor hands
// (weight 0.002, there only so the solver reports what calling would make) trimmed to save memory: a hand the
// solver does not call keeps its floor weight only if it is mostly folded (>= 50%) and its 44-flop referee call EV
// was above -0.8bb (near the margin). Hands mostly raised (premiums, pairs) are dropped: their call EV is not the
// question here. The CO's range is unchanged.
//   node ranges2.js <out.json>
const fs = require('fs'), path = require('path');
const D = path.join(__dirname, '..', '..', 'referee_bb_vs_co_20bb');
const R = JSON.parse(fs.readFileSync(path.join(D, 'ranges.json'), 'utf8'));
const rep = JSON.parse(fs.readFileSync(path.join(D, 'report.json'), 'utf8'));
const combos = (h) => (h.length === 2 ? 6 : h[2] === 's' ? 4 : 12);
const out = { floor: R.floor, note: 'referee ranges; BB floor hands trimmed (see scripts/ranges2.js)', sources: R.sources };
for (const k of ['octopi', 'gtow']) {
  const lib = JSON.parse(fs.readFileSync(R.sources[k], 'utf8'));
  const n = Object.values(lib.nodes).find((x) => x.line === 'F-F-F-F-R2-F-F');
  const F = n.f[n.actions.findIndex((a) => a.code === 'F')].map((v) => v / 100);
  const { order, bbCall } = R[k];
  const keep = order.map((h, i) => bbCall[i] > 0.0005 ? bbCall[i] : (F[i] >= 0.5 && rep[k].ev[i] > -0.8 ? R.floor : 0));
  const str = order.map((h, i) => [h, keep[i]]).filter(([, v]) => v > 0).map(([h, v]) => v >= 0.9995 ? h : `${h}:${v.toFixed(3)}`).join(',');
  out[k] = { ...R[k], bb: str, bbCombos: order.reduce((s, h, i) => s + (keep[i] > 0 ? combos(h) : 0), 0),
    floorKept: order.filter((h, i) => keep[i] === R.floor) };
  console.log(k, 'BB combos in range', out[k].bbCombos, 'floor kept', out[k].floorKept.join(' '));
}
fs.writeFileSync(process.argv[2], JSON.stringify(out));
