// The spots the checker solves. Chips are big blinds. Heads-up pots, one big-blind ante of 1bb paid by the BB on top of
// the blinds (dead money in the pot), the SB folded (0.5bb dead) where it is not in the hand; no rake.
//   srp100: BTN opens to 2.2, BB calls. Pot 2.2 + 2.2 + 0.5 + 1 = 5.9, behind 96.8 (BB: 100 - 1 - 2.2).
//   srp20:  the same with 20bb stacks: pot 5.9, behind 16.8.
//   3bp100: BTN opens to 2.2, BB 3-bets to 9, BTN calls. Pot 19.5, behind 90.
export const POTS = { srp100: { pot: 5.9, stack: 96.8 }, srp20: { pot: 5.9, stack: 16.8 }, '3bp100': { pot: 19.5, stack: 90 } };

// Made-up ranges of the usual shapes (no outside data): `wide` single-raised, `narrow` 3-bet pot.
export const RANGES = {
  wide: {
    oop: 'JJ-22:0.8,AJs-A2s,KQs-K5s,QJs-Q7s,JTs-J7s,T9s-T7s,98s-96s,87s-85s,76s,75s,65s,54s,AJo-A7o,KQo-KTo,QJo,QTo,JTo,T9o:0.5',
    ip: 'AA-22,AKs-A2s,KQs-K6s,QJs-Q8s,JTs-J8s,T9s,T8s,98s,97s,87s,76s,65s,54s,AKo-A8o,KQo-KTo,QJo,JTo:0.5',
  },
  narrow: { oop: 'AA-TT,AKs-ATs,A5s,A4s,KQs,KJs,QJs,JTs,T9s,76s:0.5,AKo,AQo,KQo:0.5', ip: 'QQ-66,AQs-ATs,KQs-KTs,QJs,QTs,JTs,T9s,98s,87s,AQo,KQo:0.7' },
};
const ONE = { bet: '66', raise: '100' };
const bets = (f, t = '75', r = '75') => ({ flop: { bet: f, raise: '100' }, turn: { bet: t, raise: '' }, river: { bet: r, raise: '' } });

const flop = (board, texture, ranges, pot, extra = {}) => ({ street: 'flop', board, texture, ranges, pot, bets: bets(pot === '3bp100' ? '33' : '50'), cap: 2, accuracy: 1, max_iterations: 150, ...extra });
const turn = (board, texture, ranges, pot, extra = {}) => ({ street: 'turn', board, texture, ranges, pot, bets: { turn: ONE, river: { bet: '75', raise: '' } }, cap: 2, accuracy: 0.5, max_iterations: 400, ...extra });
const river = (board, texture, ranges, pot) => ({ street: 'river', board, texture, ranges, pot, bets: { river: { bet: '33,100', raise: '100' } }, cap: 3, accuracy: 0.2, max_iterations: 800 });

export const SPOTS = [
  flop('Ks7h2d', 'dry rainbow, K-high', 'narrow', 'srp100'),
  flop('As8d3c', 'dry rainbow, ace-high', 'wide', 'srp20'),
  flop('9h5c2d', 'nine-high rainbow', 'narrow', 'srp20'),
  flop('8s7d6c', 'low connected rainbow', 'narrow', 'srp100'),
  flop('9s8s6d', 'connected two-tone', 'wide', 'srp20'),
  flop('AhKh5c', 'two-tone, ace-high', 'narrow', '3bp100'),
  flop('Qs7s2s', 'monotone', 'narrow', '3bp100'),
  flop('JhTh9h', 'monotone, connected', 'narrow', 'srp20', { recompute: true }),
  flop('JsJd4c', 'paired rainbow', 'narrow', 'srp100', { recompute: true }),
  flop('Tc5d5s', 'paired, low pair', 'wide', 'srp20'),
  flop('8h8d3h', 'paired two-tone', 'narrow', '3bp100', { recompute: true }),
  flop('7s7h7d', 'trips', 'narrow', 'srp20'),
  turn('Ks7h2d9c', 'rainbow, brick', 'narrow', 'srp100', { recompute: true }),
  turn('Tc5d5s2h', 'paired rainbow', 'narrow', 'srp20', { recompute: true }),
  turn('Ah9h4c2s', 'two-tone flop, brick', 'narrow', '3bp100', { recompute: true }),
  turn('8s7d6c2h', 'low connected rainbow', 'wide', 'srp20'),
  turn('Qs7s2s9d', 'monotone flop', 'wide', 'srp100'),
  turn('9s8s6d6h', 'connected, turn pairs', 'wide', 'srp20'),
  turn('KhQhJdTd', 'four to a straight, two flush draws', 'narrow', 'srp100'),
  river('Ks9d5c2h2d', 'rainbow runout, river pairs', 'wide', 'srp100'),
  river('As8d3cJhQh', 'ace-high, no flush', 'wide', 'srp20'),
  river('9h5c2d3s8c', 'nine-high', 'wide', 'srp100'),
  river('8s7d6cKh5s', 'four to a straight', 'wide', 'srp20'),
  river('Qs7s2s9d4s', 'four to a flush', 'wide', 'srp100'),
  river('AhKh5cTh2d', 'flush came in', 'narrow', '3bp100'),
  river('JsJd4c4hAs', 'two pair on the board', 'wide', 'srp20'),
  river('7s7h7dKcQd', 'trips on the board', 'narrow', '3bp100'),
  river('9h8d7c6s5h', 'a straight on the board', 'wide', 'srp20'),
  river('KdQd7d3d2d', 'a flush on the board', 'wide', '3bp100'),
];
