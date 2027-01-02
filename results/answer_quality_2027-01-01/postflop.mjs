// How much the answers after the flop still move between an accuracy and a far better one: the measurements behind the limits of the verdict.
//
//   node postflop.mjs http://127.0.0.1:8787/api [SPOT...] > postflop.tsv
//
// Each spot is solved to every accuracy of TARGETS from the start and compared, at decisions the hands often reach, with the solve to REFERENCE.
const [api, ...only] = process.argv.slice(2);
const TARGETS = [5, 2, 1, 0.5, 0.3, 0.2, 0.1, 0.03];
const REFERENCE = 0.01;
/** Decisions the betting comes to at least this often are "often", the others (down to 2 %) "seldom"; a row has the mean of its decisions. */
const OFTEN = 0.2;
const wide = { oop_range: '22+,A2s+,K9s+,QTs+,JTs,T9s,98s,ATo+,KJo+', ip_range: '22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,A8o+,KTo+,QTo+,JTo' };
const tight = { oop_range: 'QQ+,AKs,AKo,A5s,A4s,AQs,KQs,JJ:0.5,76s', ip_range: '77-QQ,AQs,AJs,KQs,QJs,JTs,AQo,T9s' };
const icm = (oop, ip, others, pot) => ({ equity: { model: 'icm', payouts: [50, 30, 20, 12, 8] }, table: { stacks: [oop, ip], other_stacks: others } });
const SPOTS = {
  turn_chips: { board: 'Ks7d2c8h', ...wide, pot: 6, stack: 30, bets: { turn: '50,100', river: '50,100' } },
  turn_deep: { board: 'Jh9h5h2c', ...wide, pot: 6, stack: 90, bets: { turn: '33,75', river: '75,150' } },
  river_chips: { board: 'QsJd6c3h2s', ...wide, pot: 20, stack: 50, bets: { river: '33,75,150' } },
  flop_chips: { board: 'Td6d3s', ...wide, pot: 6, stack: 15, bets: { flop: '33', turn: '75', river: '75' } },
  flop_3bet: { board: 'Ah8c4c', ...tight, pot: 18, stack: 24, bets: { flop: '33', turn: '60', river: 'allin' } },
  turn_icm: { board: 'Ks7d2c8h', ...wide, pot: 6, stack: 20, bets: { turn: '50,100', river: '50,100' }, ICM: [12, 30, 8] },
  river_icm: { board: 'QsJd6c3h2s', ...wide, pot: 12, stack: 24, bets: { river: '33,75,allin' }, ICM: [10, 40, 6] },
  flop_icm: { board: 'Ah8c4c', ...tight, pot: 12, stack: 18, bets: { flop: '33', turn: '60', river: 'allin' }, ICM: [15, 35, 9] },
};

async function call(op, args) {
  const answer = await (await fetch(`${api}/${op}`, { method: 'POST', body: JSON.stringify(args) })).json();
  if (answer.error) throw new Error(`${op}: ${answer.error}`);
  return answer.result;
}

/** A spot's hands at a decision: weight, strategy, EVs of each action in % of the pot the hand began with. */
async function decision(handle, line, pot) {
  const node = await call('postflop_node', { handle, line, hands: true });
  return { node, hands: new Map(node.hands.map((h) => [h.hand, { w: h.weight, s: h.strategy, ev: h.ev / pot * 100, a: h.action_ev.map((x) => x / pot * 100) }])) };
}

/** The decisions looked at, with how often the betting comes there: the first ones and the answers to each bet. */
async function lines(handle) {
  const out = [['', 1]];
  const next = (node, reach, wanted) => node.actions.filter((a) => a.frequency * reach > 0.02 && wanted.includes(a.action)).map((a) => [`${node.path}:${a.token}`, a.frequency * reach]);
  const root = await call('postflop_node', { handle, line: '' });
  for (const [line, reach] of next(root, 1, ['check', 'bet'])) {
    out.push([line, reach]);
    if (line.endsWith(':c')) out.push(...next(await call('postflop_node', { handle, line }), reach, ['bet']));
  }
  return out;
}

const quantile = (pairs, q) => {
  pairs.sort((a, b) => a[0] - b[0]);
  const all = pairs.reduce((s, p) => s + p[1], 0);
  let seen = 0;
  for (const [x, w] of pairs) if ((seen += w) >= q * all) return x;
  return 0;
};

/** Times the accuracy: a hand's better action is believed when it is better by more than this. How often that is wrong is counted for each. */
const BANDS = [0, 1, 3, 5, 10];

function compare(now, best, gain) {
  const actions = best.node.actions.length;
  const range = Math.max(...best.node.actions.map((a, i) => Math.abs(a.frequency - now.node.actions[i].frequency))) * 100;
  const [play, ev, gap] = [[], [], []];
  let flipped = 0, weight = 0, mixed = 0;
  const wrong = BANDS.map(() => 0);
  for (const [hand, b] of best.hands) {
    const n = now.hands.get(hand);
    if (!n || b.w < 0.01) continue;
    weight += b.w;
    const apart = b.s.reduce((s, x, i) => s + Math.abs(x - n.s[i]), 0) / 2 * 100;
    play.push([apart, b.w]);
    mixed += apart * b.w;
    ev.push([Math.abs(b.ev - n.ev), b.w]);
    const order = [...b.a.keys()].sort((x, y) => b.a[y] - b.a[x]);
    if (actions > 1) gap.push([Math.abs((b.a[order[0]] - b.a[order[1]]) - (n.a[order[0]] - n.a[order[1]])), b.w]);
    const mine = [...n.a.keys()].sort((x, y) => n.a[y] - n.a[x]);
    BANDS.forEach((band, k) => { if (n.a[mine[0]] - n.a[mine[1]] > band * gain && b.a[mine[0]] < b.a[mine[1]] - REFERENCE) wrong[k] += b.w; });
    if (b.s[n.s.indexOf(Math.max(...n.s))] < 0.05) flipped += b.w;
  }
  return [range, mixed / weight, quantile(play, 0.95), quantile(ev, 0.5), quantile(ev, 0.95), quantile(gap, 0.5), quantile(gap, 0.95), flipped / weight * 100, ...wrong.map((x) => x / weight * 100)];
}

console.log(['spot', 'comes', 'decisions', 'target', 'reached', 'seconds', 'range_freq_pp', 'hand_freq_pp', 'hand_freq_p95', 'ev_p50', 'ev_p95', 'gap_p50', 'gap_p95', 'main_action_wrong_pct', ...BANDS.map((b) => `wrong_beyond_${b}x`)].join('\t'));
for (const [name, { ICM, ...given }] of Object.entries(SPOTS)) {
  if (only.length && !only.includes(name)) continue;
  const spot = { ...given, ...(ICM ? icm(given.stack, given.stack, ICM, given.pot) : {}), small_blind: 0.5, big_blind: 1, chip_unit: 0.01, bunching: 'none', max_iterations: 20000 };
  const solve = async (accuracy) => call('postflop_solve', { ...spot, accuracy, handle: `q_${name}_${accuracy}` });
  const ref = await solve(REFERENCE);
  const pot = ref.pot_value;
  const where = await lines(ref.handle);
  const best = [];
  for (const [line] of where) best.push(await decision(ref.handle, line, pot));
  for (const target of TARGETS) {
    const r = await solve(target);
    const rows = [];
    for (const [i, [line, reach]] of where.entries()) rows.push([reach, compare(await decision(r.handle, line, pot), best[i], r.worst_gain.gain_pct)]);
    for (const [often, some] of [['often', rows.filter((x) => x[0] >= OFTEN)], ['seldom', rows.filter((x) => x[0] < OFTEN)]]) {
      if (!some.length) continue;
      const mean = some[0][1].map((_, k) => some.reduce((sum, x) => sum + x[1][k], 0) / some.length);
      console.log([name, often, some.length, target, r.worst_gain.gain_pct.toFixed(3), (r.run.elapsed_ms / 1000).toFixed(1), ...mean.map((x) => x.toFixed(2))].join('\t'));
    }
    await call('postflop_close', { handle: r.handle });
  }
  await call('postflop_close', { handle: ref.handle });
}
