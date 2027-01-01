import { run } from './river.mjs';
const A = 'AA,KQs,JTs', B = '99,AQs,KJs', C = '55,QJs,T8s', D = '88,ATs,K9s', b = 'Qh9c5d2s7h', P = (...x) => x.map(([stack, range, invested], i) => ({ name: 'ABCD'[i], stack, range, ...(invested === undefined ? {} : { invested }) })), icm = (payouts, more) => ({ model: 'icm', payouts, ...more });
const spots = {
 'R1 all-in for less than a raise': { board: b, pot: 30, players: P([100, A], [22, B], [100, C]), bet: [50], raise: [60] },
 'R2 a player all-in before the board': { board: b, pot: 30, players: P([50, A, 12], [0, B, 6], [50, C, 12]) },
 'R3 the same with prizes': { board: b, pot: 30, players: P([50, A, 12], [0, B, 6], [30, C, 12]), equity: icm([50, 30, 20]) },
 'R4 three stacks, prizes': { board: b, pot: 30, players: P([60, A], [15, B], [35, C]), equity: icm([50, 30, 20]) },
 'R5 knockout bounty': { board: b, pot: 30, players: P([60, A], [15, B], [35, C]), equity: icm([50, 30, 20], { bounty: { type: 'knockout', amount: 15 } }) },
 'R6 progressive bounty': { board: b, pot: 30, players: P([60, A], [15, B], [35, C]), equity: icm([50, 30, 20], { bounty: { type: 'progressive', bounties: [5, 40, 10], factor: 0.5 } }) },
 'R7 half a blind behind': { board: b, pot: 30, players: P([60, A], [0.5, B], [35, C]) },
 'R8 rake with a cap and side pots': { board: b, pot: 30, players: P([60, A], [15, B], [35, C]), rake: { fraction: 0.05, cap: 3 } },
 'R9 two all-in before the board for different amounts': { board: b, pot: 24, players: P([40, A, 10], [0, B, 4], [0, C, 10]), equity: icm([50, 30, 20]) },
 'R10 four players': { board: b, pot: 30, players: P([60, 'AA,KQs'], [15, '99,AQs'], [35, '55,QJs'], [20, '88,ATs']) },
 'R11 four players, prizes, a bounty': { board: b, pot: 32, players: P([60, 'AA,KQs'], [15, '99,AQs'], [35, '55,QJs'], [20, '88,ATs']), equity: icm([50, 30, 20], { bounty: { type: 'knockout', amount: 10 } }) },
 'R12 two players, prizes, two others': { board: b, pot: 30, players: P([60, A], [40, C]), equity: icm([50, 30, 20]), others: [10, 80] },
 'R13 everybody has a paid place': { board: b, pot: 30, players: P([60, A], [15, B], [35, C]), equity: icm([40, 30, 30]) },
 'R14 two out at once who began alike': { board: b, pot: 30, players: P([60, A], [15, B], [15, C]), equity: icm([50, 40, 10]) },
 'R15 satellite, two seats': { board: b, pot: 30, players: P([60, A], [15, B], [35, C]), equity: { model: 'satellite', seats: 2, seat_value: 100 } },
};
for (const [n, g] of Object.entries(spots)) if (!process.argv[2] || n.startsWith(process.argv[2] + ' ')) { try { run(n, g); } catch (e) { console.log(n, 'FAILED', e.stack.slice(0, 400)); } }
