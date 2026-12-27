// What a program solves, writes and reads, to the bit: a record of the program before the change of the format, to hold the new one to.
//   node reference.mjs THETA_WEBSITE_PROGRAM OUT.json          records
//   node reference.mjs --compare BEFORE.json AFTER.json        every difference; exit 1 where there is one
// Per spot: solve, save, open, solve on, save. The records of both files (regrets, sums: every decision and hand) are hashed as they are unpacked, so
// the words of the file may change and a number may not. Spots that leave out what the program fills in are the point (the review's section 2).
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { zstdDecompressSync } from 'node:zlib';

if (process.argv[2] === '--compare') {
  const [a, b] = process.argv.slice(3, 5).map((f) => JSON.parse(readFileSync(f, 'utf8')));
  let [same, wrong] = [0, 0];
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (JSON.stringify(a[k]) === JSON.stringify(b[k])) { same += 1; continue; }
    wrong += 1;
    console.log(k, '\n  before', JSON.stringify(a[k]), '\n  after ', JSON.stringify(b[k]));
  }
  console.log(`${same} the same, ${wrong} not`);
  process.exit(wrong ? 1 : 0);
}

const program = resolve(process.argv[2]);
const data = join(dirname(fileURLToPath(import.meta.url)), '../../crates/theta-api/tests/data/saves');
const sha = (b) => createHash('sha256').update(b).digest('hex').slice(0, 24);
/** The unpacked chunks of a `.theta` file, one behind the other. */
const records = (file) => {
  const b = readFileSync(file);
  const at = Number(b.readBigUInt64LE(16));
  const dir = zstdDecompressSync(b.subarray(at, at + Number(b.readBigUInt64LE(24))));
  const n = dir.readUInt32LE(0);
  const meta = JSON.parse(dir.subarray(4, 4 + n));
  const h = createHash('sha256');
  // (Before the flop the tree lies between the meta and the chunk table: only its size tells; the table is counted from the end.)
  const chunks = meta.chunks;
  const start = b.readUInt16LE(10) === 0 ? dir.length - 12 * meta.nodes - 16 * chunks : 4 + n;
  for (let i = 0; i < chunks; i++) {
    const e = start + 16 * i;
    const from = Number(dir.readBigUInt64LE(e));
    h.update(zstdDecompressSync(b.subarray(from, from + dir.readUInt32LE(e + 8))));
  }
  return h.digest('hex').slice(0, 24);
};

const range = 'QQ+,AKs,A5s';
const turn = { board: 'Kh9h5d2d', pot: 100, stack: 200, oop_range: range, ip_range: 'QQ+,AKs', max_iterations: 20, accuracy: 0, threads: 1, device: 'cpu' };
const sized = { bets: { turn: { bet: '66' }, river: { bet: '66' } } };
const folded = [{ seat: 'HJ', range: '22+,A2s+,KTs+,ATo+' }];
const three = { table: { table_stacks: [400, 200, 900], seats: [1, 2] } };
const pay = [50, 30, 20];
const two = {
  'no bets given': {}, 'no raise given': sized, 'a street given': { bets: { turn: { bet: '66', raise: '50' } } }, 'one player given': { bets: { oop: { turn: { bet: '40' } }, turn: { bet: '66' } } },
  'donk given': { bets: { turn: { bet: '66', donk: '25' } } }, 'max raises': { ...sized, caps: { max_raises_per_street: 1 } }, 'cap': { ...sized, cap: 2 }, 'all-in rules': { ...sized, allin_threshold: 0.3, allin_commit: 0.5 },
  'chip unit by itself': { ...sized, pot: 5.5, stack: 11.25 }, 'cash preset': { ...sized, cash: 'wa-1-3' }, 'gtow preset': { tree_preset: 'gtow_library' }, 'rake without a cap': { ...sized, rake: { fraction: 0.05 } },
  'fast': { mode: 'fast', max_iterations: 20 }, 'full tree': { ...sized, isomorphic: false }, 'flop': { board: 'Kh9h5d', oop_range: 'KK,A5s', ip_range: 'AA,99', stack: 100 }, 'river': { board: 'Kh9h5d2d3c' },
  'low memory': { ...sized, low_memory: true }, '16 bits': { ...sized, storage: '16bit' }, 'compact': { ...sized, storage: 'compact' }, 'compact with sums': { ...sized, storage: 'compact_avg' }, 'pcfr+': { ...sized, cfr_variant: 'pcfr+' },
  'pio': { ...sized, board: 'Kh9h5d2d3c', algorithm: 'pio_cfr' },
  'marginal': { ...sized, bunching: { folded } }, 'exact': { ...sized, bunching: { folded, method: 'exact' } }, 'separable': { ...sized, bunching: { folded, method: 'separable' } },
  'charts': { ...sized, bunching: { default: '8max', in_pot: ['BTN', 'BB'], depth_bb: 20 } }, 'charts by seats': { ...sized, seats: { oop: 'BB', ip: 'BTN'}, big_blind: 10 },
  'icm': { ...sized, equity: { model: 'icm', payouts: pay }, table: { other_stacks: [400] } }, 'bounty without a factor': { ...sized, equity: { model: 'icm', payouts: pay, bounty: { type: 'progressive', bounties: [10, 20, 15] } }, table: { stacks: [200, 900], other_stacks: [400] } },
  'mtt icm': { ...sized, equity: { model: 'mtt_icm', payouts: pay, other_stacks: Array(120).fill(300) }, table: { other_stacks: [400] } },
  'mtt icm, few left': { ...sized, equity: { model: 'mtt_icm', payouts: pay, other_stacks: [300, 500] }, table: { other_stacks: [400] } },
  'satellite': { ...sized, equity: { model: 'satellite', seats: 2, seat_value: 100 }, table: { other_stacks: [400, 100] } },
  'fgs without blinds': { ...sized, ...three, equity: { model: 'fgs', payouts: pay } }, 'fgs, big blind only': { ...sized, equity: { model: 'fgs', payouts: pay }, table: { ...three.table}, big_blind: 20 },
  'fgs of two': { ...sized, equity: { model: 'fgs', payouts: [60, 40] } }, // (Its 60 steps for three players take minutes.)
  'continuation of two': { ...sized, equity: { model: 'continuation', payouts: [60, 40] } }, 'continuation of three, 6 steps': { ...sized, ...three, equity: { model: 'continuation', payouts: pay, steps: 6 } },
};
const river = (n, more) => ({ board: 'Kc Qd 7h 4s 2c', pot: 30, bets: { bet: [50] }, iterations: 20, threads: 1, ...more,
  players: [['A', 'KK,QQ'], ['B', 'AA,KJ'], ['C', 'TT,22'], ['D', '77,A5s']].slice(0, n).map(([name, r]) => ({ name, stack: 100, range: r })) });
const others = { others: [50, 250] };
const many = {
  '3-way': river(3), '3-way, no bets given': river(3, { bets: undefined }), '3-way, raises': river(3, { bets: { bet: [50], raise: [60] } }), '3-way in f32': river(3, { compress: false }), '3-way, low memory': river(3, { low_memory: true }),
  '3-way turn': river(3, { board: 'Kc Qd 7h 4s' }), '3-way, marginal': river(3, { bunching: { folded } }), '3-way, rake without a cap': river(3, { rake: { fraction: 0.05 } }), '3-way, dcfr+': river(3, { algorithm: 'dcfr+' }),
  '3-way icm': river(3, { ...others, equity: { model: 'icm', payouts: pay } }), '3-way bounty': river(3, { ...others, equity: { model: 'icm', payouts: pay, bounty: { type: 'progressive', bounties: [10, 20, 15, 5, 5] } } }),
  '3-way fgs without blinds': (() => { const a = river(3, { table_stacks: [100, 100, 100], equity: { model: 'fgs', payouts: pay } }); a.players.forEach((p, i) => { p.seat = [1, 2, 0][i]; }); return a; })(), '4-way': river(4),
};
const heads = { stacks: [1000, 1000], big_blind: 100, small_blind: 50, engine: 'monte_carlo', threads: 1, iterations: 3000 };
const before = {
  'preflop': heads, 'preflop icm': { ...heads, stacks: [1000, 1000, 1500], equity: { model: 'icm', payouts: pay } },
  'preflop mtt icm hrc': { ...heads, stacks: [1000, 1000, 1500], equity: { model: 'mtt_icm', payouts: pay, other_stacks: Array(120).fill(1000), method: 'hrc' } },
  'preflop mtt icm de': { ...heads, stacks: [1000, 1000, 1500], equity: { model: 'mtt_icm', payouts: pay, other_stacks: Array(120).fill(1000), method: 'de' } },
};

const out = {};
for (const compat of ['fixed', 'hrc']) {
  const root = mkdtempSync(join(tmpdir(), 'theta-reference-'));
  const server = spawn(program, ['http', '--addr', '127.0.0.1:0', '--root', root, '--compat', compat], { env: { ...process.env, THETA_CACHE: 'off', THETA_TUNE: 'off', THETA_NO_UPDATE_CHECK: '1', THETA_DEVICE_WARNINGS: 'off' } });
  try {
    const url = await new Promise((ok, no) => {
      let s = '';
      const hear = (d) => { s += d; const m = s.match(/listening on (http:\/\/[^\s/]+)/); if (m) ok(m[1]); };
      server.stdout.on('data', hear); server.stderr.on('data', hear); server.on('exit', () => no(new Error(s)));
    });
    const call = async (op, args) => {
      const r = await (await fetch(`${url}/api/${op}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) })).json();
      if (r.error) throw new Error(typeof r.error === 'string' ? r.error : JSON.stringify(r.error));
      return r.result ?? r;
    };
    const results = (r) => ({ game_value: r.game_value, exploitability: r.exploitability, gain: r.gain });
    const onward = {
      two: async (file, to) => {
        const opened = await call('postflop_load', { file, handle: 'x', device: 'cpu' });
        const small = opened.file_info?.contents === 'strategy';
        await call('postflop_resolve', { handle: 'x', max_iterations: 10, accuracy: 0, ...(small && { from_start: true }) });
        await call('postflop_save', { handle: 'x', save: to });
        await call('postflop_close', { handle: 'x' });
        return { opened: results(opened), root: sha(JSON.stringify(opened.root)) };
      },
      many: async (file, to) => {
        const opened = await call('postflop_load_multiway', { file, threads: 1, hand_evs: true });
        const small = opened.file_info?.contents === 'strategy';
        if (!small) await call('postflop_load_multiway', { file, threads: 1, iterations: 10, save: to });
        return { opened: sha(JSON.stringify([opened.players, opened.nodes])), small };
      },
      before: async (file, to) => {
        const opened = await call('load', { path: file, full: true });
        await call('load', { path: file, iterations: 500, threads: 1, save: to });
        return { opened: sha(JSON.stringify([opened.start_equity, opened.ev, opened.nodes])) };
      },
    };
    const go = async (name, kind, op, args) => {
      const from = Date.now();
      const [a, b] = ['a.theta', 'b.theta'].map((f) => join(root, f));
      try {
        // (The ante is said since 2026-12-27; it was 0 before where nobody said it.)
        const plays_on = kind === 'before' || ['fgs', 'continuation'].includes(args.equity?.model);
        if (op) { const r = await call(op, { ...(plays_on && { ante: 0 }), ...args, save: 'a.theta' }); if (kind === 'two' && r.handle) await call('postflop_close', { handle: r.handle }); } else copyFileSync(args, a);
        const said = await onward[kind]('a.theta', 'b.theta');
        out[`${compat}: ${name}`] = { solved: records(a), ...said, solved_on: said.small ? null : records(b) };
      } catch (e) {
        out[`${compat}: ${name}`] = { refused: String(e.message).slice(0, 200).replaceAll(root, '') };
      }
      for (const f of [a, b]) rmSync(f, { force: true });
      if (process.env.TIMES) console.error(`${((Date.now() - from) / 1000).toFixed(1)} s  ${compat}: ${name}`);
    };
    for (const [n, a] of Object.entries(two)) await go(n, 'two', 'postflop_solve', { ...turn, ...a });
    for (const [n, a] of Object.entries(many)) await go(n, 'many', 'postflop_solve_multiway', a);
    for (const [n, a] of Object.entries(before)) await go(n, 'before', 'nash', a);
    for (const day of ['2026-12-25', '2026-12-26-mac'].filter((d) => existsSync(join(data, d)))) { // (taken out on 2026-12-26: refused since)
      for (const f of readdirSync(join(data, day)).filter((x) => x.endsWith('.theta'))) {
        await go(`${day}/${f}`, f.startsWith('preflop') ? 'before' : /^\dway/.test(f) ? 'many' : 'two', null, join(data, day, f));
      }
    }
  } finally {
    server.kill();
    rmSync(root, { recursive: true, force: true });
  }
}
writeFileSync(process.argv[3], JSON.stringify(out, null, 1) + '\n');
const refused = Object.entries(out).filter(([, v]) => v.refused);
console.log(`${Object.keys(out).length} recorded, ${refused.length} refused`);
refused.slice(0, 20).forEach(([k, v]) => console.log(' ', k, '|', v.refused));
