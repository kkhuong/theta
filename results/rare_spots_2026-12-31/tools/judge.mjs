// judge.mjs THETA TABLE SEED DEALS [ROUNDS=1000] [WHAT=pass]: a Monte Carlo solve against the exact engine (3 players).
// The common decisions of the plain solve are locked in the enumerated engine, and everything below them is solved exactly (X): the truth
// for the ranges this solve hands down. Loss of a decision: with EVERY decision locked at what the answer plays, what its hands give up against
// their best action, per hand that gets there, in the answer's unit (ChipEV: chips). It counts one decision at a time. WHAT=plain: no pass.
import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import { spawn } from 'node:child_process';
const [theta, table, seed, deals, rounds = '1000', what = 'pass'] = process.argv.slice(2);
const tree = { type: 'simple', preflop_sizes: ['2.2bb', '2.5x', 'all-in'], allowed_flats_per_raise: [1, 1, 0, 0] };
const base = { small_blind: 50, big_blind: 100, ante: 12.5, ante_type: 'regular', cache: false, device: 'cpu', full: true, tree };
const TABLES = {
  chip: { ...base, stacks: [2500, 2000, 1800], equity: { model: 'chip_ev' } },
  icm: { ...base, stacks: [2500, 1200, 1800], equity: { model: 'icm', payouts: [500, 300] } },
  pko: { ...base, stacks: [2500, 1200, 1800], equity: { model: 'icm', payouts: [500, 300, 200], bounty: { type: 'progressive', bounties: [50, 50, 50] } } },
  sat: { ...base, stacks: [2500, 1200, 900], equity: { model: 'icm', payouts: [250, 250] } },
};
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'judge-')); let files = 0;
const nash = (args) => new Promise((ok, no) => {
  const f = path.join(dir, `${files++}.json`); fs.writeFileSync(f, JSON.stringify({ ...TABLES[table], ...args }));
  const p = spawn(theta, ['--json', 'call', 'nash', `@${f}`]); const out = [], err = [];
  p.stdout.on('data', (d) => out.push(d)); p.stderr.on('data', (d) => err.push(d));
  p.on('close', () => { try { const r = JSON.parse(Buffer.concat(out)); if (r.error) throw r.error; ok(r); } catch (e) { no(new Error(`${e} ${Buffer.concat(err)}`.slice(0, 900))); } });
});
const R = '23456789TJQKA', N = [...Array(169).keys()], hi = (i) => Math.floor(i / 13), lo = (i) => i % 13;
const name = (i) => (hi(i) === lo(i) ? R[hi(i)] + R[hi(i)] : hi(i) > lo(i) ? `${R[hi(i)]}${R[lo(i)]}s` : `${R[lo(i)]}${R[hi(i)]}o`);
const combos = (i) => (hi(i) === lo(i) ? 6 : hi(i) > lo(i) ? 4 : 12);
const decisions = (a) => new Map(a.nodes.filter((n) => n.type === 'decision').map((n) => [n.path, n]));
const played = (n) => n.actions.map((a) => a.strategy.map((x) => x ?? 1 / n.actions.length));
const range = (s) => N.filter((i) => s[i] > 0).map((i) => (s[i] >= 1 ? name(i) : `${name(i)}:${s[i].toFixed(15)}`)).join(',') || 'AA:0';
const exact = (D, paths, iterations) => nash({ engine: 'enumerated', bunching: 'none', detail: ['evs', 'reach'], iterations,
  locks: paths.flatMap((p) => played(D.get(p)).map((s, action) => ({ node: p.slice(1, -1), action, range: range(s) }))) });
const sampled = (more) => nash({ engine: 'monte_carlo', iterations: +deals, seed: +seed, threads: 1, detail: ['reach', 'evs'], ...more });
const loss = (strategy, e) => { let all = 0, sum = 0; for (const i of N) { const w = combos(i) * e.reach[i], v = e.actions.map((a) => a.ev[i] ?? 0); all += w; sum += w * (Math.max(...v) - v.reduce((t, x, a) => t + x * strategy[a][i], 0)); } return all > 0 ? sum / all : NaN; };
const off = (strategy, truth, reach) => { let all = 0; const d = strategy.map(() => 0); for (const i of N) { const w = combos(i) * reach[i]; all += w; strategy.forEach((s, a) => { d[a] += w * (s[i] - truth[a][i]); }); } return 100 * Math.max(...d.map(Math.abs)) / all; };
// What the sampled solve itself says a decision still gains: its own action values against its own play.
const own = (n) => { let all = 0, sum = 0; for (const i of N) { const v = n.actions.map((a) => a.ev?.[i]); if (v.some((x) => x == null)) continue; const w = combos(i) * (n.reach?.[i] ?? 1); all += w; sum += w * (Math.max(...v) - v.reduce((t, x, a) => t + x * (n.actions[a].strategy[i] ?? 0), 0)); } return all > 0 ? sum / all : NaN; };
const [P, Q] = (await Promise.all([sampled({}), what === 'pass' ? sampled({ rare_spots: 'all' }) : null])).map((a) => a && decisions(a));
const paths = [...P.keys()], common = paths.filter((p) => !P.get(p).mark);
const [X, EP, EQ] = (await Promise.all([exact(P, common, +rounds), exact(P, paths, 1), Q && exact(Q, paths, 1)])).map((a) => a && decisions(a));
for (const p of paths) {
  const n = P.get(p), e = EP.get(p), free = !common.includes(p), truth = free ? played(X.get(p)) : null, r = (x) => (x == null ? null : +x.toFixed(3));
  const row = { table, seed: +seed, deals: +deals, path: p, mark: n.mark ?? 'common', visits: n.visits, reached: n.reached, loss: r(loss(played(n), e)), own: r(own(n)) };
  if (free) Object.assign(row, { off: r(off(played(n), truth, e.reach)), exact_loss: r(loss(truth, X.get(p))) });
  if (Q) { const m = Q.get(p), q = played(m), f = EQ.get(p); row.pass = { mark: m.mark ?? 'common', visits: m.visits, loss: r(loss(q, f)), own: r(own(m)), ...(free ? { off: r(off(q, truth, f.reach)) } : {}) }; }
  console.log(JSON.stringify(row));
}
fs.rmSync(dir, { recursive: true });
