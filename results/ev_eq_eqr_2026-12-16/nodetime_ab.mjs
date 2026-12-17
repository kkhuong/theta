// A/B: the same flop spot solved on two theta-servers (base, new); postflop_node calls alternate
// between them (which goes first alternates), REPS per node and hands setting; medians.
//   node nodetime_ab.mjs http://127.0.0.1:8811 http://127.0.0.1:8812 [reps] [icm]
const [A, B] = [process.argv[2], process.argv[3]].map((x) => x.replace(/\/$/, ''));
const reps = Number(process.argv[4] || 40);
const icm = process.argv[5] === 'icm';
async function call(base, op, args) {
  const r = await fetch(`${base}/api/${op}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) });
  const j = await r.json();
  if (!r.ok || j.error) throw new Error(`${op}: ${JSON.stringify(j).slice(0, 300)}`);
  return j;
}
const spot = {
  board: 'Kh7d2c', pot: 5.5, stack: 97.5,
  oop_range: 'AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,65s,54s,AKo-ATo,KQo-KJo,QJo',
  ip_range: 'QQ-22,AKs-A2s,KQs-K8s,QJs-Q8s,JTs-J8s,T9s,T8s,98s,87s,76s,65s,54s,AKo-A9o,KQo-KTo,QJo-QTo,JTo',
  bets: { flop: { bet: '33', raise: '' }, turn: { bet: '75', raise: '' }, river: { bet: '75', raise: '' } }, cap: 1,
  accuracy: 1, max_iterations: 150, threads: 4, handle: 'timing',
};
if (icm) { spot.equity = { model: 'icm', payouts: [50, 30, 20] }; spot.table = { other_stacks: [150] }; }
for (const s of [A, B]) await call(s, 'postflop_solve', spot);
const lines = { 'flop root': '', 'turn': 'check, check, 5s', 'river': 'check, check, 5s, check, check, 9h' };
const med = (a) => { const s = [...a].sort((x, y) => x - y); return s[s.length >> 1]; };
console.log(`${icm ? 'ICM' : 'chip EV'}: medians of ${reps} (ms), base vs new`);
for (const [name, line] of Object.entries(lines)) {
  for (const hands of [false, true]) {
    const t = { [A]: [], [B]: [] };
    for (const s of [A, B]) await call(s, 'postflop_node', { handle: 'timing', line, hands });
    for (let i = 0; i < reps; i++) {
      for (const s of i % 2 ? [B, A] : [A, B]) { const t0 = process.hrtime.bigint(); await call(s, 'postflop_node', { handle: 'timing', line, hands }); t[s].push(Number(process.hrtime.bigint() - t0) / 1e6); }
    }
    const a = med(t[A]); const b = med(t[B]);
    console.log(`${name.padEnd(9)} hands=${String(hands).padEnd(5)} base ${a.toFixed(2).padStart(8)}  new ${b.toFixed(2).padStart(8)}  ${(((b / a) - 1) * 100).toFixed(1)}%`);
  }
}
for (const s of [A, B]) await call(s, 'postflop_close', { handle: 'timing' });
