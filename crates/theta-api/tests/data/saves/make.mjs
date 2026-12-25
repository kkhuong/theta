// Writes one small file per shape a save can have, with what the program that wrote it reads from it (`<name>.json`).
//   node make.mjs THETA_PROGRAM FOLDER
// Run once per format change, with the program from BEFORE the change, into a folder named by the day (docs/reference/saves.md). The files are
// never written again: `tests/saved_files.rs` opens every folder for ever.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

const [, , theta, folder] = process.argv;
const env = { ...process.env, THETA_CACHE: 'off', THETA_TUNE: 'off', THETA_COMPAT: 'hrc', THETA_DEVICE_WARNINGS: 'off' };
const call = (op, args) => JSON.parse(execFileSync(theta, ['--json', 'call', op, JSON.stringify(args)], { env, cwd: folder, encoding: 'utf8', maxBuffer: 1 << 28 }));
const turn = { board: 'Kh9h5d2d', pot: 100, stack: 200, oop_range: 'QQ+,AKs,A5s', ip_range: 'QQ+,AKs', bets: { turn: { bet: '66' }, river: { bet: '66' } }, max_iterations: 40, accuracy: 0, threads: 1 };
const folded = [{ seat: 'HJ', range: '22+,A2s+,KTs+,ATo+' }];
const spots = {
  'f32-reduced': {}, 'f32-full': { isomorphic: false }, 'f32-dead-rivers': { board: 'Ks7d2c4h' },
  'low-memory': { low_memory: true }, '16bit-reduced': { storage: '16bit' }, '16bit-full': { storage: '16bit', isomorphic: false },
  compact: { storage: 'compact' }, 'compact-avg': { storage: 'compact_avg' }, 'f32-marginal': { bunching: { folded, method: 'marginal' } },
  'f32-separable': { bunching: { folded, method: 'separable' } }, 'f32-exact': { bunching: { folded, method: 'exact' } }, 'strategy16': { save_precision: 'strategy16' },
};
const write = (name, v) => writeFileSync(`${folder}/${name}.json`, JSON.stringify(v, null, 1) + '\n');
for (const [name, more] of Object.entries(spots)) {
  call('postflop_solve', { ...turn, ...more, save: `${name}.theta` });
  write(name, { op: 'postflop_load', args: { file: `${name}.theta` }, keys: ['game_value', 'exploitability', 'root'] });
}
call('postflop_solve', { ...turn, board: 'Ks7d2c5h9s', save: 'pio.cfr' });
write('pio', { op: 'postflop_load', args: { file: 'pio.cfr' }, keys: ['game_value', 'exploitability', 'root'] });
const river = (n, more) => ({ board: 'Kc Qd 7h 4s 2c', pot: 30, bets: { bet: [50] }, iterations: 40, threads: 1, ...more,
  players: [['A', 'KK,QQ'], ['B', 'AA,KJ'], ['C', 'TT,22'], ['D', '77,A5s']].slice(0, n).map(([name, range]) => ({ name, stack: 100, range })) });
for (const [name, args] of [['3way-f32', river(3, { compress: false })], ['3way-16bit', river(3, { compress: true })], ['3way-low-memory', river(3, { low_memory: true })], ['4way-f32', river(4, { compress: false })]]) {
  call('postflop_solve_multiway', { ...args, save: `${name}.theta` });
  write(name, { op: 'postflop_load_multiway', args: { file: `${name}.theta`, threads: 1, hand_evs: true }, keys: ['players', 'nodes', 'iterations'] });
}
const hand = { stacks: [1000, 1000], big_blind: 100, small_blind: 50, engine: 'monte_carlo', threads: 1, iterations: 3000 };
for (const ext of ['theta', 'hrcz']) {
  call('nash', { ...hand, save: `preflop.${ext}` });
  write(`preflop-${ext}`, { op: 'load', args: { path: `preflop.${ext}`, full: true }, keys: ['seats', 'start_equity', 'ev', 'iterations', 'nodes'] });
}
// What the writing program reads from each.
for (const name of [...Object.keys(spots), 'pio', '3way-f32', '3way-16bit', '3way-low-memory', '4way-f32', 'preflop-theta', 'preflop-hrcz']) {
  const about = JSON.parse(readFileSync(`${folder}/${name}.json`, 'utf8'));
  const out = call(about.op, about.args);
  write(name, { ...about, answer: Object.fromEntries(about.keys.map((k) => [k, out[k] ?? null])) });
}
