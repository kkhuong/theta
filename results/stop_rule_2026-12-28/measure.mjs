// What stopping by each player's mistake ("largest gain") costs against stopping by their average ("mean gain"), two players.
//
//   cargo build --release -p theta-cli
//   node results/stop_rule_2026-12-28/measure.mjs target/release/theta > rows.tsv        measure (about 10 minutes on 4 cores)
//   node results/stop_rule_2026-12-28/measure.mjs --table rows.tsv > table.md            the table
//
// 32 spots (11 flops, 11 turns, 10 rivers; chips, rake, ICM; f32 and 16 bits), each solved to 0.5 % and 0.3 % of the pot by both
// rules with everything else as a call of postflop_solve has it. Antes: none beyond the pot given (chips and rake do not depend on it).
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const WIDE = ['22+,A2s+,K7s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo', '22+,A2s+,K5s+,Q8s+,J8s+,T7s+,97s+,86s+,75s+,65s,54s,A5o+,K9o+,QTo+,JTo'];
const TIGHT = ['TT+,AQs+,AKo,A5s,A4s,KQs', 'JJ-66,AQs-ATs,KQs,KJs,QJs,JTs,T9s,98s,AQo'];
const POLAR = ['AA,KK,AKs,A5s-A2s,76s,65s,54s', 'QQ-88,AQs-AJs,KQs,QJs,JTs'];
const RANGES = { wide: WIDE, tight: TIGHT, polar: POLAR };
const icm = (behind, others, payouts) => ({ equity: { model: 'icm', payouts }, table: { stacks: behind, other_stacks: others }, bunching: 'none' });
const PAYS = {
  chips: () => ({}),
  rake: (pot) => ({ rake: { fraction: 0.05, cap: pot * 0.4 } }),
  // The final table of a tournament, the player in position covering or covered.
  icm: (pot, stack, k) => icm(k % 2 ? [stack + pot / 2, stack * 1.6 + pot / 2] : [stack * 1.6 + pot / 2, stack + pot / 2], [stack * 2.2, stack * 0.6], [50, 30, 20]),
};
const BOARDS = {
  flop: ['Kh7d2c', 'JsTs8h', '9c9d4h', 'AsQs5s', '6h5h4c', 'Qd8c3h', 'Ac7h6h', 'Ts6d2s', 'KdQh9c', '7c7s3d', 'As8d4c'],
  turn: ['Kh7d2c9s', 'JsTs8h2d', '9c9d4hKs', 'AsQs5s8d', '6h5h4cJd', 'Qd8c3hQs', 'Ac7h6h2h', 'Ts6d2sAh', 'KdQh9cTc', '7c7s3d5s', 'As8d4cTh'],
  river: ['Kh7d2c9s4h', 'JsTs8h2d7c', '9c9d4hKs2s', 'AsQs5s8d3h', '6h5h4cJd9d', 'Qd8c3hQs6c', 'Ac7h6h2h5d', 'Ts6d2sAhKc', 'KdQh9cTc2h', '7c7s3d5sAd'],
};
const BETS = { flop: { bet: '33,75', raise: '60' }, turn: { bet: '75', raise: '60' }, river: { bet: '75,125', raise: '60' } };

export function spots() {
  const out = [];
  let k = 0;
  for (const [street, boards] of Object.entries(BOARDS)) {
    for (const board of boards) {
      // Flops with the narrower ranges and one size, so that all of it takes minutes.
      const range = street === 'flop' ? ['tight', 'polar'][k % 2] : ['wide', 'tight', 'polar'][k % 3];
      const pay = ['chips', 'icm', 'rake', 'chips'][k % 4];
      const storage = k % 5 < 2 ? '16bit' : 'f32';
      const spr = [1.5, 3, 6, 10][(k * 7 + Math.floor(k / 4)) % 4];
      const pot = 1000; const stack = pot * spr;
      const from = ['flop', 'turn', 'river'].indexOf(street);
      const bets = Object.fromEntries(Object.entries(BETS).slice(from).map(([s, b]) => [s, street === 'flop' ? { bet: s === 'flop' ? '50' : '75', raise: s === 'flop' ? '60' : '' } : b]));
      out.push({ name: `${street} ${board} ${range} spr${spr} ${pay} ${storage}`, street, pay, storage,
        args: { board, pot, stack, oop_range: RANGES[range][0], ip_range: RANGES[range][1], bets, cap: 2, storage, device: 'cpu', max_iterations: 5000, ...PAYS[pay](pot, stack, k) } });
      k++;
    }
  }
  return out;
}

const RULES = ['mean gain', 'largest gain'];
const [program, file] = process.argv.slice(2);
if (program !== '--table') {
  console.log(['spot', 'street', 'pays', 'storage', 'target', 'rule', 'iterations', 'ms', 'oop_pct', 'ip_pct', 'converged'].join('\t'));
  for (const s of spots()) for (const accuracy of [0.5, 0.3]) for (const rule of RULES) {
    const text = execFileSync(program, ['--json', 'call', 'postflop_solve', JSON.stringify({ ...s.args, accuracy, accuracy_of: rule })], { env: { ...process.env, THETA_CACHE: 'off', THETA_TUNE: 'off' }, maxBuffer: 1 << 28 });
    const r = JSON.parse(text);
    const of = (g) => (g / r.pot_value) * 100;
    if (r.run.accuracy_of !== rule) throw new Error(`${s.name}: solved by ${r.run.accuracy_of}`);
    console.log([s.name, s.street, s.pay, s.storage, accuracy, rule, r.run.iterations, r.run.elapsed_ms, of(r.gain.oop).toFixed(4), of(r.gain.ip).toFixed(4), r.run.converged].join('\t'));
  }
} else {
  const [, ...lines] = readFileSync(file, 'utf8').trim().split('\n');
  const rows = lines.map((l) => { const [name, street, pay, storage, target, rule, it, ms, oop, ip, conv] = l.split('\t'); return { name, street, pay, storage, target, rule, it: +it, ms: +ms, gains: [+oop, +ip], conv: conv === 'true' }; });
  const pairs = rows.filter((r) => r.rule === RULES[0]).map((m) => ({ m, l: rows.find((r) => r.name === m.name && r.target === m.target && r.rule === RULES[1]) }));
  const sorted = (xs) => [...xs].sort((a, b) => a - b);
  const median = (xs) => { const s = sorted(xs); const n = s.length; return n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2; };
  const more = (x) => `${x >= 1 ? '+' : ''}${((x - 1) * 100).toFixed(0)} %`;
  const line = (title, ps) => {
    const it = ps.map((p) => p.l.it / p.m.it); const all = (k, w) => ps.reduce((a, p) => a + p[w][k], 0);
    // Time: of the solves that take 0.2 s or more; the short ones measure the machine.
    const long = ps.filter((p) => p.m.ms >= 200).map((p) => p.l.ms / p.m.ms);
    // How far apart the two players' mistakes are under the mean: the larger over the target.
    const worst = ps.map((p) => Math.max(...p.m.gains) / p.m.target); const apart = ps.map((p) => Math.abs(p.m.gains[0] - p.m.gains[1]));
    return `| ${title} | ${ps.length} | ${ps.filter((p) => p.l.it === p.m.it).length} | ${more(median(it))} | ${more(Math.max(...it))} | ${more(all('it', 'l') / all('it', 'm'))} | ${long.length ? `${more(median(long))} | ${more(Math.max(...long))}` : '- | -'} | ${median(apart).toFixed(2)} | ${Math.max(...apart).toFixed(2)} | ${median(worst).toFixed(2)}x | ${Math.max(...worst).toFixed(2)}x |`;
  };
  console.log('| Solves | Number | Same stop | Iterations, median | worst | in all | Time (solves of 0.2 s and more), median | worst | Mistakes apart by (% of the pot), median | worst | Larger mistake / target by the average, median | worst |');
  console.log('|---|---|---|---|---|---|---|---|---|---|---|---|');
  for (const t of ['0.5', '0.3']) {
    const at = pairs.filter((p) => p.m.target === t);
    console.log(line(`**to ${t} %**`, at));
    for (const [k, vs] of [['street', ['flop', 'turn', 'river']], ['pay', ['chips', 'rake', 'icm']], ['storage', ['f32', '16bit']]]) for (const v of vs) console.log(line(`${t} %, ${v}`, at.filter((p) => p.m[k] === v)));
  }
  const not = rows.filter((r) => !r.conv);
  console.log(`\nNot at the target after the most iterations: ${not.length ? not.map((r) => `${r.name} ${r.target} ${r.rule}`).join('; ') : 'none'}.`);
}
