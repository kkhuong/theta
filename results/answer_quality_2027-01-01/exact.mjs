// The enumerated preflop engine: how far its answers still are from a far better solve at each number of iterations, beside the gain it reports.
//
//   node exact.mjs http://127.0.0.1:8787/api > exact.tsv
const [api] = process.argv.slice(2);
const ITERATIONS = [10, 30, 100, 300, 1000];
const REFERENCE = 5000;
const table = (stacks, payouts) => ({ stacks, small_blind: 0.5, big_blind: 1, ante: 1, ante_type: 'bb_ante_first', ...(payouts ? { equity: { model: 'icm', payouts } } : {}) });
const raises = { tree: { type: 'general' } };
const only = process.argv.slice(3);
const SPOTS = {
  hu10: table([10, 10]),
  hu25r: { ...table([25, 25]), ...raises },
  p3r: { ...table([20, 20, 20]), ...raises },
  p6: table([12, 12, 12, 12, 12, 12]),
  ft3: table([12, 20, 15], [50, 30, 20]),
  ft6: table([18, 12.5, 25, 14, 21, 16.5], [50, 32, 22, 16, 12.5, 10]),
};
async function nash(args) {
  const a = await (await fetch(`${api}/nash`, { method: 'POST', body: JSON.stringify({ ...args, full: true, detail: ['evs', 'reach'] }) })).json();
  if (a.error) throw new Error(a.error);
  return a.result;
}
console.log(['spot', 'iterations', 'gain_pct', 'range_freq_pp', 'hand_freq_pp'].join('\t'));
for (const [name, spot] of Object.entries(SPOTS)) {
  if (only.length && !only.includes(name)) continue;
  const best = await nash({ ...spot, iterations: REFERENCE });
  // The blinds and the ante in the unit of the EVs: chips, or their share of the prizes of the players there.
  const prizes = spot.equity ? spot.equity.payouts.slice(0, spot.stacks.length).reduce((s, x) => s + x, 0) / spot.stacks.reduce((s, x) => s + x, 0) : 1;
  const pot = 2.5 * prizes;
  for (const iterations of ITERATIONS) {
    const now = await nash({ ...spot, iterations });
    let [range, hand] = [0, 0];
    for (const [i, b] of best.nodes.entries()) {
      const n = now.nodes[i];
      if (b.type !== 'decision' || !(parseFloat(b.reached) >= 1 || b.reached == null || b.reached >= 0.01)) continue;
      range = Math.max(range, ...b.actions.map((a, k) => Math.abs(a.frequency - n.actions[k].frequency) * 100));
      const reach = b.reach;
      const all = reach.reduce((s, x) => s + x, 0);
      hand = Math.max(hand, reach.reduce((s, w, c) => s + w * b.actions.reduce((t, a, k) => t + Math.abs(a.strategy[c] - n.actions[k].strategy[c]), 0) / 2, 0) / all * 100);
    }
    console.log([name, iterations, (Math.max(...now.exploitability) / pot * 100).toFixed(4), range.toFixed(2), hand.toFixed(2)].join('\t'));
  }
}
