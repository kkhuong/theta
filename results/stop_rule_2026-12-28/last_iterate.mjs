// The two stop rules in the storages without averages (low_memory, compact): their answer is the last iterate, whose accuracy goes up and down.
//
//   cargo build --release -p theta-cli
//   node results/stop_rule_2026-12-28/last_iterate.mjs target/release/theta > last_iterate.tsv
//   node results/stop_rule_2026-12-28/last_iterate.mjs --table last_iterate.tsv
//
// 12 spots of a full table's usual pots (3 flops, 5 turns, 4 rivers), 0.5 % of the pot, the operation's own limits and spike guard (on in these storages).
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

// BTN opens, BB calls (20 to 100bb); BB 3-bets, BTN calls. BB first. Pots in bb with a 1bb big blind ante.
const SRP = ['22-TT,A2s-AJs,K7s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A9o-AQo,KTo+,QTo+,JTo', '22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A7o+,K9o+,QTo+,JTo'];
const THREEBET = ['TT+,AQs+,AQo+,KQs,A5s-A3s,KJs,QJs,76s,65s', '22-JJ,AJs-ATs,AQs,KTs+,QTs+,JTs,T9s,98s,AQo,KQo'];
const RIVER = ['22-TT,A2s-AJs,K9s+,Q9s+,J9s+,T8s+,97s+,87s,76s,A9o-AQo,KJo+', '55+,A2s+,K9s+,Q9s+,J9s+,T9s,98s,87s,ATo+,KJo+,QJo'];
const SIZES = { flop: { bet: '33', raise: 'a' }, turn: { bet: '75', raise: 'a' }, river: { bet: '75', raise: 'a' } };
const FULL = { turn: { bet: '33,75', raise: '60' }, river: { bet: '33,75,125', raise: '60' } };
const spot = (board, [oop_range, ip_range], pot, stack, sizes) => ({ board, pot, stack, oop_range, ip_range, cap: 2,
  bets: Object.fromEntries(Object.entries(sizes).filter(([s]) => ['flop', 'turn', 'river'].indexOf(s) >= board.length / 2 - 3)) });
const SPOTS = [
  spot('Kh7d2c', THREEBET, 16, 32, SIZES), spot('Ts9s4d', THREEBET, 16, 32, SIZES), spot('QsQd6h', THREEBET, 16, 32, SIZES),
  spot('Kh7d2c9s', SRP, 8, 36, FULL), spot('JsTs5h2d', SRP, 8, 36, FULL), spot('Ac8c3d8h', SRP, 11, 15, FULL), spot('9h6h5cKd', THREEBET, 24, 28, FULL), spot('AsJd4c4h', THREEBET, 30, 75, FULL),
  spot('Kh7d2c9s4h', RIVER, 14, 33, FULL), spot('JsTs5h2dAc', RIVER, 20, 30, FULL), spot('9h6h5cKd2h', RIVER, 30, 80, FULL), spot('QdJd3s3c8h', RIVER, 12, 12, FULL),
];
const RULES = ['mean gain', 'largest gain'];
const [program, file] = process.argv.slice(2);
if (program !== '--table') {
  console.log(['board', 'pot', 'stack', 'storage', 'rule', 'iterations', 'ms', 'converged', 'average', 'larger', 'best_larger', 'best_at', 'flagged', 'looks_100_on', 'average_under', 'larger_under'].join('\t'));
  for (const s of SPOTS) for (const more of [{ low_memory: true }, { storage: 'compact' }]) for (const rule of RULES) {
    const out = execFileSync(program, ['--json', 'call', 'postflop_solve', JSON.stringify({ ...s, ...more, ante: 0, device: 'cpu', accuracy: 0.5, accuracy_of: rule })], { env: { ...process.env, THETA_CACHE: 'off', THETA_TUNE: 'off' }, maxBuffer: 1 << 28 });
    const r = JSON.parse(out); const c = r.run.checks;
    const best = c.reduce((a, b) => (b.largest_gain_pct < a.largest_gain_pct ? b : a));
    const late = c.filter((x) => x.iteration >= 100);
    console.log([s.board, s.pot, s.stack, more.storage || 'low_memory', rule, r.run.iterations, r.run.elapsed_ms, r.run.converged, r.exploitability_pct.toFixed(3), r.worst_gain.gain_pct.toFixed(3),
      best.largest_gain_pct.toFixed(3), best.iteration, r.run.accuracy_warning ? 'unstable' : '-', late.length, late.filter((x) => x.exploitability_pct <= 0.5).length, late.filter((x) => x.largest_gain_pct <= 0.5).length].join('\t'));
  }
} else {
  const [, ...lines] = readFileSync(file, 'utf8').trim().split('\n');
  const rows = lines.map((l) => { const [board, pot, stack, storage, rule, it, ms, conv, avg, larger, best, bestAt, flag] = l.split('\t'); return { board, pot, stack, storage, rule, it: +it, ms: +ms, conv: conv === 'true', avg: +avg, larger: +larger, best: +best, bestAt: +bestAt, flag }; });
  const cell = (r) => `${r.it}${r.conv ? '' : ' (limit)'}, ${(r.ms / 1000).toFixed(1)} s, ${r.avg.toFixed(2)} / ${r.larger.toFixed(2)}`;
  console.log('| Spot (pot, behind) | Storage | By the average: iterations, time, average / larger mistake % | By each player | Iterations more | Time more | Best look at the larger mistake (at) |');
  console.log('|---|---|---|---|---|---|---|');
  const pct = (x) => `${x >= 1 ? '+' : ''}${((x - 1) * 100).toFixed(0)} %`;
  for (const m of rows.filter((r) => r.rule === RULES[0])) {
    const l = rows.find((r) => r.board === m.board && r.storage === m.storage && r.rule === RULES[1]);
    console.log(`| ${m.board} (${m.pot}, ${m.stack}) | ${m.storage} | ${cell(m)} | ${cell(l)} | ${pct(l.it / m.it)} | ${pct(l.ms / m.ms)} | ${l.best.toFixed(2)} (${l.bestAt}) |`);
  }
}
