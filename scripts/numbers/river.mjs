// A river solver of its own, to compare Theta's answers with: one bet size, no raises, exact card removal, CFR+.
export const R = '23456789TJQKA', SU = 'cdhs';
export const card = text => R.indexOf(text[0]) * 4 + SU.indexOf(text[1]);
export const name = c => R[c >> 2] + SU[c & 3];

/** Strength of five to seven cards: the larger number wins. */
export function strength(cards) {
  const ranks = [...R].map((_, r) => r).reverse(), count = Array(13).fill(0), suits = [0, 0, 0, 0];
  for (const c of cards) { count[c >> 2]++; suits[c & 3]++; }
  const straight = has => ranks.find(high => high >= 3 && [0, 1, 2, 3, 4].every(i => has(high - i < 0 ? 12 : high - i))) ?? -1;
  const number = (kind, kickers) => [...kickers, 0, 0, 0, 0, 0].slice(0, 5).reduce((sum, r) => sum * 13 + r, kind);
  const others = (n, ...used) => ranks.filter(r => count[r] && !used.includes(r)).slice(0, n);
  const [first, second] = ranks.filter(r => count[r]).sort((a, b) => count[b] - count[a] || b - a);

  const suit = suits.findIndex(n => n >= 5), flush = ranks.filter(r => suit >= 0 && cards.includes(r * 4 + suit));
  const straightFlush = straight(r => flush.includes(r));
  if (straightFlush >= 0) return number(8, [straightFlush]);
  if (count[first] == 4) return number(7, [first, ...others(1, first)]);
  if (count[first] == 3 && count[second] >= 2) return number(6, [first, second]);
  if (flush.length) return number(5, flush.slice(0, 5));
  if (straight(r => count[r]) >= 0) return number(4, [straight(r => count[r])]);
  if (count[first] == 3) return number(3, [first, ...others(2, first)]);
  if (count[first] == 2 && count[second] == 2) return number(2, [first, second, ...others(1, first, second)]);
  if (count[first] == 2) return number(1, [first, ...others(3, first)]);
  return number(0, others(5));
}

/**
 * What the pot is worth to each player, in chips, and how far from exact that can be.
 * oop, ip: hands as [[card, card], ...], each of weight 1. bet: the one bet size, in chips.
 */
export function solve(board, oop, ip, pot, bet, iterations = 3000) {
  const dead = board.map(card), live = hands => hands.filter(h => !h.some(c => dead.includes(c)));
  [oop, ip] = [live(oop), live(ip)];
  const made = hands => hands.map(h => strength([...h, ...dead])), [oopMade, ipMade] = [made(oop), made(ip)];
  // OOP's share of a showdown, hand against hand; null where the two share a card.
  const share = oop.map((a, i) => ip.map((b, j) => (a.some(c => b.includes(c)) ? null : oopMade[i] > ipMade[j] ? 1 : oopMade[i] < ipMade[j] ? 0 : 0.5)));
  const deals = share.flat().filter(s => s !== null).length;

  // The four decisions, each with the chance of its second action: OOP bets; IP bets after a check; OOP calls that bet; IP calls OOP's bet.
  const OOP_BETS = 0, IP_BETS = 1, OOP_CALLS = 2, IP_CALLS = 3, sizes = [oop.length, ip.length, oop.length, ip.length];
  const fresh = fill => sizes.map(n => new Float64Array(n).fill(fill));
  // For each decision and hand what its two actions earn against the other player's play, and OOP's value of the game.
  const walk = play => {
    const first = fresh(0), second = fresh(0);
    let value = 0;
    share.forEach((row, i) => row.forEach((s, j) => {
      if (s === null) return;
      const shown = s * pot, called = s * (pot + 2 * bet) - bet;
      const [bets, ipBets, calls, ipCalls] = [play[OOP_BETS][i], play[IP_BETS][j], play[OOP_CALLS][i], play[IP_CALLS][j]];
      const facingBet = calls * called, checked = (1 - ipBets) * shown + ipBets * facingBet, betting = (1 - ipCalls) * pot + ipCalls * called;
      first[OOP_BETS][i] += checked; second[OOP_BETS][i] += betting;
      second[OOP_CALLS][i] += ipBets * called;
      first[IP_BETS][j] += (1 - bets) * (pot - shown); second[IP_BETS][j] += (1 - bets) * (pot - facingBet);
      second[IP_CALLS][j] += bets * (pot - called);
      value += (1 - bets) * checked + bets * betting;
    }));
    return { first, second, value: value / deals };
  };

  const regret = [fresh(0), fresh(0)], sum = fresh(0), now = fresh(0.5);
  for (let t = 1; t <= iterations; t++) for (const mine of [[OOP_BETS, OOP_CALLS], [IP_BETS, IP_CALLS]]) {
    const { first, second } = walk(now);
    for (const d of mine) for (let h = 0; h < sizes[d]; h++) {
      const mean = first[d][h] * (1 - now[d][h]) + second[d][h] * now[d][h];
      const a = regret[0][d][h] = Math.max(0, regret[0][d][h] + first[d][h] - mean), b = regret[1][d][h] = Math.max(0, regret[1][d][h] + second[d][h] - mean);
      now[d][h] = a + b > 0 ? b / (a + b) : 0.5;
      sum[d][h] += t * now[d][h];
    }
  }
  const average = sum.map(row => row.map(x => x / (iterations * (iterations + 1) / 2))), { value } = walk(average);
  // The best answer to the average play, the last decision first.
  const best = order => {
    const play = average.map(row => row.slice());
    for (const d of order) { const { first, second } = walk(play); play[d].forEach((_, h) => { play[d][h] = second[d][h] > first[d][h] ? 1 : 0; }); }
    return walk(play).value;
  };
  return { oop: value, ip: pot - value, error: Math.max(best([OOP_CALLS, OOP_BETS]) - value, value - best([IP_BETS, IP_CALLS])) };
}
