// The Sims Library's starter set (2026-12-20): Theta's own preflop solves, written as a library folder
// (index.json theta-library/1 + one setup file per solve) that library_spots lists as Theta spots.
//
//   nice -n 20 node results/sims_library_2026-12-20/starter.mjs THETA_BINARY OUT_DIR [--threads 6] [--iterations 300]
//
// Every solve: 8-max MTT ChipEV, big blind 1, small blind 0.5, BB ante 1bb from the stack (the BB posts it out of
// its stack; GTOW's MTT convention), simple tree (open 2bb, 3-bet 6bb (40bb: 6.5bb), then all-in), flats
// [0,1,1,1,0], enumerated engine (exact; at most three players per pot), so the exploitability is exact.
// Exploitability as % of the pot: the largest player's exploitability (bb) over the starting pot (blinds + ante:
// 2.5bb) x 100. The arguments, the times and the exploitability of every solve go to OUT_DIR/runs.json.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const [bin, out, ...rest] = process.argv.slice(2);
if (!bin || !out) { console.error('usage: starter.mjs THETA_BINARY OUT_DIR [--threads 6] [--iterations 300]'); process.exit(2); }
const opt = (k, d) => { const i = rest.indexOf(k); return i >= 0 ? Number(rest[i + 1]) : d; };
const threads = Math.min(6, opt('--threads', 6));
const iterations = opt('--iterations', 300);
const only = rest.includes('--only') ? rest[rest.indexOf('--only') + 1].split(',').map(Number) : null;

const SEATS = ['U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
const PLAYERS = 8;
const DEPTHS = [{ depth: 25, sizes: ['2bb', '6bb', 'all-in', 'all-in'] }, { depth: 40, sizes: ['2bb', '6.5bb', 'all-in', 'all-in'] }];
const ANTE = { type: 'bb', bb: 1, on_top: false };
const START_POT = 0.5 + 1 + 1;

// Chart order (row i, column j of AKQ..2; i < j suited, i > j offsuit) <- theta's order (22 = 0 .. AA = 168).
function serverIndex(i, j) {
  const hi = 12 - Math.min(i, j);
  const lo = 12 - Math.max(i, j);
  if (i === j) return 14 * hi;
  return i < j ? 13 * hi + lo : 13 * lo + hi;
}
const toChart = (arr) => { const o = []; for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) o.push(arr[serverIndex(i, j)] ?? 0); return o; };
const lineOf = (p) => p.replace(/^\[|\]$/g, '').split(', ').filter(Boolean).join('-');
const round = (x, d) => Math.round(x * 10 ** d) / 10 ** d;

// The spots of each solve: every seat's first-in decision, then BB vs BTN, SB vs BTN, BTN vs BB 3-bet.
const wanted = (sz) => {
  const open = Number(sz[0].replace('bb', ''));
  const three = Number(sz[1].replace('bb', ''));
  return [
    ...SEATS.slice(0, 7).map((_, k) => Array(k).fill('F').join('-')),
    `F-F-F-F-F-R${open}`,
    `F-F-F-F-F-R${open}-F`,
    `F-F-F-F-F-R${open}-F-R${three}`,
  ];
};

fs.mkdirSync(out, { recursive: true });
const runs = [];
const entries = [];
const version = process.env.THETA_LIBRARY_VERSION || `theta ${execFileSync('git', ['rev-parse', '--short', 'HEAD']).toString().trim()}`;
for (const { depth, sizes } of DEPTHS) {
  if (only && !only.includes(depth)) continue;
  const nash = {
    stacks: Array(PLAYERS).fill(depth), big_blind: 1, small_blind: 0.5, ante: 1, ante_type: 'bb_blind_first',
    equity: { model: 'chip_ev' }, tree: { type: 'simple', preflop_sizes: sizes, allowed_flats_per_raise: [0, 1, 1, 1, 0] },
    engine: 'enumerated', iterations,
  };
  const setup = `chipev_8max_${depth}bb.json`;
  fs.writeFileSync(path.join(out, setup), JSON.stringify(nash, null, 1) + '\n');
  const t0 = Date.now();
  const raw = execFileSync(bin, ['call', '--json', 'nash', JSON.stringify({ ...nash, threads, full: true, detail: ['reach'] })], { maxBuffer: 1 << 30 });
  if (process.env.STARTER_RAW) fs.writeFileSync(path.join(process.env.STARTER_RAW, `raw_${depth}bb.json`), raw);
  const seconds = (Date.now() - t0) / 1000;
  const res = JSON.parse(raw);
  const worst = Math.max(...res.exploitability);
  const pct = (worst / START_POT) * 100;
  runs.push({ depth, nash, threads, seconds, exploitability_bb: res.exploitability, exploitability_pct_pot: pct, decisions: res.nodes.filter((n) => n.type === 'decision').length, version });
  console.error(`${depth}bb: ${seconds.toFixed(1)} s, exploitability ${round(pct, 4)}% of the pot`);
  const byLine = new Map(res.nodes.filter((n) => n.type === 'decision').map((n) => [lineOf(n.path), n]));
  for (const line of wanted(sizes)) {
    const n = byLine.get(line);
    if (!n) { console.error(`  no decision at ${line || '(first in)'}`); continue; }
    // A raise to within 1bb of the depth is all-in (the BB's ante comes out of its stack, so the effective
    // stack against it is depth - 1). Calls are "C" (theta's token carries the amount called).
    const actions = n.actions.map((a) => {
      const raise = /^R/.test(a.action) ? Number(a.action.slice(1)) : 0;
      const call = /^C/.test(a.action);
      return {
        code: raise ? a.action : call ? 'C' : a.action, freq: round(a.frequency * 100, 2),
        allin: raise >= depth - 1 - 1e-9, size: raise || (call ? Number(a.action.slice(1)) || 0 : 0),
        shares: toChart(a.strategy).map((x) => round(x, 4)),
      };
    });
    entries.push({
      id: `chipev-8max-${depth}bb-${line || 'first'}`, format: 'chipev', players: PLAYERS, depth, line,
      file: setup, state: 'downloaded', exploitability_pct: round(pct, 4), ante: ANTE,
      tree: `Open ${sizes[0]} · 3-bet ${sizes[1]} · all-in`, version, pack: 'Theta starter set',
      grid: { actions },
    });
  }
}
const indexFile = path.join(out, 'index.json');
const old = fs.existsSync(indexFile) ? JSON.parse(fs.readFileSync(indexFile, 'utf8')).entries || [] : [];
const keep = old.filter((e) => !entries.some((x) => x.id === e.id));
fs.writeFileSync(indexFile, JSON.stringify({ format: 'theta-library/1', entries: [...keep, ...entries] }) + '\n');
const runsFile = path.join(out, 'runs.json');
const oldRuns = fs.existsSync(runsFile) ? JSON.parse(fs.readFileSync(runsFile, 'utf8')) : [];
fs.writeFileSync(runsFile, JSON.stringify([...oldRuns.filter((r) => !runs.some((x) => x.depth === r.depth)), ...runs], null, 1) + '\n');
console.error(`${entries.length} entries -> ${indexFile}`);
