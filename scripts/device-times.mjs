#!/usr/bin/env node
// Times what Theta solves, and each feature against the same solve without it, on the CPU and the GPU: the numbers of docs/DEVICES.md
// and the README's two tables (results/device_choice_2026-12-25). One theta-website process answers every call, so the kernels are
// built once; each cell has a warm-up, then REPS runs, the devices in turn. Every run starts from nothing: a handle of its own, closed
// after it, and no head start (docs/USAGE.md "Edited spots start from the last answer": the CPU has one, the GPU not). A cell whose
// devices' iterations differ by more than a check step is marked `uneven`: its times are of different work, no ratio. Nothing is read from or written to the user's tuning file
// or solve cache. Runs anywhere node and theta-website do.
//
//   node scripts/device-times.mjs THETA_WEBSITE OUT.jsonl [--only REGEX] [--street LIST] [--minutes N] [--reps N] [--hrc] [--tiny]
//
// Rivers run first, then turns, preflop and flops (the longest). --street river,turn: those only. --only: cells whose name matches. --minutes: no new cell after N minutes (default 120); a second run with the same OUT goes on
// where it stopped. --hrc: HRC mode's cells instead. --tiny: a few iterations each, to check this script; its times mean nothing.
// Spots: postflop chips with a pot of 1000 and 2000 behind unless named (no ante: dead money in the pot); preflop blinds 50/100, a BB
// ante of 1bb posted first, from the stack. Times are ms: `solve` the run's own loop where the answer has one, `wall` the whole call.
import { spawn } from 'node:child_process';
import { appendFileSync, existsSync, readFileSync, mkdtempSync, rmSync } from 'node:fs';
import { cpus, tmpdir } from 'node:os';
import { join } from 'node:path';

const [bin, out, ...rest] = process.argv.slice(2);
if (!out) { console.error('usage: node scripts/device-times.mjs THETA_WEBSITE OUT.jsonl [--only REGEX] [--minutes N] [--reps N] [--hrc] [--tiny]'); process.exit(2); }
const opt = (n, d) => (rest.includes(`--${n}`) ? rest[rest.indexOf(`--${n}`) + 1] : d);
const has = (n) => rest.includes(`--${n}`);
const [only, reps, tiny, hrc] = [new RegExp(opt('only', '.')), Number(opt('reps', 3)), has('tiny'), has('hrc')];
const ORDER = ['river', 'turn', 'preflop', 'flop'];
const streets = opt('street', ORDER.join(',')).split(',');
const CHECK_STEP = 10; // a 2-way solve's shortest distance between two exploitability checks
const deadline = Date.now() + 60e3 * Number(opt('minutes', 120));

// ---------------------------------------------------------------- the spots
const BB = '99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o';
const BTN = '22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo';
const menu = (bet, raise) => ({ flop: { bet, raise }, turn: { bet, raise }, river: { bet, raise } });
const two = (board, more = {}) => ({ board, pot: 1000, stack: 2000, oop_range: BB, ip_range: BTN, bets: menu(board.length === 6 ? '75' : '33,75,a', 'a'), cap: board.length === 6 ? 1 : 2,
  accuracy: tiny ? 0 : board.length === 6 ? 0.5 : 0.3, max_iterations: tiny ? 4 : 2000, ...(tiny ? { check_every: 4 } : {}), ...more });
const [RIVER, TURN, FLOP] = ['Kh7d2c5s9h', 'Kh7d2c5s', 'Kh7d2c'];
const table = { stacks: [2500, 2500], other_stacks: [3000, 1500] };
const seated = { table: { table_stacks: [3000, 2500, 1500, 2000, 1500, 2000], seats: [5, 3] }, big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_ante_first' };
const PAY = [50, 30, 20];
const field = Array.from({ length: 200 }, (_, i) => 1000 + ((i * 37) % 3000));
const LONG = Array.from({ length: 40 }, (_, i) => 100 / (i + 1));
const EQUITY = {
  'chip EV with rake': { equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 300 } } },
  ICM: { equity: { model: 'icm', payouts: PAY }, table },
  satellite: { equity: { model: 'satellite', seats: 2, seat_value: 100 }, table },
  'bounty, plain': { equity: { model: 'icm', payouts: PAY, bounty: { type: 'knockout', amount: 10 } }, table },
  'bounty, progressive': { equity: { model: 'icm', payouts: PAY, bounty: { type: 'progressive', bounties: [10, 15, 10, 20], factor: 0.5 } }, table },
  'MTT ICM, 200 others': { equity: { model: 'mtt_icm', payouts: LONG, other_stacks: field }, table: { stacks: [2500, 2500] } },
};
for (const d of [1, 2, 3]) EQUITY[`FGS depth ${d}`] = { equity: { model: 'fgs', payouts: PAY, depth: d }, ...seated };
EQUITY['FGS automatic depth, bounty'] = { equity: { model: 'fgs', payouts: PAY, bounty: { type: 'knockout', amount: 10 } }, ...seated };
const fold = (method) => ({ bunching: { default: '8max', in_pot: ['BTN', 'BB'], depth_bb: 20, method } });
const model = { name: 'bettor', postflop: { any: { stab: 0.6, cbet: 0.6, lead: 0.6 } } };

const R3 = ['QQ-22,AQs-A2s,K9s+,Q9s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,AJo-A9o,KTo+,QTo+,JTo', 'AA-55,A9s+,A5s-A3s,KTs+,QTs+,JTs,T9s,98s,87s,AJo+,KQo', 'JJ-22,AJs-A6s,KTs+,QTs+,J9s+,T9s,98s,87s,76s,AQo-ATo,KJo+,QJo', 'TT-22,ATs-A2s,KTs+,QTs+,JTs,T9s,98s,AJo,KQo'];
const multi = (board, more = {}, n = 3) => ({ board, pot: 12, cap: 2, iterations: tiny ? 2 : board.length === 6 ? 20 : 100, check_every: 100000, target_exploitability: 0,
  players: R3.slice(0, n).map((range, i) => ({ name: ['BB', 'CO', 'BTN', 'HJ'][i], stack: 60, range })),
  bets: board.length === 10 ? { bet: [50], raise: [100], allin: true } : { flop: { bet: [66], raise: [], allin: false }, turn: { bet: board.length === 6 ? [] : [66], raise: [], allin: false }, river: { bet: [75], raise: [], allin: false } }, ...more });
const others = { others: [80, 45] };
const seats3 = (a) => { a.table_stacks = [80, 60, 60, 45, 60]; [4, 1, 2].forEach((s, i) => { a.players[i].seat = s; }); Object.assign(a, { big_blind: 2, small_blind: 1, ante: 2, ante_type: 'bb_ante_first' }); return a; };

const pre = (n, stack, more = {}) => ({ stacks: Array.from({ length: n }, (_, i) => stack + ((i * 137) % 5) * 100), big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_ante_first', iterations: tiny ? 2 : 200, ...more });
const raise = { tree: { type: 'simple', preflop_sizes: ['2.2bb, all-in'] } };
const mc = (n, stack, more = {}) => pre(n, stack, { engine: 'monte_carlo', seed: 1, iterations: tiny ? 2000 : 2_000_000, ...more });

// ---------------------------------------------------------------- the cells: name -> { op, args, base, after }
const cells = {};
const street = (args) => { const b = args.board || args.flops?.[0]; return b ? { 6: 'flop', 8: 'turn', 10: 'river' }[b.length] : 'preflop'; };
const cell = (name, op, args, more = {}) => { cells[name] = { op, args, street: street(args), devices: ['cpu', 'gpu'], ...more }; };
if (hrc) {
  cell('preflop enumerated, HRC mode, 6 players push/fold', 'nash', pre(6, 1200));
} else {
  // Table A: what is solved.
  cell('2-way river', 'postflop_solve', two(RIVER));
  cell('2-way turn', 'postflop_solve', two(TURN));
  cell('2-way turn, big menu', 'postflop_solve', two(TURN, { stack: 5000, cap: 3, bets: menu('33,66,125,a', '60,a') }));
  cell('2-way flop', 'postflop_solve', two(FLOP));
  const report = (device) => ({ spot: { ...two(FLOP, { accuracy: 1.5 }), board: undefined, settle: false }, flops: ['Kh7d2c', '9s8s4d', 'AhJc5d', 'Qc6c3s'], refresh: true, lead_raise: '', device });
  cell('report of 4 flops', 'postflop_report', report('cpu'), { devices: ['cpu', 'gpu', 'both'] });
  cell('report of 4 flops, player model', 'postflop_report', { ...report('cpu'), villain_model: { model, player: 'ip' } }, { devices: ['cpu', 'gpu', 'both'], base: 'report of 4 flops' });
  cell('3-way river', 'postflop_solve_multiway', multi('Ks8d4c7h2s'));
  cell('3-way turn', 'postflop_solve_multiway', multi('Qh9c5d2s'));
  cell('3-way flop', 'postflop_solve_multiway', multi('Kc7h4s'));
  cell('4-way river', 'postflop_solve_multiway', multi('Ks8d4c7h2s', { iterations: tiny ? 1 : 3 }, 4), { devices: ['cpu'], reps: 1 });
  for (const n of [3, 6, 9]) cell(`preflop enumerated, ${n} players push/fold`, 'nash', pre(n, 1200));
  cell('preflop enumerated, 6 players raise tree, CFR+', 'nash', pre(6, 2500, { ...raise, algorithm: 'cfr_plus', iterations: tiny ? 2 : 100 }));
  for (const n of [3, 6, 9]) cell(`preflop Monte Carlo, ${n} players push/fold`, 'nash', mc(n, 1200));
  // Table B: a feature against the same solve without it.
  for (const [at, board] of [['river', RIVER], ['turn', TURN], ['flop', FLOP]]) {
    const base = `2-way ${at}`;
    // On a flop only what may differ from a turn: a flop takes seconds to minutes.
    for (const [name, e] of Object.entries(EQUITY)) if (at !== 'flop' || name === 'ICM') cell(`${base}, ${name}`, 'postflop_solve', two(board, e), { base });
    for (const m of at === 'flop' ? ['marginal'] : ['marginal', 'separable', 'exact']) cell(`${base}, bunching ${m}`, 'postflop_solve', two(board, fold(m)), { base });
    if (at !== 'flop') cell(`${base}, exact bunching with ICM`, 'postflop_solve', two(board, { ...fold('exact'), ...EQUITY.ICM }), { base });
    for (const [name, s] of [['low memory', { low_memory: true }], ['16-bit', { storage: '16bit' }], ['compact', { storage: 'compact' }], ['compact, averaged', { storage: 'compact_avg' }]]) cell(`${base}, ${name}`, 'postflop_solve', two(board, s), { base });
    cell(`${base}, averaging t^2`, 'postflop_solve', two(board, { cfr_variant: 'dcfr' }), { base });
    cell(`${base}, averaging t^4`, 'postflop_solve', two(board, { cfr_variant: 'dcfr-g4' }), { base });
    // After the solve: only the solve after the change is timed.
    const lock = (l) => ['postflop_lock', { line: '', accuracy: tiny ? 0 : 0.3, max_iterations: tiny ? 4 : 2000, ...l }];
    cell(`${base}, one nodelock`, 'postflop_solve', two(board), { base, after: lock({ strategy: { all: at === 'flop' ? [0.5, 0.25, 0.25] : [0.4, 0.2, 0.2, 0.2] } }) });
    cell(`${base}, frequency target`, 'postflop_solve', two(board), { base, after: lock({ frequency: { action: 'check', frequency: 0.5 } }) });
    cell(`${base}, player model`, 'postflop_solve', two(board), { base, after: ['postflop_play_as_model', { model, player: 'ip', accuracy: tiny ? 0 : 0.3, max_iterations: tiny ? 4 : 2000 }] });
  }
  // Suit symmetry: the same board with and without the reduced tree. Dead-card rivers: ranges that leave whole ranks out.
  for (const [name, b] of [['rainbow', 'Kh7d2c'], ['two-tone', 'Kh7h2c'], ['paired', 'KhKd7c'], ['monotone', 'Kh7h2h']]) {
    cell(`2-way flop ${name}, every suit written out`, 'postflop_solve', two(b, { isomorphic: false }));
    cell(`2-way flop ${name}, suit symmetry`, 'postflop_solve', two(b), { base: `2-way flop ${name}, every suit written out` });
  }
  cell('2-way flop monotone, suit symmetry, 16-bit', 'postflop_solve', two('Kh7h2h', { storage: '16bit' }), { base: '2-way flop monotone, suit symmetry' });
  // 3-way features.
  for (const [at, b, sizes] of [['river', 'Ks8d4c7h2s', 'b6'], ['turn', 'Qh9c5d2s', 'b8']]) {
    const [base, o] = [`3-way ${at}`, { base: `3-way ${at}` }];
    const add = (name, more, extra = {}) => cell(`${base}, ${name}`, 'postflop_solve_multiway', multi(b, more), { ...o, ...extra });
    const icm = { model: 'icm', payouts: PAY };
    add('rake', { rake: { fraction: 0.05, cap: 3 } });
    add('ICM', { equity: icm, ...others });
    add('satellite', { equity: { model: 'satellite', seats: 2, seat_value: 100 }, ...others });
    add('bounty, plain', { equity: { ...icm, bounty: { type: 'knockout', amount: 10 } }, ...others });
    add('bounty, progressive', { equity: { ...icm, bounty: { type: 'progressive', bounties: [10, 15, 10, 20, 5], factor: 0.5 } }, ...others });
    add('MTT ICM, 200 others', { equity: { model: 'mtt_icm', payouts: LONG, other_stacks: field }, ...others });
    for (const d of [1, 2, 3]) cell(`${base}, FGS depth ${d}`, 'postflop_solve_multiway', seats3(multi(b, { equity: { model: 'fgs', payouts: PAY, depth: d } })), o);
    add('bunching marginal', { bunching: { default: '8max', in_pot: ['CO', 'BTN', 'BB'], depth_bb: 40 } });
    add('32-bit', { compress: false });
    add('low memory', { low_memory: true });
    add('averaging t^4', { algorithm: 'dcfr-g4' });
    add('nodelock', { locks: [{ line: '', player: 'BB', strategy: { x: BTN, [sizes]: '22+' } }] });
  }
  cell('3-way turn two-tone, every suit written out', 'postflop_solve_multiway', multi('Qh9h5d2s', { isomorphism: false }));
  cell('3-way turn two-tone, suit symmetry', 'postflop_solve_multiway', multi('Qh9h5d2s'), { base: '3-way turn two-tone, every suit written out' });
  cell('3-way flop, ICM', 'postflop_solve_multiway', multi('Kc7h4s', { equity: { model: 'icm', payouts: PAY }, ...others }), { base: '3-way flop' });
  cell('2-way turn two-tone, every suit written out', 'postflop_solve', two('Kh7h2c5s', { isomorphic: false }));
  cell('2-way turn two-tone, suit symmetry', 'postflop_solve', two('Kh7h2c5s'), { base: '2-way turn two-tone, every suit written out' });
  // Preflop features.
  const [b6, m6] = ['preflop enumerated, 6 players push/fold', 'preflop Monte Carlo, 6 players push/fold'];
  cell(`${b6}, bunching off`, 'nash', pre(6, 1200, { bunching: 'none' }), { base: b6 });
  for (const [name, e] of [['ICM', { model: 'icm', payouts: PAY }], ['bounty, progressive', { model: 'icm', payouts: PAY, bounty: { type: 'progressive', bounties: [10, 15, 10, 20, 5, 10], factor: 0.5 } }], ['satellite', { model: 'satellite', seats: 3, seat_value: 100 }], ['MTT ICM, 200 others', { model: 'mtt_icm', payouts: LONG, other_stacks: field }]]) {
    cell(`${b6}, ${name}`, 'nash', pre(6, 1200, { equity: e }), { base: b6 });
    cell(`${m6}, ${name}`, 'nash', mc(6, 1200, { equity: e }), { base: m6 });
  }
  for (const [n, d] of [[3, 1], [3, 2], [3, 3], [3, 6], [4, 3], [6, 1], [6, 2], [6, 3], [9, 1], [9, 2]]) {
    const p = Array.from({ length: Math.min(n, 5) }, (_, i) => [50, 30, 20, 12, 8][i]).slice(0, n);
    cell(`preflop enumerated, ${n} players push/fold, FGS depth ${d}`, 'nash', pre(n, 1200, { equity: { model: 'fgs', payouts: p, depth: d } }), { base: `preflop enumerated, ${n} players push/fold`, reps: d * n >= 15 ? 1 : reps });
  }
  cell(`${b6}, FGS depth 2, bounty`, 'nash', pre(6, 1200, { equity: { model: 'fgs', payouts: PAY, depth: 2, bounty: { type: 'knockout', amount: 10 } } }), { base: b6 });
}

// ---------------------------------------------------------------- running them
const scratch = mkdtempSync(join(tmpdir(), 'theta-times-'));
const env = { ...process.env, THETA_TUNE: 'off', THETA_CACHE: 'off', THETA_HEAD_START: '0', THETA_TUNING_FILE: join(scratch, 'tuning.json'), THETA_COMPAT: hrc ? 'hrc' : 'fixed', THETA_NO_UPDATE_CHECK: '1' };
for (const k of ['THETA_DEVICE', 'THETA_BATCH_DEVICE', 'THETA_THREADS']) delete env[k];
const port = 20000 + (process.pid % 20000);
const server = spawn(bin, ['http', '--addr', `127.0.0.1:${port}`, '--root', scratch], { env, stdio: 'ignore' });
const end = (code) => { server.kill(); rmSync(scratch, { recursive: true, force: true }); process.exit(code); };
process.on('SIGINT', () => end(130));
server.on('exit', (c) => { console.error(`theta-website ended (${c})`); process.exit(1); });
async function call(op, args) {
  const t = performance.now();
  const r = await fetch(`http://127.0.0.1:${port}/api/${op}`, { method: 'POST', body: JSON.stringify(args), signal: AbortSignal.timeout(3600e3) });
  const j = await r.json();
  if (j.error) throw new Error(typeof j.error === 'string' ? j.error : JSON.stringify(j.error));
  return [performance.now() - t, j.result];
}
for (let i = 0; ; i++) {
  try { await fetch(`http://127.0.0.1:${port}/api/operations`); break; } catch (e) { if (i > 100) { console.error(e.message); end(1); } await new Promise((r) => setTimeout(r, 100)); }
}
const median = (v) => { const s = [...v].sort((a, b) => a - b); return s.length % 2 ? s[s.length >> 1] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2; };
let runNo = 0;
/** One run of a cell on a device, from nothing: what ran and its times. */
async function once(c, device) {
  const handle = c.op === 'postflop_solve' ? `times-${++runNo}` : undefined;
  try { return await timedRun(c, device, handle); } finally { if (handle) await call('postflop_close', { handle }).catch(() => {}); }
}
async function timedRun(c, device, handle) {
  let [wall, r] = await call(c.op, { ...c.args, device, handle });
  if (r.run?.head_start) throw new Error(`the run did not start from nothing: ${JSON.stringify(r.run.head_start)}`);
  if (c.after) {
    const [op, args] = c.after;
    if (r.run.device !== device) return { ran: r.run.device, note: r.run.device_note };
    [wall, r] = await call(op, { ...args, handle });
  }
  const run = r.run || r.run_device || {};
  const fgs = run.fgs || r.fgs;
  const by = r.run_device?.flops_by_device;
  // Preflop FGS: the device of the simulated hands, which is where its time goes; the engine's own updates may stay on the CPU.
  const ran = c.op === 'postflop_report' ? r.run_device?.used : c.op === 'nash' && fgs ? fgs.device : run.device || 'cpu';
  const est = run.estimate || {};
  return { ran, wall, solve: run.elapsed_ms ?? (r.seconds != null ? 1000 * (r.seconds - (r.build_seconds || 0)) : null), iterations: run.iterations ?? r.iterations ?? null, note: (c.op === 'nash' && fgs?.device_note) || run.device_note || r.run_device?.why || null,
    kernel: run.gpu_kernel || null, fgs: fgs || null, by: by || null, memory_mb: est.memory_bytes ? est.memory_bytes / 1e6 : r.memory_mb ?? null, exact_answer: run.exact_best_response ?? null };
}
const [, about] = await call('tune', { show: true });
const done = new Set(existsSync(out) ? readFileSync(out, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((x) => x.cell).map((x) => x.cell) : []);
const machine = { cpu: cpus()[0]?.model, threads: about.limits.threads, gpu: about.gpu.adapter, load: about.limits.load_1m, theta: about.fingerprint.theta_version, compat: env.THETA_COMPAT, tiny, at: new Date().toISOString() };
appendFileSync(out, `${JSON.stringify({ machine })}\n`);
console.log(JSON.stringify(machine));
let left = 0;
for (const [name, c] of Object.entries(cells).sort(([, a], [, b]) => ORDER.indexOf(a.street) - ORDER.indexOf(b.street))) {
  if (!only.test(name) || !streets.includes(c.street) || done.has(name)) continue;
  if (Date.now() > deadline) { left++; continue; }
  const row = { cell: name, street: c.street, base: c.base || null, op: c.op, args: c.args, after: c.after || null, devices: {} };
  const runs = {};
  for (const d of c.devices) {
    // The warm-up says whether the device runs it at all.
    try {
      const w = await once(c, d);
      if (w.ran === d) runs[d] = []; else row.devices[d] = { refused: w.note || `ran on the ${w.ran}` };
    } catch (e) { row.devices[d] = { error: e.message.slice(0, 400) }; }
  }
  const n = tiny ? 1 : c.reps || reps;
  for (let i = 0; i < n; i++) {
    const order = Object.keys(runs);
    for (let k = 0; k < order.length; k++) { const d = order[(k + i) % order.length]; runs[d].push(await once(c, d)); }
  }
  for (const [d, v] of Object.entries(runs)) {
    const has = v.every((x) => x.solve != null);
    row.devices[d] = { wall_ms: median(v.map((x) => x.wall)), solve_ms: has ? median(v.map((x) => x.solve)) : null, walls: v.map((x) => Math.round(x.wall * 10) / 10), iterations: v[0].iterations, runs_iterations: v.map((x) => x.iterations), memory_mb: v[0].memory_mb, kernel: v[0].kernel, fgs: v[0].fgs, by: v.map((x) => x.by), exact_answer: v[0].exact_answer };
  }
  const its = Object.values(row.devices).flatMap((x) => x.runs_iterations || []).filter((x) => x != null);
  if (its.length && Math.max(...its) - Math.min(...its) > CHECK_STEP) row.uneven = `${Math.min(...its)} to ${Math.max(...its)} iterations: the times are of different work, no ratio`;
  row.at = new Date().toISOString();
  appendFileSync(out, `${JSON.stringify(row)}\n`);
  console.log(`${name}: ${Object.entries(row.devices).map(([d, x]) => `${d} ${x.wall_ms == null ? (x.refused || x.error).slice(0, 110) : `${x.wall_ms.toFixed(1)} ms${x.iterations ? `, ${x.iterations} it` : ''}`}`).join(' | ')}${row.uneven ? ` | UNEVEN: ${row.uneven}` : ''}`);
}
if (left) console.log(`${left} cells left: run it again with the same OUT`);
server.removeAllListeners('exit');
end(0);
