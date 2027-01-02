// Four players, both programs on the CPU, turn by turn on a quiet machine: the same spots, sizes and number of iterations; what each could still gain at the end.
//   THETA=path GTP=port node four.mjs [RUNS] [spot,...]
import { theta } from './river.mjs'; import { ask, done } from './gt.mjs';
const wide = ['22+,A2s+,KTs+,QTs+,JTs,ATo+', '55+,A8s+,KTs+,QTs+,JTs,AJo+', '22+,A5s+,K9s+,Q9s+,J9s+,AJo+', '22+,A2s+,K9s+,T8s+,98s,ATo+'];
const mid = ['99+,AJs+,KQs', '77-TT,AQs,KJs,QJs', '55-88,ATs,QTs,JTs', '66-99,A5s,T9s,98s'], thin = ['AA,KQs', '99,AQs', '55,QJs', '88,ATs'];
const list = r => r.replace(/(\d)\1-(\w)\2/g, (_, a, b) => { const R = '23456789TJQKA'; let s = []; for (let i = R.indexOf(a); i <= R.indexOf(b); i++) s.push(R[i] + R[i]); return s.join(','); });
const spots = { river_wide: ['Qh9c5d2s7h', wide, 50], river_mid: ['Qh9c5d2s7h', mid, 100], river_thin: ['Qh9c5d2s7h', thin, 200], turn_mid: ['Qh9c5d2s', mid, 20], turn_thin: ['Qh9c5d2s', thin, 50], river_mid_prizes: ['Qh9c5d2s7h', mid, 20, { payouts: [50, 30, 20, 10] }] };
const stacks = [60, 15, 35, 20], runs = +(process.argv[2] ?? 3), only = process.argv[3]?.split(',');
for (const [name, [board, r0, its, prizes]] of Object.entries(spots)) { if (only && !only.includes(name)) continue; const r = r0.map(list), out = { GTOpen: [], Theta: [] }; let g, t;
  const off = { bet: '', raise: '' }, row = { bet: '50,a', raise: 'a' }, river = board.length === 10;
  for (let k = 0; k < runs; k++) {
    await ask('/api/mw4/spot', { board, ranges: r, starting_pot: 30, stacks, sizes: [off, river ? off : row, row], allin_threshold: 100, max_raises: 1, ...(prizes ? { icm: prizes } : {}) });
    await ask('/api/mw4/solve', { max_iterations: its, target_exploit_pct: 1e-6, check_every: its }); g = await done('/api/mw4/status'); out.GTOpen.push(g.elapsed_secs);
    try { t = theta('postflop_solve_multiway', { board, pot: 30, players: r.map((range, i) => ({ name: 'ABCD'[i], stack: stacks[i], range })), bets: { bet: [50], raise: [], allin: true }, cap: 2, round_to: 0.01, iterations: its, check_every: its, target_exploitability: 1e-6, device: 'cpu', bunching: 'none', cache: false, ...(prizes ? { equity: { model: 'icm', ...prizes } } : {}) }); out.Theta.push(t.seconds); } catch (e) { out.Theta.push(NaN); t = { error: e.message }; if (k === 0) console.log(name, 'Theta:', e.message.slice(0, 200)); break; } }
  const f = a => a.map(x => x.toFixed(3)).join(' '), mean = a => a.reduce((x, y) => x + y, 0) / a.length;
  console.log(`${name}: hands ${g.tree?.hands}; decisions ${g.tree?.action_nodes}/${t.action_nodes}; ${its} iterations; GTOpen ${f(out.GTOpen)} s, could gain ${g.exploit_pct.toFixed(3)} % on average; Theta ${f(out.Theta)} s, ${t.players ? (100 * mean(t.players.map(p => p.best_response_gain)) / 30).toFixed(3) + (prizes ? ' (prizes/30)' : ' %') : ''}`); }
