import { check } from './ends.mjs';
const icm = payouts => ({ model: 'icm', payouts }), base = { bb: 100, sb: 50 };
const spots = [
['1 three stacks, side pot, chips', { ...base, stacks: [500, 1200, 2000], ante: 100, anteType: 'bb_blind_first' }],
['2 the same, prizes 50/30/20', { ...base, stacks: [500, 1200, 2000], ante: 100, anteType: 'bb_blind_first', equity: icm([50, 30, 20]) }],
['3 two out at once, equal and unequal', { ...base, stacks: [600, 600, 2000], equity: icm([50, 30, 10]) }],
['4 knockout bounty, covered and covering', { ...base, stacks: [700, 1500, 1100], equity: { ...icm([50, 30, 0]), bounty: { type: 'knockout', amount: 12 } } }],
['5 progressive bounty', { ...base, stacks: [700, 1500, 1100, 900], equity: { ...icm([50, 30, 20]), bounty: { type: 'progressive', bounties: [10, 25, 5, 40], factor: 0.5 } } }],
['6 a paid place for everybody, equal prizes', { ...base, stacks: [700, 1500, 1100], equity: icm([20, 20, 20]) }],
['7 big blind with 0.5bb left after the blind', { ...base, stacks: [1000, 1500, 150], ante: 100, anteType: 'bb_blind_first', equity: icm([50, 30, 20]) }],
['8 the same, ante first', { ...base, stacks: [1000, 1500, 150], ante: 100, anteType: 'bb_ante_first', equity: icm([50, 30, 20]) }],
['9 everybody antes, one short of it', { ...base, stacks: [1000, 10, 900, 1500], ante: 25 }],
['10 small blind all-in for less than it', { ...base, stacks: [1000, 30, 900] }],
['11 exactly 1bb on the button', { ...base, stacks: [100, 900, 900], ante: 0 }],
['12 straddle, short straddler', { ...base, stacks: [150, 900, 900, 1200], straddle: 'single' }],
['13 button straddle', { ...base, stacks: [800, 900, 900, 1200], straddle: 'button' }],
['14 satellite, two seats', { ...base, stacks: [700, 1500, 300], equity: { model: 'satellite', seats: 2, seat_value: 100 } }],
['15 a field outside the table', { ...base, stacks: [700, 1500, 300], equity: { model: 'mtt_icm', payouts: [40, 25, 15, 10, 5], other_stacks: [900, 2000, 400, 400, 1300] } }],
['16 field and bounties', { ...base, stacks: [700, 1500, 300], equity: { model: 'mtt_icm', payouts: [40, 25, 15, 10, 5], other_stacks: [900, 2000, 400], bounty: { type: 'progressive', bounties: [10, 25, 5], factor: 0.5 }, other_bounty: 12 } }],
['17 rake 5%, cap 1bb', { ...base, stacks: [500, 1200, 2000], equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 100, type: 'full' } } }],
['18 heads-up, unequal', { ...base, stacks: [640, 1360], ante: 100, anteType: 'bb_blind_first', equity: icm([65, 35]) }],
['19 splash', { ...base, stacks: [500, 1200, 2000], splash: 300 }],
['20 double straddle', { ...base, stacks: [800, 900, 300, 1200, 700], straddle: 'double' }],
];
for (const [n, h] of spots) check(n, h);
