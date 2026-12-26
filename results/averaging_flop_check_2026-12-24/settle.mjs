// Iterations a flop report spends per flop under t^2 and t^4: a report stops at its target only when the first decisions
// have settled (crates/theta-postflop/src/settle.rs), which watches the averages. Chip EV, pot 10, no ante (dead money).
//   THETA=path/to/theta node settle.mjs [POTS_BEHIND ...]     (default 1)
import { execFileSync } from 'node:child_process';

const flops = 'Ks7d2c QsJs7d 9s8d7h 8h8d3s 9s7s4s Ac6d5d AsKd8c Ah9h4c KcKd5h QhTd4s JcTc6d Th9d2s 7s6d5h 6h6c2d AsAd9h Kd8d3d Qc8h5s Jh7c3d Tc5c4h 9c4d2h 8s7c2c 5h4d3c 2h2d9s AcQd7h'.split(' ');
const ranges = [
  ['99-66,A9s-A7s,KTs,QTs,JTs,98s,KJo,87s', 'AA,KK,77,AKs,AQs,KQs,T9s,87s,AKo,ATs'],
  ['TT-55,ATs-A6s,KTs-K8s,QTs,J9s,T9s,98s,AJo', '22+,A2s+,K9s+,QTs+,JTs,T9s,AJo+,KQo'],
];
const env = { ...process.env, THETA_CACHE: 'off', THETA_TUNE: 'off' };
for (const pots of (process.argv.slice(2).length ? process.argv.slice(2) : ['1']).map(Number)) {
  for (const [i, [oop_range, ip_range]] of ranges.entries()) {
    const [t2, t4] = ['dcfr', 'dcfr-g4'].map((cfr_variant) => {
      const bets = { flop: { bet: '50', raise: '' }, turn: { bet: '75', raise: '' }, river: { bet: '', raise: '' } };
      const args = { spot: { pot: 10, stack: 10 * pots, oop_range, ip_range, bets, cap: 1, cfr_variant }, flops, why: false, threads: 2, device: 'cpu' };
      return JSON.parse(execFileSync(process.env.THETA ?? 'theta', ['--json', 'call', 'postflop_report', JSON.stringify(args)], { env, maxBuffer: 1e9 })).flops;
    });
    const sum = (rows) => rows.reduce((s, r) => s + r.iterations, 0);
    const count = (test) => t2.filter((r, k) => test(t4[k].iterations / r.iterations)).length;
    console.log(`${pots} pots, ranges ${i}: t^2 ${sum(t2)}, t^4 ${sum(t4)} iterations; over 10 % more ${count((x) => x > 1.1)}, over 10 % fewer ${count((x) => x < 0.9)} of ${t2.length}; unsettled ${t2.filter((r) => !r.settled).length} / ${t4.filter((r) => !r.settled).length}`);
    console.log('  ' + t2.map((r, k) => `${r.flop} ${r.iterations}/${t4[k].iterations}`).join(' '));
  }
}
