// Writes one small file per shape a save can have, with what the program that wrote it reads from it (`<name>.json`).
//   node make.mjs THETA_PROGRAM FOLDER
//   node make.mjs --check THETA_PROGRAM FOLDER...   opens the files of each folder and compares with what their writer read (ci.yml: the
//                                                   files Windows and a Mac wrote, opened on Linux)
// A file that is in the folder already stays as it is.
// Run once per format change, with the program from BEFORE the change, into a folder named by the day (docs/reference/saves.md). The files are
// not written again (`tests/saved_files.rs` opens every folder), but where the format changed on purpose, which is not frozen: the hands before the flop
// on 2026-12-29 (the seed and the ends' streets; `before-2026-12-29` has one of the refused ones), and all of them on 2027-01-01, when a file stopped naming
// its rules (`before-2027-01-01`), and the 3-way and 4-way ones later that day, when their bet sizes took the two-player form (`before-2027-01-01-menus`),
// and all after the flop once more, when one list of inputs came for any number of players (`before-2027-01-01-one-list`), and on 2027-01-02, when one
// kind of file with one record did (`before-2027-01-02-one-record`).
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const check = process.argv[2] === '--check';
const [program, ...folders] = process.argv.slice(check ? 3 : 2);
if (!folders.length || [program, ...folders].some((x) => x.startsWith('--'))) {
  console.error('node make.mjs THETA_PROGRAM FOLDER, or node make.mjs --check THETA_PROGRAM FOLDER...');
  process.exit(2);
}
const theta = resolve(program);
const folder = resolve(folders[0]);
if (!check) mkdirSync(folder, { recursive: true });
const env = { ...process.env, THETA_CACHE: 'off', THETA_TUNE: 'off', THETA_DEVICE_WARNINGS: 'off' };
const run = (...args) => execFileSync(theta, args, { env, cwd: folder, encoding: 'utf8', maxBuffer: 1 << 28 });
const call = (op, args) => JSON.parse(run('--json', 'call', op, JSON.stringify(args)));
/** The first place two answers differ (numbers: by more than a rounding), as tests/saved_files.rs compares them. */
const differ = (a, b, at) => {
  if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b) > 1e-6 * (1 + Math.max(Math.abs(a), Math.abs(b))) ? `${at}: ${a} written, ${b} read` : null;
  if (Array.isArray(a) && Array.isArray(b) && a.length === b.length) return a.map((x, i) => differ(x, b[i], `${at}[${i}]`)).find(Boolean) ?? null;
  if (a && b && typeof a === 'object' && !Array.isArray(a) && !Array.isArray(b)) return Object.keys(a).map((k) => differ(a[k], b[k] ?? null, `${at}.${k}`)).find(Boolean) ?? null;
  return a === b ? null : `${at}: ${JSON.stringify(a)} written, ${JSON.stringify(b)} read`;
};
if (check) {
  let [files, wrong] = [0, 0];
  for (const f of folders.map((f) => resolve(f))) {
    for (const name of readdirSync(f).filter((n) => n.endsWith('.json') && !n.endsWith('.theta.json'))) {
      const about = JSON.parse(readFileSync(`${f}/${name}`, 'utf8'));
      let bad;
      try {
        const now = JSON.parse(execFileSync(theta, ['--json', 'call', about.op, JSON.stringify(about.args)], { env, cwd: f, encoding: 'utf8', maxBuffer: 1 << 28 }));
        bad = about.answer ? differ(about.answer, now, '') : ': its writer did not finish';
      } catch (e) {
        bad = `: ${e.stderr || e.message}`;
      }
      files += 1;
      if (bad) {
        wrong += 1;
        console.log(`${f}/${name}${bad}`);
      }
    }
  }
  console.log(`${files} files opened, ${wrong} wrong`);
  process.exit(wrong || files < 48 * folders.length ? 1 : 0);
}
const there = new Set();
const is = (name, file) => existsSync(`${folder}/${file}`) && there.add(name);
const turn = { board: 'Kh9h5d2d', pot: 100, ante: 0, stack: 200, oop_range: 'QQ+,AKs,A5s', ip_range: 'QQ+,AKs', bets: { turn: { bet: '66' }, river: { bet: '66' } }, max_iterations: 40, accuracy: 0, threads: 1 };
const folded = [{ seat: 'HJ', range: '22+,A2s+,KTs+,ATo+' }];
const spots = {
  'f32-reduced': {}, 'f32-full': { isomorphic: false }, 'f32-dead-rivers': { board: 'Ks7d2c4h' },
  'low-memory': { low_memory: true }, '16bit-reduced': { storage: '16bit' }, '16bit-full': { storage: '16bit', isomorphic: false },
  compact: { storage: 'compact' }, 'compact-avg': { storage: 'compact_avg' }, 'f32-marginal': { bunching: { folded, method: 'marginal' } },
  'f32-separable': { bunching: { folded, method: 'separable' } }, 'f32-exact': { bunching: { folded, method: 'exact' } }, 'strategy16': { save_precision: 'strategy16' },
  // Since 2026-12-25, the reader's list for the eighth merge.
  'strategy16-compact': { storage: 'compact', save_precision: 'strategy16' }, 'strategy16-low-memory': { low_memory: true, save_precision: 'strategy16' },
  rake: { rake: { fraction: 0.05, cap: 3 } }, 'pcfr-plus': { cfr_variant: 'pcfr+' }, 'pio-cfr': { board: 'Kh9h5d2d3c', algorithm: 'pio_cfr' },
  icm: { equity: { model: 'icm', payouts: [50, 30, 20] }, table: { stacks: [200, 900], other_stacks: [400] } },
  bounty: { equity: { model: 'icm', payouts: [50, 30, 20], bounty: { type: 'progressive', bounties: [10, 20, 15], factor: 0.5 } }, table: { stacks: [200, 900], other_stacks: [400] } },
  fgs: { equity: { model: 'fgs', payouts: [50, 30, 20] }, table: { table_stacks: [400, 200, 900], seats: [1, 2] }, ante: 2, ante_type: 'regular', big_blind: 20, small_blind: 10 },
  flop: { board: 'Kh9h5d', oop_range: 'KK,A5s', ip_range: 'AA,99', bets: { flop: { bet: '50' }, turn: { bet: '66' }, river: { bet: '66' } }, stack: 100, max_iterations: 20 },
};
const write = (name, v) => writeFileSync(`${folder}/${name}.json`, JSON.stringify(v, null, 1) + '\n');
for (const [name, more] of Object.entries(spots)) {
  if (is(name, `${name}.theta`)) continue;
  call('postflop_solve', { ...turn, ...more, save: `${name}.theta` });
  write(name, { op: 'postflop_load', args: { file: `${name}.theta` }, keys: ['game_value', 'exploitability', 'root'] });
}
// Nodelocks (one decision whole, earlier play kept; some hands of one) and a ladder, on the first spot.
const again = ['--accuracy', '0', '--max-iterations', '20', '--save'];
for (const [name, args] of [
  ['nodelocks', ['lock', 'f32-reduced.theta', '--line', 'r:0:c:b66', '--strategy', '{"all":[1,1,0]}', '--earlier', 'line', ...again, 'nodelocks.theta']],
  ['nodelocks-of-hands', ['lock', 'f32-reduced.theta', '--partial', '--strategy', '{"QQ":[1,0]}', ...again, 'nodelocks-of-hands.theta']],
  ['ladder', ['ladder', 'f32-reduced.theta', '--line', 'r:0:c:b66', '--steps', '10', '--save-to', 'steps', ...again, 'ladder.theta']],
]) {
  if (is(name, `${name}.theta`)) continue;
  run('postflop', ...args);
  write(name, { op: 'postflop_load', args: { file: `${name}.theta` }, keys: ['game_value', 'exploitability', 'root'] });
}
rmSync(`${folder}/steps`, { recursive: true, force: true });
// (No pio.cfr: no operation saves one, docs/reference/cfr-parked.md.)
const river = (n, more) => ({ board: 'Kc Qd 7h 4s 2c', pot: 30, ante: 0, bets: { bet: [50], raise: [] }, iterations: 40, threads: 1, ...more,
  players: [['A', 'KK,QQ'], ['B', 'AA,KJ'], ['C', 'TT,22'], ['D', '77,A5s']].slice(0, n).map(([name, range]) => ({ name, stack: 100, range })) });
const uneven = river(4, { bets: { bet: [50, 'a'], raise: [] }, cap: 2 });
[12, 40, 65, 100].forEach((x, i) => { uneven.players[i].stack = x; });
for (const [name, args] of [['3way-f32', river(3, { compress: false })], ['3way-16bit', river(3, { compress: true })], ['3way-low-memory', river(3, { low_memory: true })], ['4way-f32', river(4, { compress: false })],
  ['3way-bunching', river(3, { bunching: { folded, method: 'marginal' } })], ['3way-rake', river(3, { rake: { fraction: 0.05, cap: 3 } })], ['3way-strategy16', river(3, { save_precision: 'strategy16' })],
  // Four players: uneven stacks, so that two side pots are possible, under ICM; a nodelock; a turn.
  ['4way-icm', { ...uneven, equity: { model: 'icm', payouts: [50, 30, 20], bounty: { type: 'progressive', bounties: [10, 20, 15, 5, 5] } }, others: [50] }],
  ['4way-nodelock', { ...uneven, locks: [{ line: '', player: 'A', strategy: { x: 'KK,QQ' } }] }],
  ['4way-turn', { ...river(4, {}), board: 'Kc Qd 7h 4s', bets: { bet: [50], raise: [] }, cap: 1, iterations: 5 }],
  ['3way-mccfr', river(3, { algorithm: 'mccfr', compress: false, isomorphism: false, mccfr_samples: 100, iterations: 10 })],
  ['3way-icm', { ...river(3, {}), equity: { model: 'icm', payouts: [50, 30, 20] }, others: [50, 250] }]]) {
  if (is(name, `${name}.theta`)) continue;
  call('postflop_solve_multiway', { ...args, save: `${name}.theta` });
  write(name, { op: 'postflop_load_multiway', args: { file: `${name}.theta`, threads: 1, hand_evs: true }, keys: ['players', 'nodes', 'iterations'] });
}
const hand = { stacks: [1000, 1000], big_blind: 100, small_blind: 50, ante: 0, engine: 'monte_carlo', threads: 1, iterations: 3000 };
for (const ext of ['theta', 'hrcz']) {
  if (is(`preflop-${ext}`, `preflop.${ext}`)) continue;
  call('nash', { ...hand, save: `preflop.${ext}` });
  write(`preflop-${ext}`, { op: 'load', args: { path: `preflop.${ext}`, full: true }, keys: ['seats', 'start_equity', 'ev', 'iterations', 'nodes'] });
}
// What a hand before the flop is built from (`settings.inputs`), each part of it once.
const three = { ...hand, stacks: [1500, 900, 2100], ante: 12.5, ante_type: 'regular', iterations: 2000, seed: 1 };
const paid = { payouts: [50, 30, 20] };
const general = { tree: { type: 'general' } };
const start = { stacks: [1500, 900], subtree: { board: 'As9c7h 3h', start: 'R250, C, X, X', ranges: ['22+,A2s+:0.7', 'TT-22,AhKh:0.33333'] } };
const before = {
  'preflop-rake': { ...three, ...general, equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 60, type: 'no_flop_no_drop' } } },
  'preflop-ante-caps': { ...three, ante: 100, ante_type: 'bb_blind_first', check_nodes: 'fold', tree: { type: 'general', max_bet: 400, caller_extra: 1, seat_sizes: [{ seat: 0, open: '3.12345bb' }] } },
  'preflop-straddle': { ...three, stacks: [1500, 900, 2100, 1000], straddle: 'single', splash: 40 },
  'preflop-nine': { ...three, stacks: [1500, 900, 2100, 1000, 700, 3000, 1100, 1200, 1300], max_active: 2 },
  'preflop-bounty': { ...three, equity: { model: 'icm', ...paid, bounty: { type: 'progressive', bounties: [10, 20, 15] } } },
  'preflop-mtt-icm': { ...three, equity: { model: 'mtt_icm', ...paid, other_stacks: Array(120).fill(1300), method: 'de' } },
  'preflop-fgs': { ...three, equity: { model: 'fgs', ...paid, depth: 1, next_level: { at_depth: 1, big_blind: 200, small_blind: 100, ante: 25 } } },
  'preflop-milestone': { ...three, equity: { model: 'satellite', seats: 2, seat_value: 100, milestone: { target: 3000 } } },
  'preflop-nodelock': { ...three, ...general, locks: [{ node: 0, action: 0, range: '22+' }], sampling: 'explore' },
  'preflop-leafnet': { ...three, ...general, postflop: { type: 'leafnet', rounds: 1, round_iterations: 2000, cache_dir: '' } },
  'preflop-turn-by-rule': { ...three, ...start, postflop: { type: 'basic' }, abstraction: 'strict,strict,relaxed', iterations: 500 },
  // Every deal counted (the enumerated engine), since 2026-12-29.
  'preflop-exact': { ...three, engine: 'enumerated', iterations: 40, equity: { model: 'icm', ...paid } },
};
for (const [name, args] of Object.entries(before)) {
  if (is(name, `${name}.theta`)) continue;
  call('nash', { ...args, save: `${name}.theta` });
  write(name, { op: 'load', args: { path: `${name}.theta` }, keys: ['seats', 'start_equity', 'ev', 'iterations', 'nodes'] });
}
// (No report.theta: no operation saves a report, docs/reference/reports-parked.md.)
// What the writing program reads from each.
for (const name of [...Object.keys(spots), '3way-f32', '3way-16bit', '3way-low-memory', '4way-f32', 'preflop-theta', 'preflop-hrcz', ...Object.keys(before), 'nodelocks', 'nodelocks-of-hands', 'ladder', '3way-bunching', '3way-rake', '3way-strategy16', '3way-mccfr', '3way-icm', '4way-icm', '4way-nodelock', '4way-turn']) {
  if (there.has(name)) continue;
  const about = JSON.parse(readFileSync(`${folder}/${name}.json`, 'utf8'));
  const out = call(about.op, about.args);
  write(name, { ...about, answer: Object.fromEntries(about.keys.map((k) => [k, out[k] ?? null])) });
}
