// pass.mjs THETA TABLE DEALS [THREADS] (S: a folder for its files): two seeds, each solved plain and solved with the pass; do the seeds agree better, do common spots stay
import fs from 'node:fs'; import { spawnSync } from 'node:child_process';
const [T, table, deals, threads = '4'] = process.argv.slice(2);
const sat = { stacks: [4550, 1000, 1250, 367, 927, 163, 1255, 740], small_blind: 50, big_blind: 100, ante: 12.5, ante_type: 'regular', equity: { model: 'icm', payouts: [250, 250, 250, 250] } };
const raises = { type: 'simple', preflop_sizes: ['2.2bb', '2.5x', 'all-in'], allowed_flats_per_raise: [1, 1, 0, 0] };
const TABLES = {
  sat: { ...sat, tree: { type: 'push_fold' } }, satr: { ...sat, tree: raises },
  chip: { stacks: [1000, 1500, 800, 1200, 2000, 600, 1400, 1000], small_blind: 50, big_blind: 100, ante: 100, ante_type: 'bb_blind_first', equity: { model: 'chip_ev' }, tree: { type: 'push_fold' } },
  chipr: { stacks: [2500, 2000, 1800, 3000, 2200, 2500], small_blind: 50, big_blind: 100, ante: 100, ante_type: 'bb_blind_first', equity: { model: 'chip_ev' }, tree: raises },
  pko: { stacks: [1000, 1500, 800, 1200, 2000, 600, 1400, 1000], small_blind: 50, big_blind: 100, ante: 12.5, ante_type: 'regular', equity: { model: 'icm', payouts: [400, 300, 200, 100] , bounty: JSON.parse(process.env.BOUNTY || '{"type":"progressive","bounties":[50,50,50,50,50,50,50,50]}') }, tree: { type: 'push_fold' } },
};
const call = (args) => { const f = `${process.env.S}/meas-${table}-${process.pid}.json`; fs.writeFileSync(f, JSON.stringify(args)); const t = Date.now(); const q = spawnSync(T, ['--json', 'call', 'nash', `@${f}`], { encoding: 'utf8', maxBuffer: 2 ** 31 - 1 }); let r; try { r = JSON.parse(q.stdout); } catch { throw new Error(q.stderr.slice(-400) + q.stdout.slice(0, 300)); } if (r.error) throw new Error(JSON.stringify(r.error).slice(0, 600)); r.sec = (Date.now() - t) / 1000; return r; };
const combos = (i) => { const r = i % 13, q = (i - r) / 13; return r === q ? 6 : q > r ? 4 : 12; };
const pre = (a) => new Map(a.nodes.filter((n) => n.type === 'decision' && !n.street).map((n) => [n.path, n]));
// per hand: the largest difference of an action, hands weighted by combos, hands without a strategy in either left out (share said)
const apart = (A, B, keep) => { let s = 0, w = 0, out = 0, all = 0, f = 0, n = 0; for (const [p, x] of A) { const y = B.get(p); if (!keep(x, y)) continue; n++; f += Math.max(...x.actions.map((a, i) => Math.abs((a.frequency ?? 0) - (y.actions[i].frequency ?? 0)))); for (let h = 0; h < 169; h++) { const c = combos(h); all += c; if (x.actions[0].strategy[h] == null || y.actions[0].strategy[h] == null) { out += c; continue; } s += c * Math.max(...x.actions.map((a, i) => Math.abs(a.strategy[h] - y.actions[i].strategy[h]))); w += c; } } return { spots: n, hand_points: +(100 * s / w).toFixed(2), freq_points: +(100 * f / n).toFixed(2), unsolved_pct: +(100 * out / all).toFixed(1) }; };
const base = { ...TABLES[table], engine: 'monte_carlo', iterations: +deals, threads: +threads, cache: false, device: 'cpu', full: true };
const det = threads === '1';
const R = {}; for (const seed of [1, 2]) { R[seed] = call({ ...base, seed }); R[`p${seed}`] = call({ ...base, seed, rare_spots: 'all' }); }
const [a, b, pa, pb] = ['1', '2', 'p1', 'p2'].map((k) => pre(R[k])); const marked = (x, y) => x.mark === 'not_solved_yet' && y.mark === 'not_solved_yet', common = (x, y) => !x.mark && !y.mark;
const m0 = [...a.values()].filter((n) => marked(n, b.get(n.path))).map((n) => n.path), M = new Set(m0), same = (x) => M.has(x.path);
console.log(JSON.stringify({ table, deals: +deals, decisions: a.size, marked: [...a.values()].filter((n) => n.mark).length, unsolved: [...a.values()].filter((n) => n.mark === 'not_solved_yet').length, after: [...pa.values()].filter((n) => n.mark === 'not_solved_yet').length }));
console.log('solve s', R[1].sec, R[2].sec, 'with pass s', R.p1.sec, R.p2.sec); for (const k of ['p1', 'p2']) { const r = R[k].rare_spots; console.log(k, 'finished', r.finished, 'refused', r.refused.length, 'left', r.left, r.refused.slice(0, 2).map((x) => x.path + ' ' + x.seat + ': ' + x.why.slice(0, 220)).join(' | ')); }
console.log('marked, seeds apart: plain', JSON.stringify(apart(a, b, same)), 'pass', JSON.stringify(apart(pa, pb, same)));
console.log('common, seeds apart: plain', JSON.stringify(apart(a, b, common)), 'pass', JSON.stringify(apart(pa, pb, common)));
if (det) { let moved = 0, n = 0; for (const [p, x] of a) if (!x.mark) { n++; if (JSON.stringify(x) !== JSON.stringify(pa.get(p))) moved++; } console.log('one thread: common decisions', n, 'that the pass moved', moved, 'players same', JSON.stringify(R[1].players) === JSON.stringify(R.p1.players)); }
