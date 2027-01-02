// Push or fold in both programs; EVs in bb of the change from the start of the hand.
import { ask, done } from './gt.mjs'; import { execFileSync } from 'node:child_process';
const T = a => { try { return JSON.parse(execFileSync(process.env.THETA, ['--json', 'call', 'nash', JSON.stringify(a)], { encoding: 'utf8', maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'pipe'] })); } catch (e) { throw new Error('Theta: ' + String(e.stdout).slice(0, 200)); } };
const names = { 2: ['SB', 'BB'], 3: ['BTN', 'SB', 'BB'], 4: ['CO', 'BTN', 'SB', 'BB'], 6: ['LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'], 8: ['UTG', 'UTG1', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'], 9: ['UTG', 'UTG1', 'UTG2', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'] };
// h.stacks: bb after the antes, before the blinds (GTOpen's way); h.bbAnte on top
export async function one(name, h) {
  const n = h.stacks.length, e = h.equity, pos = names[n], b = e?.bounty, out = [];
  const th = T({ stacks: h.stacks.map((s, i) => s + (h.ante ?? 0) + (i === n - 1 ? h.bbAnte ?? 0 : 0)), big_blind: 1, small_blind: 0.5, ante: h.bbAnte || h.ante || 0, ante_type: h.bbAnte ? 'bb_blind_first' : 'regular', equity: e ?? { model: 'chip_ev' }, tree: { type: 'push_fold' }, iterations: h.it ?? 3000, full: true, cache: false });
  const chips = h.stacks.reduce((a, x) => a + x, 0) + (h.bbAnte ?? 0) + n * (h.ante ?? 0) + (e?.other_stacks ?? []).reduce((a, x) => a + x, 0), players = n + (e?.other_stacks?.length ?? 0);
  const prizes = e?.payouts ? e.payouts.slice(0, players).reduce((a, x) => a + x, 0) + (b ? (b.type === 'knockout' ? players * b.amount : b.bounties.reduce((a, x) => a + x, 0) + (e.other_stacks?.length ?? 0) * (e.other_bounty ?? 0)) : 0) : 0;
  const icm = e?.payouts && { payouts: e.payouts, field: e.other_stacks ?? [], ...(b ? { bounties: { seats: b.type === 'knockout' ? Array(n).fill(b.amount) : b.bounties, elsewhere: (e.other_stacks?.length ?? 0) * (b.type === 'knockout' ? b.amount : e.other_bounty ?? 0), paid: b.type === 'knockout' ? 1 : b.factor } } : {}) };
  await ask('/api/preflop/spot', { positions: pos, stack: Math.max(...h.stacks), stacks: h.stacks, posts: pos.map((_, i) => i === n - 1 ? 1 : i === n - 2 ? 0.5 : 0), ante: h.ante ?? 0, bb_ante: h.bbAnte ?? 0, limp: false, open_raises: [], raise_mults: [], max_raises: 8, add_allin: true, allin_threshold: 1, card_removal: true, folded_cards: true, ...(icm ? { icm } : {}), ...(e?.rake ? { rake_pct: 100 * e.rake.fraction, rake_cap: e.rake.cap, no_flop_no_drop: e.rake.type === 'no_flop_no_drop' } : {}) });
  await ask('/api/preflop/solve', { iterations: h.it ?? 3000, target_gap: 0.0005 }); const st = await done('/api/preflop/status');
  // first in: everybody before folds
  let steps = []; const lines = [];
  for (let i = 0; i < n - 1; i++) { const v = await ask('/api/preflop/node', { path: steps }), p = '[' + Array(i).fill('F').join(', ') + ']', t = th.nodes.find(x => x.path === p); if (!t) break;
    const g = v.actions.filter(a => a.kind !== 'fold').reduce((a, x) => a + x.freq, 0), tt = t.actions.filter(a => a.action !== 'F').reduce((a, x) => a + x.frequency, 0);
    let call = ''; if (i === n - 2) { const w = await ask('/api/preflop/node', { path: [...steps, v.actions.findIndex(a => a.kind === 'jam')] }), c = w.actions.filter(a => a.kind !== 'fold').reduce((a, x) => a + x.freq, 0), jam = t.actions.find(a => a.action[0] === 'R'), u = th.nodes.find(x => x.path === p.replace(']', (i ? ', ' : '') + jam?.action + ']')); call = `, BB calls ${(100 * c).toFixed(1)}/${(100 * (u?.actions.filter(a => a.action !== 'F').reduce((a, x) => a + x.frequency, 0) ?? NaN)).toFixed(1)}`; }
    lines.push(`${pos[i]} ${(100 * g).toFixed(1)}/${(100 * tt).toFixed(1)}${call}`); steps = [...steps, v.actions.findIndex(a => a.kind === 'fold')]; }
  const unit = prizes ? chips / prizes : 1, ev = th.ev.map((x, i) => (x - (prizes ? th.start_equity[i] : th.start_equity[i])) * unit);
  console.log(`${name}\n   first in, GTOpen/Theta %: ${lines.join('; ')}\n   EV bb GTOpen ${st.evs.map(x => x.toFixed(3))}\n   EV bb Theta  ${ev.map(x => x.toFixed(3))}   gains GTOpen ${st.gap_total.toFixed(4)} Theta ${(Math.max(...th.exploitability) * unit).toFixed(4)}`);
  return { th, st };
}
const icm = (payouts, more) => ({ model: 'icm', payouts, ...more });
export const spots = {
 P1: ['three stacks, side pot', { stacks: [5, 12, 20], bbAnte: 1 }],
 P2: ['the same, prizes', { stacks: [5, 12, 20], bbAnte: 1, equity: icm([50, 30, 20]) }],
 P3: ['knockout bounty', { stacks: [7, 15, 11], equity: icm([50, 30, 0], { bounty: { type: 'knockout', amount: 12 } }) }],
 P4: ['progressive bounty', { stacks: [7, 15, 11], equity: icm([50, 30, 20], { bounty: { type: 'progressive', bounties: [10, 25, 5], factor: 0.5 } }) }],
 P5: ['big blind with 0.5 behind', { stacks: [10, 15, 1.5], bbAnte: 0, equity: icm([50, 30, 20]) }],
 P6: ['bubble: two paid of three', { stacks: [10, 10, 10], equity: icm([50, 50]) }],
 P7: ['rake 5 %, cap 1', { stacks: [5, 12, 20], equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 1, type: 'full' } } }],
 R1: ['final table, eight with 10 bb', { stacks: Array(8).fill(10), bbAnte: 1, equity: icm([30, 20, 14, 11, 9, 7, 5, 4]), it: 1500 }],
 R2: ['final table, mixed stacks', { stacks: [22, 9, 14, 31, 6, 12, 18, 10], bbAnte: 1, equity: icm([30, 20, 14, 11, 9, 7, 5, 4]), it: 1500 }],
 R3: ['bubble of a field: six here, twelve elsewhere, 15 paid', { stacks: [12, 8, 20, 10, 15, 6], bbAnte: 1, equity: { model: 'mtt_icm', payouts: [20, 14, 11, 9, 7, 6, 5, 5, 4, 4, 3, 3, 3, 3, 3], other_stacks: [10, 10, 10, 10, 15, 15, 15, 15, 25, 25, 25, 25] }, it: 1500 }],
 R4: ['progressive bounty, six here', { stacks: [12, 8, 20, 10, 15, 6], bbAnte: 1, equity: { model: 'mtt_icm', payouts: [20, 14, 11, 9, 7, 6, 5, 5], other_stacks: [10, 10, 15, 15], bounty: { type: 'progressive', bounties: [5, 5, 12, 5, 8, 5], factor: 0.5 }, other_bounty: 6 }, it: 1500 }],
};
if (process.argv[1].endsWith('pre.mjs')) for (const [k, [n, h]] of Object.entries(spots)) if (!process.argv[2] || process.argv[2].split(',').includes(k)) try { await one(k + ' ' + n, h); } catch (e) { console.log(k, n, e.message.slice(0, 300)); }
