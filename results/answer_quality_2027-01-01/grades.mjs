// How often a play is called a mistake that is none: node grades.mjs http://127.0.0.1:PORT/api
// Every hand at every decision the betting comes to at least 2 % of the time, each of its actions as the play, but for those the solve itself mixes in (as the grades do,
// theta-preflop/src/grade.rs). Called a mistake: its loss is over `times` the gain of the decision. Hands count by how often they are held there. None in truth: in a solve 20 times as exact it loses under 0.05 % of the pot there, or the exact solve mixes it in.
const api = process.argv[2];
const wide = { oop_range: '22+,A2s+,K9s+,QTs+,JTs,T9s,98s,ATo+,KJo+', ip_range: '22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,A8o+,KTo+,QTo+,JTo' };
const tight = { oop_range: 'QQ+,AKs,AKo,A5s,A4s,AQs,KQs,JJ:0.5,76s', ip_range: '77-QQ,AQs,AJs,KQs,QJs,JTs,AQo,T9s' };
const size = (b) => ({ flop: { bet: b, raise: '60' }, turn: { bet: b, raise: '60' }, river: { bet: b, raise: '60' } });
const SPOTS = {
  river: { ...wide, board: 'Kh8d3c5s9h', pot: 10, stack: 30, bets: size('33, 75') },
  river_icm: { ...wide, board: 'QsTd6c3h2d', pot: 10, stack: 25, bets: size('33, 75'), equity: { model: 'icm', payouts: [50, 30, 20] }, table: { stacks: [25, 25], other_stacks: [30] } },
  turn: { ...wide, board: 'Kh8d3c5s', pot: 6, stack: 30, bets: size('50') },
  flop: { ...tight, board: 'Ts8h3d', pot: 12, stack: 30, bets: size('50') },
};
const call = async (op, args) => {
  const a = await (await fetch(`${api}/${op}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) })).json();
  if (a.error) throw new Error(`${op}: ${a.error}`);
  return a.result;
};
const TIMES = [0, 1, 2, 3, 5, 10];
const MIXED = 0.05;
async function read(handle, lines) {
  const at = new Map();
  for (const line of lines) {
    const n = await call('postflop_node', { handle, line, hands: true });
    at.set(n.path, n);
  }
  return at;
}
async function common(handle) {
  const found = [''];
  const seen = [['', 1]];
  while (seen.length) {
    const [path, reach] = seen.pop();
    const n = await call('postflop_node', { handle, line: path });
    if (n.type !== 'decision') continue;
    if (path) found.push(path);
    for (const a of n.actions) if (reach * a.frequency >= 0.02) seen.push([`${n.path}:${a.token}`, reach * a.frequency]);
  }
  return found;
}
console.log(['spot', 'target', 'decisions', 'plays', ...TIMES.flatMap((t) => [`called_over_${t}x`, `wrongly_pct_over_${t}x`])].join('\t'));
for (const [name, spot] of Object.entries(SPOTS)) {
  for (const target of [2, 0.5, 0.2, 0.1, 0.05]) {
    const args = { ...spot, small_blind: 0.5, big_blind: 1, ante: 0, bunching: 'none', max_iterations: 20000, cache: false };
    await call('postflop_solve', { ...args, handle: 'best', accuracy: Math.max(target / 20, 0.005) });
    const lines = await common('best');
    const best = await read('best', lines);
    await call('postflop_close', { handle: 'best' });
    await call('postflop_solve', { ...args, handle: 'now', accuracy: target });
    const now = await read('now', lines);
    await call('postflop_close', { handle: 'now' });
    const tally = TIMES.map(() => [0, 0]);
    let plays = 0;
    for (const [path, n] of now) {
      const truth = new Map(best.get(path).hands.map((h) => [h.hand, h]));
      const pot = n.quality.about_equal_ev / 3 / (n.quality.gain.pct / 100);
      for (const h of n.hands) {
        const b = truth.get(h.hand);
        if (!(h.weight > 0) || !b?.action_ev || !h.action_ev) continue;
        const [mine, real] = [Math.max(...h.action_ev), Math.max(...b.action_ev)];
        h.action_ev.forEach((ev, i) => {
          const [said, lost] = [mine - ev, real - b.action_ev[i]];
          if (h.strategy[i] >= MIXED) return;
          plays += h.weight;
          TIMES.forEach((t, k) => {
            if (!(said > (t * n.quality.gain.pct / 100) * pot && said > 0)) return;
            tally[k][0] += h.weight;
            if (lost < 0.0005 * pot || b.strategy[i] >= MIXED) tally[k][1] += h.weight;
          });
        });
      }
    }
    console.log([name, target, now.size, Math.round(plays), ...tally.flatMap(([c, w]) => [Math.round(c), (100 * w / Math.max(1, c)).toFixed(2)])].join('\t'));
  }
}
