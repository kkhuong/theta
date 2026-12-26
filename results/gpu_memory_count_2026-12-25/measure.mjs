// What a GPU run is said to need (`estimate.gpu`) against the process's peak footprint, on a Mac:
//   node results/gpu_memory_count_2026-12-25/measure.mjs target/release/theta [only: a part of a name] | tee -a mac.txt
// (Bunching: the charts' folds of an 8-max table at 20 bb, the button against the big blind; a river and the turns only, exact bunching on a flop takes gigabytes of matrices.)
// Each tree is solved for a few checks with device gpu_only, one process each; what does not fit the memory limit is refused before the solve, with its number.
import { spawn, spawnSync } from 'node:child_process';
const [theta, only = ''] = process.argv.slice(2);
if (!theta) throw new Error('which theta?');
const OOP = '99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o';
const IP = '22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo';
const ALL = '22+,A2s+,A2o+,K2s+,K2o+,Q2s+,Q2o+,J2s+,J2o+,T2s+,T2o+,92s+,92o+,82s+,82o+,72s+,72o+,62s+,62o+,52s+,52o+,42s+,42o+,32s,32o';
const street = (bet) => ({ bet, raise: '60' });
const tree = (board, stack, bet, cap, more) => ({ board, pot: 610, stack, oop_range: OOP, ip_range: IP, cap, bets: { flop: street(bet), turn: street(bet), river: street(bet) }, accuracy: 0, max_iterations: 20, check_every: 10, cache: false, ...more });
const trees = [
  ['river', tree('Kh7d2c5s9h', 9670, '33,75', 3)],
  ['turn', tree('Kh7d2c5s', 9670, '33,75', 3)],
  ['two-tone turn', tree('Kh7h2c5s', 9670, '33,75', 3)],
  // Every hand and few chips: the showdown tables weigh most beside such a tree.
  ['15bb Kh7d2c, every hand, 1 size, cap 1', { ...tree('Kh7d2c', 1170, '50', 1), oop_range: ALL, ip_range: ALL }],
  ['40bb KhTh4c, 2 sizes, cap 2', tree('KhTh4c', 3670, '33,75', 2)],
  ['100bb Kh7d2c, 1 size, cap 2', tree('Kh7d2c', 9670, '50', 2)],
  ['100bb Kh7d2c, 1 size, cap 3', tree('Kh7d2c', 9670, '50', 3)],
  ['40bb Kh7d2c, 2 sizes, cap 2', tree('Kh7d2c', 3670, '33,75', 2)],
  ['100bb Kh7d2c, 2 sizes, cap 2', tree('Kh7d2c', 9670, '33,75', 2)],
  ['100bb Kh7d2c, 2 sizes, cap 3', tree('Kh7d2c', 9670, '33,75', 3)],
];
const storages = [['f32', { storage: 'f32' }], ['16bit', { storage: '16bit' }], ['low memory', { low_memory: true }], ['compact', { storage: 'compact' }]];
// The whole machine's memory in use (wired, anonymous, compressed): a footprint leaves out most of the rows the GPU alone writes in place.
const used = () => {
  const s = spawnSync('vm_stat').stdout?.toString() ?? '';
  const page = Number(/page size of (\d+)/.exec(s)?.[1]);
  return ['Pages wired down', 'Anonymous pages', 'Pages occupied by compressor'].reduce((n, k) => n + Number(new RegExp(`${k}:\\s+(\\d+)`).exec(s)?.[1]), 0) * page;
};
const call = (args, timed) => new Promise((done) => {
  const cmd = [theta, '--no-tune', '--json', 'call', 'postflop_solve', JSON.stringify(args)];
  const before = timed ? used() : 0;
  let most = before, out = '', err = '';
  const p = timed ? spawn('/usr/bin/time', ['-l', ...cmd]) : spawn(cmd[0], cmd.slice(1));
  const look = timed && setInterval(() => { most = Math.max(most, used()); }, 100);
  p.stdout.on('data', (d) => { out += d; });
  p.stderr.on('data', (d) => { err += d; });
  p.on('close', () => {
    clearInterval(look);
    let json = null;
    try { json = JSON.parse(out); } catch { /* an error: said below */ }
    done({ json, err, before, most, peak: Number(/(\d+)\s+peak memory footprint/.exec(err)?.[1] ?? NaN) });
  });
});
const mb = (x) => Math.round(x / 1e6);
console.log('| tree | storage asked | storage that ran | kernel | tree MB | said MB | footprint MB | machine before, most MB | more by the machine | the larger / said |\n|---|---|---|---|---|---|---|---|---|---|');
const folded = (method) => ({ storage: 'f32', bunching: { default: '8max', in_pot: ['BTN', 'BB'], depth_bb: 20, method } });
const rows = trees.flatMap(([name, args]) => [...storages, ...(args.board.length > 6 ? [['f32, bunching marginal', folded('marginal')], ['f32, bunching exact', folded('exact')]] : [])].map(([storage, s]) => [name, args, storage, s]));
for (const [name, args, storage, s] of rows) {
  if (!`${name}, ${storage}`.includes(only)) continue;
  const a = { ...args, ...s, device: 'gpu_only' };
  const e = (await call({ ...a, device: 'gpu', estimate_only: true })).json?.estimate;
  const said = e?.gpu?.memory_bytes;
  const r = await call(a, true);
  const run = r.json?.run;
  const largest = Math.max(r.peak, r.most - r.before);
  const flag = largest > said ? ' **over**' : '';
  const ran = run ? `${run.estimate?.storage}${run.estimate?.low_memory && run.estimate?.storage === 'f32' ? ', no sums' : ''} | ${run.gpu_kernel} | ${mb(e.memory_bytes)} | ${mb(said)} | ${mb(r.peak)} | ${mb(r.before)}, ${mb(r.most)} | ${mb(r.most - r.before)} | ${(largest / said).toFixed(2)}${flag}` : `${e?.storage} | not run | ${mb(e?.memory_bytes)} | ${mb(said)} | | | | ${(r.err + JSON.stringify(r.json)).split('\n').find((l) => /MB|refused|rror/.test(l))?.slice(0, 200)}`;
  console.log(`| ${name} | ${storage} | ${ran} |`);
}
