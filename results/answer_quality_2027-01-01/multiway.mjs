// How far the decisions of a three-player solve are off at a target, by how often the betting comes there: node multiway.mjs THETA
import { execFileSync } from 'node:child_process';

const theta = process.argv[2];
const r = {
  bb: '22-99,A2s-A9s,K7s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,54s,ATo-AJo,KTo+,QTo+,JTo',
  co: '22-QQ,A2s-AQs,K9s+,QTs+,JTs,T9s,98s,AJo-AQo,KQo',
  btn: '22-JJ,A4s-AQs,KTs+,QTs+,J9s+,T9s,98s,87s,AJo,KQo',
};
const SPOTS = {
  river_dry: { board: 'Kh7d2c5s9h' }, river_wet: { board: 'Js8s4d5c2s' }, turn_dry: { board: 'Kh7d2c5s' },
  river_icm: { board: 'QsTd6c3h2d', equity: { model: 'icm', payouts: [50, 30, 20] } },
};
const players = [['BB', r.bb], ['CO', r.co], ['BTN', r.btn]].map(([name, range]) => ({ name, range, stack: 22.5 }));
const solve = (more, target) => JSON.parse(execFileSync(theta, ['--json', 'call', 'postflop_solve_multiway', JSON.stringify({ pot: 7.5, small_blind: 0.5, big_blind: 1, ante: 0, bunching: 'none', bets: { bet: [33, 75], raise: [60] }, cap: 3, players,
  target_exploitability: target, iterations: 20000, detail_depth: 0, cache: false, ...more })], { stdio: ['ignore', 'pipe', 'ignore'], maxBuffer: 1e9 }));
const BINS = [0.001, 0.01, 0.05, 0.2, 1.01];
console.log('spot\ttarget\tgain_pct\tseconds\treached_under\tdecisions\tfreq_off_mean\tp90\tmax');
for (const [name, more] of Object.entries(SPOTS)) {
  const best = solve(more, 0.01);
  const truth = new Map(best.nodes.filter((n) => n.frequencies).map((n) => [n.path, n]));
  for (const target of [1, 0.5, 0.3, 0.2, 0.1]) {
    const now = solve(more, target);
    const rows = now.nodes.filter((n) => n.frequencies && truth.has(n.path)).map((n) => ({ reached: truth.get(n.path).reached, off: 100 * Math.max(...n.frequencies.map((f, i) => Math.abs(f - truth.get(n.path).frequencies[i]))) }));
    let low = 0;
    for (const high of BINS) {
      const off = rows.filter((x) => x.reached >= low && x.reached < high).map((x) => x.off).sort((a, b) => a - b);
      low = high;
      if (off.length) console.log([name, target, now.quality.gain.pct.toFixed(3), now.seconds.toFixed(1), high, off.length, (off.reduce((a, b) => a + b) / off.length).toFixed(1), off[Math.floor(0.9 * off.length)].toFixed(1), off.at(-1).toFixed(1)].join('\t'));
    }
  }
}
