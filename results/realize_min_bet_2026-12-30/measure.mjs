// The smallest bet of one big blind in the flops that a preflop solve values by itself, against none: `node measure.mjs THETA JOBS [ROW...]` prints the
// table's rows. A row is a hand's number (from 0) and what is compared: `2:rule` none against one big blind with the same seed, `2:noise` none against none
// with another seed. One thread, so a run repeats to the bit. A decision counts where it is reached in more than 1 % of the hands in both.
import { execFile } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [, , theta, jobs, ...asked] = process.argv;
const REACHED = 0.01;
const PRIZES = [50, 30, 20];
const limps = { type: 'general', allow_sb_complete: true, allowed_flats_per_raise: [1, 1, 1, 0, 0] };
/** Name, stacks (bb), players, big blind ante (bb), tree, ICM, ends solved (enough to have the limped pot among them). The small blind's completion makes a pot of 2bb and the ante. */
const HANDS = [
  ['15bb, blind against blind, chips', 15, 2, 0, limps, false, 2],
  ['30bb, blind against blind, chips', 30, 2, 1, limps, false, 2],
  ['60bb, three players, chips', 60, 3, 0.5, limps, false, 4],
  ['100bb, blind against blind, chips', 100, 2, 0, limps, false, 2],
  ['15bb, three players, ICM', 15, 3, 0, limps, true, 2],
  ['30bb, three players, ICM', 30, 3, 0.5, limps, true, 2],
  ['60bb, three players, ICM', 60, 3, 0, limps, true, 4],
  ['30bb, three players, chips, no limp (control)', 30, 3, 1, { ...limps, allow_sb_complete: false, allowed_flats_per_raise: [0, 1, 1, 0, 0] }, false, 2],
];
const folder = mkdtempSync(join(tmpdir(), 'theta-min-bet-'));
const env = { ...process.env, THETA_TUNE: 'off', THETA_CACHE: 'off', THETA_DATA_DIR: folder, THETA_THREADS: '1' };

function call([, bb, players, ante, tree, icm, ends], none, seed) {
  const a = {
    stacks: Array(players).fill(bb), big_blind: 1, small_blind: 0.5, ante, ante_type: 'bb_blind_first', engine: 'monte_carlo', iterations: 3000000, seed, threads: 1, tree,
    postflop: { type: 'realization', flops: 1, rounds: 1, max_spots: ends, cache_dir: '', tournament: icm, ...(none ? { caps: { min_bet: 'none' } } : {}) },
    equity: icm ? { model: 'icm', payouts: PRIZES } : { model: 'chip_ev' }, full: true, detail: ['evs', 'reach'], cache: false,
  };
  return new Promise((ok, no) => {
    // The processor's seconds, not the clock's: other work beside it does not count.
    execFile('bash', ['-c', 'TIMEFORMAT=%U; time "$0" "$@"', theta, '--json', 'call', 'nash', JSON.stringify(a)], { env, maxBuffer: 2 ** 30 },
      (e, out, err) => (e ? no(new Error(err || e.message)) : ok({ ...JSON.parse(out), seconds: Number(err.trim().split('\n').at(-1)) })));
  });
}

/** Path → how often it is reached, each action's frequency, the EV of who acts. ICM: prize money over the money of one big blind (all prizes over all chips). */
function decisions(r, [, bb, players, , , icm]) {
  const unit = icm ? PRIZES.reduce((a, b) => a + b) / (bb * players) : 1;
  const reach = new Map([['[]', 1]]);
  const out = new Map();
  for (const n of r.nodes.filter((x) => x.type === 'decision')) {
    const at = reach.get(n.path);
    const inside = n.path.slice(1, -1);
    for (const a of n.actions) reach.set(`[${inside ? `${inside}, ` : ''}${a.action}]`, at * a.frequency);
    let [sum, weight] = [0, 0];
    for (let h = 0; h < n.reach.length; h += 1) {
      const ev = n.actions.reduce((s, a) => s + (a.strategy[h] ? a.strategy[h] * a.ev[h] : 0), 0);
      if (n.reach[h] > 0 && Number.isFinite(ev)) { sum += n.reach[h] * ev; weight += n.reach[h]; }
    }
    out.set(n.path, { reached: at, f: n.actions.map((a) => a.frequency), names: n.actions.map((a) => a.action), ev: sum / weight / unit });
  }
  return out;
}

function against(a, b) {
  const fs = []; const evs = []; let most = [0, ''];
  for (const [path, x] of a) {
    const y = b.get(path);
    if (!(x.reached > REACHED && y.reached > REACHED)) continue;
    x.f.forEach((f, i) => { const d = Math.abs(f - y.f[i]); fs.push(d); if (d > most[0]) most = [d, `${path} ${x.names[i]} ${(100 * f).toFixed(1)} → ${(100 * y.f[i]).toFixed(1)} %`]; });
    evs.push(Math.abs(x.ev - y.ev));
  }
  const mean = (v) => v.reduce((s, x) => s + x, 0) / v.length;
  return { n: evs.length, f: [Math.max(...fs), mean(fs)], ev: [Math.max(...evs), mean(evs)], most: most[1] };
}

const rows = (asked.length ? asked : HANDS.map((_, k) => `${k}:rule`)).map((r) => ({ k: Number(r.split(':')[0]), noise: r.endsWith(':noise'), got: [] }));
const work = rows.flatMap((r) => [0, 1].map((side) => ({ r, side, none: side === 0 || r.noise, seed: side && r.noise ? 2 : 1 })));
await Promise.all(Array.from({ length: Number(jobs) }, async () => { for (let w = work.shift(); w; w = work.shift()) w.r.got[w.side] = await call(HANDS[w.r.k], w.none, w.seed); }));
rmSync(folder, { recursive: true });

const pair = ([a, b], digits, times = 1) => `${(times * a).toFixed(digits)} / ${(times * b).toFixed(digits)}`;
for (const { k, noise, got: [a, b] } of rows) {
  const h = HANDS[k];
  const d = against(decisions(a, h), decisions(b, h));
  console.log(`| ${noise ? 'noise: ' : ''}${h[0]} | ${h[3]} | ${h[6]} | ${d.n} | ${pair(d.f, 2, 100)} | ${pair(d.ev, 4)} | ${a.seconds.toFixed(0)} / ${b.seconds.toFixed(0)} | ${d.most} |`);
}
