// The spots of the comparison, written for it. 100 chips = 1 big blind. Every size is one both programs read the same way:
// (Theta: an "a" anywhere in a street turns on the all-in as a bet, a raise and a lead there, so it stands in both lists.)
// a bet is % of the pot, a raise is % of the pot after the call, "a" is all-in. No donk bets, no all-in threshold.
const BB = '66-22,A9s-A2s,K9s-K4s,Q9s-Q6s,J9s-J7s,T8s+,97s+,86s+,75s+,65s,54s,AJo-A8o,KTo+,QTo+,JTo,T9o';
const BTN = '22+,A2s+,K6s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,54s,A7o+,KTo+,QTo+,JTo';
const BB3 = 'JJ+,TT:0.5,AQs+,AJs:0.6,KQs:0.7,A5s-A4s,KJs:0.3,QJs:0.3,AKo,AQo:0.6,KQo:0.25,76s:0.4,65s:0.4';
const BTN3 = 'JJ-66,QQ:0.4,AQs-ATs,AKs:0.3,KTs+,QTs+,JTs,T9s,98s,87s,76s,AQo,AJo:0.6,KQo:0.8';
const srp = { oop: BB, ip: BTN }, three = { oop: BB3, ip: BTN3 };
export const SPOTS = {
  river_srp:   { ...srp, board: 'Kd8s4c2h9s', pot: 1200, stack: 3400, river: ['33,75,125,a', '60,a'] },
  river_3bp:   { ...three, board: 'QsTd6d6h3c', pot: 3600, stack: 3400, river: ['25,50,a', '50,a'] },
  river_rake:  { ...srp, board: 'Kd8s4c2h9s', pot: 1200, stack: 3400, river: ['33,75,125,a', '60,a'], rake: [5, 300] },
  turn_srp:    { ...srp, board: 'Jh7d3cTs', pot: 900, stack: 3500, turn: ['33,75', '60'], river: ['50,100,a', '60,a'] },
  turn_3bp:    { ...three, board: 'AsTh5s8c', pot: 2400, stack: 3600, turn: ['33,75', '60'], river: ['33,75,a', 'a'] },
  turn_rake:   { ...srp, board: 'Jh7d3cTs', pot: 900, stack: 3500, turn: ['33,75', '60'], river: ['50,100,a', '60,a'], rake: [5, 300] },
  flop_dry:    { ...srp, board: 'Ks7d2c', pot: 550, stack: 3750, flop: ['33,75', '60'], turn: ['75', '60'], river: ['75', '60'] },
  flop_wet3bp: { ...three, board: 'JhTh6c', pot: 2000, stack: 3000, flop: ['33,75', '60'], turn: ['66,a', 'a'], river: ['66,a', 'a'] },
  flop_mono:   { ...srp, board: 'Qs8s3s', pot: 550, stack: 3750, flop: ['33,75', '60'], turn: ['75', '60'], river: ['75', '60'] },
};
export const STREETS = ['flop', 'turn', 'river'];
