// A four-player river with wide ranges: time and answer of both (CPU, 4 cores).
import { theta } from './river.mjs'; import { ask, done } from './gt.mjs';
const r = ['22+,A2s+,KTs+,QTs+,JTs,ATo+', '55+,A8s+,KTs+,QTs+,JTs,AJo+', '22+,A5s+,K9s+,Q9s+,J9s+,AJo+', '22+,A2s+,K9s+,T8s+,98s,ATo+'], row = { bet: '50,a', raise: 'a' };
await ask('/api/mw4/spot', { board: 'Qh9c5d2s7h', ranges: r, starting_pot: 30, stacks: [60, 15, 35, 20], sizes: [{ bet: '', raise: '' }, { bet: '', raise: '' }, row], allin_threshold: 100, max_raises: 10 });
await ask('/api/mw4/solve', { max_iterations: 50, target_exploit_pct: 0.0001 }); const s = await done('/api/mw4/status'); console.log('GTOpen', s.iteration, 'rounds', s.elapsed_secs.toFixed(2), 's', JSON.stringify(s.evs), s.exploit_pct);
const t = theta('postflop_solve_multiway', { board: 'Qh9c5d2s7h', pot: 30, players: r.map((range, i) => ({ name: 'ABCD'[i], stack: [60, 15, 35, 20][i], range })), bets: { bet: [50], raise: [], allin: true }, round_to: 0.01, iterations: 50, check_every: 50, target_exploitability: 0.0001, device: 'cpu', bunching: 'none', cache: false });
console.log('Theta', t.iterations, 'iterations', t.seconds.toFixed(2), 's', JSON.stringify(t.players.map(p => p.ev)), Math.max(...t.players.map(p => p.best_response_gain_pct_pot)), t.evaluator, t.action_nodes);
