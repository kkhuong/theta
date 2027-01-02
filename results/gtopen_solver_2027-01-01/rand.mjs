import { check } from './ends.mjs';
let x = +process.argv[2] * 7919 + 13; const u = () => (x = (x * 1103515245 + 12345) % 2147483648) / 2147483648, pick = a => a[Math.floor(u() * a.length)];
const until = Date.now() + 1000 * +process.argv[3]; let k = 0;
while (Date.now() < until) { k++; const n = pick([2, 3, 3, 4, 4, 5]), stacks = Array.from({ length: n }, () => pick([30, 120, 150, 220, 250, 310, 400, 480, 600, 600, 900, 1500, 2500]));
  const anteType = pick(['regular', 'bb_blind_first', 'bb_ante_first']), ante = anteType === 'regular' ? pick([0, 12, 25]) : pick([50, 100]);
  const pay = pick([[50, 30, 20], [60, 40], [20, 20, 20, 20, 20], [40, 25, 15, 10, 10]]), b = pick([null, null, { type: 'knockout', amount: 9 }, { type: 'progressive', bounties: stacks.map(() => pick([5, 10, 40])), factor: 0.5 }]);
  const equity = pick([{ model: 'chip_ev' }, { model: 'chip_ev', rake: { fraction: 0.05, cap: 60, type: 'full' } }, { model: 'icm', payouts: pay, ...(b ? { bounty: b } : {}) }, { model: 'mtt_icm', payouts: pay, other_stacks: [700, 300, 1500], ...(b ? { bounty: b, other_bounty: 11 } : {}) }]);
  const tree = pick([{ type: 'push_fold' }, { type: 'simple', preflop_sizes: [pick(['2bb', '2.5bb', '3bb']), pick(['2.5x', '3x'])], allowed_flats_per_raise: [0, 0, 0, 0] }]);
  const h = { stacks, bb: 100, sb: 50, ante, anteType, equity, tree, straddle: n > 3 && u() < 0.15 ? 'single' : undefined };
  const log = console.log; let text = ''; console.log = t => text = t; check(`#${process.argv[2]}.${k}`, h); console.log = log;
  if (/NOT LEGAL|AT |REFUSED/.test(text) && !/^.*value [^ ]*e-3\b.*AT[^|]*stacks/.test(text)) console.log(text.slice(0, 420), JSON.stringify(h)); }
console.log('tried', k);
