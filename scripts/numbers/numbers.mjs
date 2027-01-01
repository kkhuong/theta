// Random small spots, each asked in several ways that must give the same numbers.
//   THETA_CACHE=off theta-website http --addr 127.0.0.1:PORT --root DIR
//   node numbers.mjs http://127.0.0.1:PORT SECONDS SEED
// One line of JSON for each difference, with the call that shows it; at the end how often each rule was tried and broken.
import { solve, strength, card, name, R, SU } from './river.mjs';

const [, , SERVER, SECONDS = '60', SEED = '1'] = process.argv;
let state = (+SEED * 2654435761) >>> 0 || 1;
const random = () => { state ^= state << 13; state >>>= 0; state ^= state >>> 17; state ^= state << 5; state >>>= 0; return state / 2 ** 32; };
const pick = list => list[Math.floor(random() * list.length)];
const some = (list, n) => { const rest = [...list], out = []; while (out.length < n) out.push(rest.splice(Math.floor(random() * rest.length), 1)[0]); return out; };

const call = async (operation, args) => {
  const answer = await fetch(`${SERVER}/api/${operation}`, { method: 'POST', body: JSON.stringify(args) }).then(r => r.json());
  if (answer.error) throw Error(`${operation}: ${answer.error}`);
  return answer.result;
};

const tried = {}, broken = {};
const same = (rule, a, b, limit, args) => {
  tried[rule] = (tried[rule] || 0) + 1;
  const difference = Math.max(...a.map((x, i) => Math.abs(x - b[i])));
  if (difference <= limit) return;
  broken[rule] = (broken[rule] || 0) + 1;
  console.log(JSON.stringify({ rule, difference, limit, a, b, args }));
};

const deck = [...Array(52).keys()].map(name);
const classes = [...R].flatMap((high, i) => [...R].slice(0, i + 1).flatMap((low, j) => (i == j ? [high + low] : [high + low + 's', high + low + 'o'])));
const combos = c => [...SU].flatMap(a => [...SU].filter(b => (c[0] == c[1] ? a < b : (c[2] == 's') == (a == b))).map(b => [card(c[0] + a), card(c[1] + b)]));
const otherSuits = text => text.replace(/([2-9TJQKA])([cdhs])/g, (_, r, s) => r + SU[(SU.indexOf(s) + 1) % 4]);
const sum = list => list.reduce((a, b) => a + b, 0);

/** Two players after the flop. */
async function twoPlayers() {
  const cards = pick([5, 5, 5, 4]), pot = pick([20, 60, 100, 137, 500]), stack = pot * pick([1, 2.5, 5]), bet = pick([33, 50, 75, 100, 150]);
  const ranges = [1, 2].map(() => some(classes, pick([6, 12, 25])));
  const street = { bet: bet + pick(['', ',a']), raise: pick(['', '60', 'a']) };
  const spot = {
    board: some(deck, cards).join(''), pot, stack, oop_range: ranges[0].join(), ip_range: ranges[1].join(), big_blind: 2, small_blind: 1, ante: 0,
    caps: { min_bet: 'none' }, bets: cards == 5 ? { river: street } : { turn: street, river: { bet: '75', raise: '' } }, accuracy: 0, max_iterations: 150, chip_unit: 1,
  };
  const ask = async (change = {}) => {
    const r = await call('postflop_solve', { ...spot, ...change });
    await call('postflop_close', { handle: r.handle });
    return { values: [r.game_value.oop, r.game_value.ip], open: r.gain.oop + r.gain.ip, first: r.root.actions.map(a => a.frequency), labels: r.root.actions.map(a => a.amount ?? 0) };
  };
  const base = await ask();
  same('two players: EVs add up to the pot', [sum(base.values)], [pot], pot * 1e-6, spot);
  for (const threads of [1, 2]) { const r = await ask({ threads }); same('two players: threads', [...r.values, ...r.first], [...base.values, ...base.first], 1e-9 * pot, { ...spot, threads }); }
  const suits = await ask({ board: otherSuits(spot.board) });
  same('two players: other suits', suits.values, base.values, 1e-5 * pot + base.open + suits.open, spot);
  const k = pick([2, 10, 100]), money = await ask({ pot: pot * k, stack: stack * k, big_blind: 2 * k, small_blind: k, chip_unit: k });
  same('two players: all money times k', money.values.map(v => v / k), base.values, 1e-5 * pot + base.open + money.open / k, { ...spot, k });
  same('two players: all money times k, the bets', money.labels.map(v => v / k), base.labels, 1e-6 * pot, { ...spot, k });
  const rake = { fraction: 0.05, cap: pot * pick([0.01, 10]) }, raked = sum((await ask({ rake })).values), least = Math.min(rake.cap, 0.05 * pot), most = Math.min(rake.cap, 0.05 * (pot + 2 * stack));
  same('two players: the rake is between its least and its most', [pot - raked], [Math.min(most, Math.max(least, pot - raked))], pot * 1e-6, { ...spot, rake });
  const file = `numbers-${SEED}.theta`, saved = await ask({ save: file }), opened = await call('postflop_load', { file });
  await call('postflop_close', { handle: opened.handle });
  same('two players: saved and opened', [opened.game_value.oop, opened.game_value.ip], saved.values, 0, spot);
  const amount = Math.round(bet / 100 * pot);
  if (cards == 5 && amount < stack * 0.6) {
    const simple = { ...spot, bets: { river: { bet: String(bet), raise: '' } }, accuracy: 0.02, max_iterations: 20000 };
    const theta = await call('postflop_solve', simple);
    await call('postflop_close', { handle: theta.handle });
    const size = theta.root.actions.map(a => a.amount).find(x => x > 0), [board, oop, ip] = [spot.board.match(/../g), ...ranges.map(r => r.flatMap(combos))];
    const mine = solve(board, oop, ip, pot, size, 800);
    same('two players: my own solver', [theta.game_value.oop, theta.game_value.ip], [mine.oop, mine.ip], mine.error + theta.gain.oop + theta.gain.ip + 1e-6 * pot, { ...simple, size });
  }
}

/** Three players on the river, with side pots. */
async function threePlayers() {
  const pot = pick([30, 90, 120]);
  const spot = {
    board: some(deck, 5).join(''), pot, players: ['A', 'B', 'C'].map(name => ({ name, stack: pot * pick([0.5, 1, 3]), range: some(classes, pick([4, 10])).join() })),
    bets: { bet: [pick([50, 100])], raise: [], allin: true }, iterations: 60, ante: 0, big_blind: 2, small_blind: 1,
  };
  const ask = async (change = {}) => { const r = await call('postflop_solve_multiway', { ...spot, ...change }); return { values: r.players.map(p => p.ev), open: sum(r.players.map(p => Math.abs(p.best_response_gain))) }; };
  const base = await ask();
  same('three players: EVs add up to the pot', [sum(base.values)], [pot], pot * 1e-5, spot);
  for (const threads of [1, 2]) same('three players: threads', (await ask({ threads })).values, base.values, pot * 1e-9, { ...spot, threads });
  same('three players: other suits', (await ask({ board: otherSuits(spot.board) })).values, base.values, pot * 1e-5 + base.open, spot);
  const k = pick([2, 10]), money = await ask({ pot: pot * k, players: spot.players.map(p => ({ ...p, stack: p.stack * k })), round_to: k, big_blind: 2 * k, small_blind: k });
  same('three players: all money times k', money.values.map(v => v / k), base.values, pot * 1e-5 + base.open + money.open / k, { ...spot, k });
  await call('postflop_solve_multiway', { ...spot, save: `numbers-${SEED}-three.theta` });
  same('three players: saved and opened', (await call('postflop_load_multiway', { file: `numbers-${SEED}-three.theta` })).players.map(p => p.ev), base.values, 0, spot);
}

/** All-in or fold before the flop. With three and more players 100 rounds leave more open than the gains say: hence the wider limit for money times 10. */
async function beforeTheFlop() {
  const n = pick([2, 3, 4]), prizes = [50, 30, 20].slice(0, n), icm = random() < 0.5;
  const hand = {
    stacks: Array.from({ length: n }, () => pick([300, 750, 1000, 1500, 2600])), big_blind: 100, small_blind: 50, ante: 10, ante_type: pick(['regular', 'bb_blind_first', 'bb_ante_first']),
    equity: icm ? { model: 'icm', payouts: prizes } : { model: 'chip_ev' }, iterations: 100,
  };
  const ask = async (change = {}) => { const r = await call('nash', { ...hand, ...change }); return { values: r.ev, first: r.nodes[0].actions.map(a => a.frequency), open: sum(r.exploitability) }; };
  const base = await ask(), all = icm ? sum(prizes) : sum(hand.stacks);
  same('before the flop: EVs add up', [sum(base.values)], [all], all * 1e-6, hand);
  for (const threads of [1, 2]) { const r = await ask({ threads }); same('before the flop: threads', [...r.values, ...r.first], [...base.values, ...base.first], all * 1e-9, { ...hand, threads }); }
  const k = pick([2, 10, 0.01]), money = await ask({ stacks: hand.stacks.map(s => s * k), big_blind: 100 * k, small_blind: 50 * k, ante: 10 * k });
  same('before the flop: all money times k (0.01: in big blinds)', money.values.map(v => (icm ? v : v / k)), base.values, all * (n > 2 ? 1e-4 : 1e-5) + base.open + money.open / (icm ? 1 : k), { ...hand, k });
  same('before the flop: saved and opened', (await ask({ save: `numbers-${SEED}-before.theta` }), await call('load', { path: `numbers-${SEED}-before.theta` })).ev, base.values, 0, hand);
}

/** Small questions with an answer of my own. */
async function counted() {
  const stacks = Array.from({ length: pick([2, 3, 5, 7]) }, () => pick([1, 250, 1000, 3300, 90000])), payouts = [50, 30, 20, 10, 5].slice(0, pick([1, 2, 3, 5])).slice(0, stacks.length);
  const mine = stacks.map(() => 0), finish = (left, chance, place) => left.forEach(i => {
    const p = chance * stacks[i] / sum(left.map(j => stacks[j])); mine[i] += p * payouts[place]; if (place + 1 < payouts.length) finish(left.filter(j => j != i), p, place + 1);
  });
  finish([...stacks.keys()], 1, 0);
  same('ICM: my own count', (await call('icm', { stacks, payouts })).equities, mine, 1e-9, { stacks, payouts });
  const nine = some(deck, 9), hands = [nine.slice(0, 7), [...nine.slice(0, 5), ...nine.slice(7)]], theirs = await Promise.all(hands.map(h => call('eval', { cards: h.join('') })));
  const ours = hands.map(h => strength(h.map(card)));
  same('which of two hands wins', [Math.sign(theirs[0].strength - theirs[1].strength)], [Math.sign(ours[0] - ours[1])], 0, hands);
}

const end = Date.now() + SECONDS * 1000, refused = {};
while (Date.now() < end) for (const test of [twoPlayers, threePlayers, beforeTheFlop, counted]) {
  try { await test(); } catch (e) { const text = e.message.replace(/"[^"]*"/g, '".."').replace(/\d+(\.\d+)?/g, '#').slice(0, 120); refused[text] = (refused[text] || 0) + 1; }
}
console.log(JSON.stringify({ tried, broken, refused }, null, 1));
