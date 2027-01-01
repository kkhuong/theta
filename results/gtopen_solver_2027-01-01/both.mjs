import { ask, done } from './gt.mjs'; import { run } from './river.mjs'; import { value, settle } from './rules.mjs';
export async function gtopen(g) {
  const n = g.players.length, list = (a, all) => a.map(x => x + '').concat(all ? ['a'] : []).join(','), row = { bet: list(g.bet ?? [50], true), raise: list(g.raise ?? [60], true) }, e = g.equity;
  const prizes = e && (e.model === 'satellite' ? Array(e.seats).fill(e.seat_value) : e.payouts), b = e?.bounty;
  const icm = e && { payouts: prizes, ...(g.others ? { others: g.others } : {}), ...(b ? { bounties: { seats: b.type === 'knockout' ? Array(n).fill(b.amount) : b.bounties, elsewhere: (g.others?.length ?? 0) * (b.amount ?? 0), paid: b.type === 'knockout' ? 1 : b.factor } } : {}), ...(n === 2 ? { behind: g.players.map(p => p.stack) } : {}) };
  const common = { board: g.board, starting_pot: g.pot, allin_threshold: 100, max_raises: 10, ...(g.rake ? { rake_pct: 100 * g.rake.fraction, rake_cap: g.rake.cap } : {}), ...(icm ? { icm } : {}) };
  const at = n === 4 ? '/api/mw4' : n === 3 ? '/api/mw' : '/api';
  if (n > 2) await ask(at + '/spot', { ...common, ranges: g.players.map(p => p.range), stacks: g.players.map(p => p.stack), sizes: [{ bet: '', raise: '' }, { bet: '', raise: '' }, row] });
  else await ask('/api/spot', { ...common, range_oop: g.players[0].range, range_ip: g.players[1].range, effective_stack: Math.min(...g.players.map(p => p.stack)), oop: [row, row, row].map(r => ({ ...r, donk: '' })), ip: [row, row, row].map(r => ({ ...r, donk: '' })) });
  await ask(at + '/solve', { max_iterations: 20000, target_exploit_pct: 0.003, ...(n === 3 ? { engine: 'cpu' } : {}) }); const st = await done(at + '/status'), nodes = [];
  const walk = async (steps, path) => { const v = await ask(at + '/node', { path: steps }); if (v.node_type !== 'action') return v; const tok = v.actions.map(a => a.kind === 'check' ? 'x' : a.kind === 'fold' ? 'f' : a.kind === 'call' ? 'c' : 'b' + a.amount), strategy = {};
    for (const h of v.players[v.player].hands) strategy[h.combo] = h.strategy; nodes.push({ path, player: g.players[v.player].name, actions: tok, strategy });
    for (let i = 0; i < tok.length; i++) if (v.next?.[i] !== 'terminal') await walk([...steps, { type: 'action', index: i }], path ? path + '-' + tok[i] : tok[i]); return v; };
  const root = await walk([], ''), ev = root.players.map(p => { let w = 0, s = 0; for (const h of p.hands) { const x = (h.reach ?? 1) * (h.valid ?? 0); w += x; s += x * (h.ev ?? 0); } return s / w; });
  return { st, nodes, players: ev.map((x, p) => ({ ev: x, best_response_gain: st.gaps?.[p] ?? st.exploit_pct * g.pot / 100 })) };
}
