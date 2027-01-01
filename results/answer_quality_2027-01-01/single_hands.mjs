// Single hands of sampled solves against better ones: node single_hands.mjs ROWS (of `mc_accuracy -- hands SPOT DEALS`, several spots one after another)
import fs from 'node:fs';

const rows = fs.readFileSync(process.argv[2], 'utf8').trim().split('\n').map((l) => {
  const r = l.split('\t');
  return { spot: r[0], deals: +r[1], gain: +r[2], line: r[3], range: +r[4], moved: +r[5], own: +r[7], reach: +r[8], gap: +r[11], off: +r[13], costs: +r[14] };
}).filter((r) => r.own > 0);
const quantile = (list, q) => list.sort((a, b) => a - b)[Math.min(list.length - 1, Math.floor(q * list.length))];
const ofOneDeal = (list) => list.map((r) => r.off * Math.sqrt(r.own));

console.log('# how far the gap between a hand\'s two best EVs is off, % of the pot, times the root of its own deals: median / 95 of 100');
const BINS = [100, 300, 1000, 3000, 10000, 30000, Infinity];
console.log(['spot', ...BINS.map((b) => `own_deals_to_${b}`)].join('\t'));
for (const spot of new Set(rows.map((r) => r.spot))) {
  console.log([spot, ...BINS.map((high, i) => {
    const list = ofOneDeal(rows.filter((r) => r.spot === spot && r.own <= high && r.own > (BINS[i - 1] ?? 0)));
    return list.length > 30 ? `${quantile(list, 0.5).toFixed(0)}/${quantile(list, 0.95).toFixed(0)}` : '-';
  })].join('\t'));
}

const decisions = new Map();
for (const r of rows) {
  const key = [r.spot, r.deals, r.line].join('|');
  if (!decisions.has(key)) decisions.set(key, []);
  decisions.get(key).push(r);
}
console.log('\n# decisions: how often the range takes an action, points off');
console.log('solve\tdecisions\tmean\tp95\tmax');
const zone = ([r]) => (r.gain <= 0.5 && r.moved <= 3 ? 'good' : r.gain <= 2 && r.moved <= 10 ? 'rough' : 'not_converged');
for (const z of ['good', 'rough', 'not_converged']) {
  const off = [...decisions.values()].filter((d) => zone(d) === z).map((d) => d[0].range);
  console.log([z, off.length, (off.reduce((a, b) => a + b) / off.length).toFixed(1), quantile(off, 0.95).toFixed(1), off.at(-1).toFixed(1)].join('\t'));
}
console.log('\n# hands whose two best actions are further apart than the band: the better one is the worse one in truth, % of them');
console.log('solve\tband\thands_beyond_pct\twrong_pct\twrong_by_over_1_pct_of_the_pot');
for (const z of ['good', 'rough']) {
  for (const [name, times] of [['3 x the gain', 0], ['and the noise of its own deals', 1]]) {
    let [all, beyond, wrong, badly] = [0, 0, 0, 0];
    for (const d of decisions.values()) {
      if (zone(d) !== z) continue;
      const one = quantile(ofOneDeal(d), 0.95);
      for (const r of d) {
        all += r.reach;
        if (!(r.gap > Math.max(3 * r.gain, (times * one) / Math.sqrt(r.own)))) continue;
        beyond += r.reach;
        if (r.costs > 0) wrong += r.reach;
        if (r.costs > 1) badly += r.reach;
      }
    }
    console.log([z, name, ...[beyond / all, wrong / beyond, badly / beyond].map((x) => (100 * x).toFixed(2))].join('\t'));
  }
}
