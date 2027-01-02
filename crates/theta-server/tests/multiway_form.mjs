// Run by tests/multiway_form.rs: the 3-way page's model (web/app/js/multiwaymodel.js, multiwaysettings.js) without a page.
//
//   node tests/multiway_form.mjs WEB_APP_JS_DIR             the checks
//   node tests/multiway_form.mjs WEB_APP_JS_DIR --cases     JSON: what the form sends (multiway_form.rs solves it)
//   node tests/multiway_form.mjs WEB_APP_JS_DIR --again F   F: [spot]: opened, the request to solve again
//   node tests/multiway_form.mjs WEB_APP_JS_DIR --names F   F: [{ spot, node }]: opened, its first decision locked, the request to solve again
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, mode, file] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const M = await load('multiwaymodel.js');
const S = await load('multiwaysettings.js');
const A = await load('advancedmodel.js');
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const refuses = (name, run, arg, says) => { try { run(); bad.push(`${name}: not refused`); } catch (e) { if (e.arg !== arg || !e.message.includes(says)) bad.push(`${name}: ${e.arg}: ${e.message}`); } };
const done = () => { if (bad.length) { console.error(bad.join('\n')); process.exit(1); } console.log('ok'); process.exit(0); };

const PLAYERS = [{ pos: 'BB', stack: 20, range: 'AA,KQs,QJs,76s,99', put: '' }, { pos: 'CO', stack: 25, range: 'KK,AKs,JTs,A5s', put: '' }, { pos: 'BTN', stack: 30, range: '77,AQs,T9s,KJs', put: '' }];
const BASE = { board: 'Kh7d2c5s9h', pot: 9, players: PLAYERS, bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', '100'] }, cap: 2, iterations: 150, bunching: 'none' };
const form = (x) => M.spotForm(null, { ...BASE, ...x });
const TABLE = '12, 25, 30, 25.5, 20'; // HJ CO BTN SB BB
const RIVER = { river: { bet: '75,a', raise: '100' } };
const api = (x, seats = null) => ({
  board: 'Kh7d2c5s9h', pot: 9, players: PLAYERS.map((p, i) => ({ name: p.pos, stack: p.stack, range: p.range, ...(seats ? { seat: seats[i] } : {}) })), bets: RIVER, cap: 2, round_to: 0.01, iterations: 150, bunching: 'none', small_blind: 0.5, big_blind: 1, ...x,
});
// The game's own chips at 2,500/5,000 and $1/$3, typed in chips and in big blinds: one question; nodelocks by the names their bets have there.
{
  const U = await load('amounts.js');
  const lock = { line: 'x-b33750', player: 'BTN', strategy: { f: '77', c: 'AQs', b101250: 'T9s,KJs' } };
  const at = (amounts, blinds, k, more = {}) => {
    const f = form({ amounts });
    U.setBlinds(f, blinds);
    const by = (x) => U.kept(f, amounts === 'chips' ? x * k : (x * k) / blinds.bigBlind);
    Object.assign(f, { pot: by(9), rake: 5, rakeCap: by(1), maxBet: by(10) }, more);
    f.players.forEach((p, i) => { p.stack = by(PLAYERS[i].stack); });
    return f;
  };
  const [chips, bb] = ['chips', 'bb'].map((x) => M.requestOf(at(x, { sb: 2500, bigBlind: 5000 }, 5000, { locks: [lock] })));
  eq('3-way in chips', [chips.pot, chips.players.map((p) => p.stack), chips.round_to, chips.rake.cap, chips.caps, chips.small_blind, chips.big_blind, chips.locks], [45000, [100000, 125000, 150000], 50, 5000, { max_bet: 50000 }, 2500, 5000, [lock]]);
  eq('typed in big blinds: the same question', bb, chips);
  const [dollars, inBb] = ['chips', 'bb'].map((x) => M.requestOf(at(x, { sb: 1, bigBlind: 3 }, 3, { roundTo: 1 })));
  eq('$1/$3', [dollars.pot, dollars.players.map((p) => p.stack), dollars.round_to, dollars.small_blind, dollars.big_blind], [27, [60, 75, 90], 1, 1, 3]);
  eq('$1/$3 in bb', inBb, dollars);
  const back = M.requestFields(chips).fields;
  eq('read back', [back.pot, back.players.map((p) => p.stack), back.locks, back.bigBlind, back.sb, back.amounts], [45000, [100000, 125000, 150000], [lock], 5000, 2500, 'chips']);
  // Another big blind after the nodelock was made: the chips stay, its line with them.
  const f = Object.assign(M.spotForm(null, back), { chipsTyped: true });
  U.setBlinds(f, { sb: 5000, bigBlind: 10000 });
  eq('the chips and the nodelock stay', [f.pot, f.locks], [45000, [lock]]);
}
const table = { table_stacks: [12, 25, 30, 25.5, 20] };
const pays = { payouts: [50, 30, 20] };
const MODELS = {
  'chip EV': [{}, api({})],
  'chip EV, rake and a cap': [{ rake: 5, rakeCap: 1, maxBet: 10 }, api({ rake: { fraction: 0.05, cap: 1 }, caps: { max_bet: 10 } })],
  'bunching': [{ bunching: 'auto', folded: { default: '8max', in_pot: ['CO', 'BTN', 'BB'], depth_bb: 25 } }, api({ bunching: { default: '8max', in_pot: ['CO', 'BTN', 'BB'], depth_bb: 25 } })],
  'ICM': [{ model: 'icm', payouts: '50, 30, 20', table: TABLE }, api({ equity: { model: 'icm', ...pays }, ...table }, [4, 1, 2])],
  'tournament ICM': [{ model: 'icm', payouts: '50, 30, 20', table: TABLE, fieldStacks: '10, 33.5, 60' }, api({ equity: { model: 'mtt_icm', ...pays, other_stacks: [10, 33.5, 60] }, ...table }, [4, 1, 2])],
  'progressive KO': [{ model: 'icm', payouts: '50, 30, 20', table: TABLE, bountyMode: 'pko', bounties: '1, 2, 3, 4, 5' }, api({ equity: { model: 'icm', ...pays, bounty: { type: 'progressive', bounties: [1, 2, 3, 4, 5], factor: 0.5 } }, ...table }, [4, 1, 2])],
  'satellite': [{ model: 'satellite', satSeats: 2, table: TABLE }, api({ equity: { model: 'satellite', seats: 2, seat_value: 1 }, ...table }, [4, 1, 2])],
  'FGS': [{ model: 'fgs', payouts: '50, 30, 20', table: TABLE, ante: 1, anteType: 'bb_blind_first', fgsDepth: 1 }, api({ equity: { model: 'fgs', ...pays, depth: 1 }, ...table, ante: 1, ante_type: 'bb_blind_first' }, [4, 1, 2])],
};
const LOCK = { line: 'x', player: 'CO', strategy: { x: 'AA-22,AK,JT,A5', 'b6.75': 'KK' } };

if (mode === '--cases') {
  const cases = Object.entries(MODELS).map(([name, [f, a]]) => ({ name, form: M.requestOf(form(f)), api: a }));
  cases.push({ name: 'nodelock', form: M.requestOf(form({ locks: [LOCK] })), api: api({ locks: [LOCK] }) });
  // Each setting alone, on a turn (a street to come) and a river; `forced` with the form's reasons ignored.
  const VALUES = { allinThreshold: 300, commitFlop: 65, commitTurn: 15, commitRiver: 15, maxBet: 5, maxBetTotal: 12, maxRaises: 0, increment: 2, minBet: 4, roundTo: 1, spikeGrace: 10, memoryMb: 4000, samples: 500 };
  const values = (s) => (s.kind === 'select' ? s.options.map((o) => o[0]).filter((v) => String(v) !== String(s.def)) : s.kind === 'grid' ? [{ '0bet': { river: '50' }, '2raise': { river: '60' } }] : [VALUES[s.key]]);
  const open = S.MULTIWAY_SETTINGS.map((s) => ({ ...s, off: null, colOff: {}, rowOff: null }));
  const settings = [];
  for (const [where, base] of [['river', {}], ['turn', { board: 'Kh7d2c5s', bets: { ...BASE.bets, turn: ['66', ''], river: ['66', ''] }, cap: 1, iterations: 50 }]]) {
    settings.push({ name: where, args: M.requestOf(form(base)) });
    for (const s of S.MULTIWAY_SETTINGS) for (const v of values(s)) {
      const f = form({ ...base, [s.key]: v });
      const why = A.reasonOff(s, f);
      const args = M.requestOf(f);
      settings.push({ name: `${where}: ${s.key}=${JSON.stringify(v)}`, args, ...(why ? { why, forced: A.sendSettings(open, M.settle(structuredClone(f)), structuredClone(args)) } : {}) });
    }
  }
  writeFileSync(1, JSON.stringify({ cases, settings }));
  process.exit(0);
}
if (mode === '--seats') {
  // Which seat each position of a form has, and the order the form puts the players in: held to the engine's.
  const { POSITIONS, seatOf } = await load('positions.js');
  const all = [];
  for (let n = 2; n <= 9; n++) for (const dead of n > 2 ? [false, true] : [false]) {
    const at = POSITIONS.map((pos) => [pos, seatOf(pos, n, dead)]).filter((x) => x[1] >= 0 && !(n === 2 && x[0] === 'BTN'));
    const order = n > 2 ? M.settle({ model: 'chip', players: at.map(([pos]) => ({ pos })) }).live.map((p) => at.find((x) => x[0] === p)[1]) : null;
    all.push({ n, dead, at, order });
  }
  writeFileSync(1, JSON.stringify(all));
  process.exit(0);
}
if (mode === '--again') {
  // Files' calls ([spot]) opened in the form and asked again.
  writeFileSync(1, JSON.stringify(JSON.parse(readFileSync(file, 'utf8')).map((spot) => M.requestOf(M.spotForm(null, M.requestFields(spot).fields)))));
  process.exit(0);
}

if (mode === '--names') {
  // Files whose players are not called by their positions: [{ spot, node }] as the server answers them. Opened, locked, asked again.
  writeFileSync(1, JSON.stringify(JSON.parse(readFileSync(file, 'utf8')).map(({ spot, node }) => {
    const f = M.spotForm(null, M.requestFields(spot).fields);
    const n = M.multiwayNode(node, { board: spot.board, pot: spot.pot, players: spot.players.map((p) => ({ pos: p.name, stack: p.stack })) });
    f.locks.push({ line: node.path, player: n.actor, strategy: M.strategyRanges(n) });
    return { args: M.requestOf(f), actor: n.actor, other: n.other };
  })));
  process.exit(0);
}

for (const [name, [f, a]] of Object.entries(MODELS)) {
  const sent = M.requestOf(form(f));
  const { by_default: _, method: __, ...bunching } = typeof sent.bunching === 'object' ? sent.bunching : {};
  const { seats: where, ...rest } = sent;
  eq(`${name}: seats`, [where.in_pot, where.players], [['BB', 'CO', 'BTN'], f.table ? 5 : undefined]);
  eq(`${name}: sent`, { ...rest, bunching: typeof sent.bunching === 'object' ? bunching : sent.bunching }, a);
  const again = M.requestFields(sent);
  eq(`${name}: opened`, [again.note, M.requestOf(M.spotForm(null, again.fields))], [null, sent]);
}
// The order they act in after the flop, whatever order they were entered in; swapping positions keeps it.
eq('order', M.settle(structuredClone({ ...M.DEFAULT_FORM, players: ['BTN', 'U7', 'SB', 'BB'].map((pos) => ({ pos, stack: 10, range: 'AA' })) })).live, ['SB', 'BB', 'U7', 'BTN']);
const P = await load('postflopform.js');
eq('a fresh form knows the folds', [P.asksFolds(M.freshForm()), P.foldsText(M.freshForm()), P.foldArgs(M.freshForm()).seats.in_pot], [false, 'Folded: U8 U7 LJ HJ SB. 8-max charts, 25bb', ['BB', 'CO', 'BTN']]);
// A range from a preflop solve brings its seat, and the line's folds once the line's players are the pot's.
const taken = form({});
const line3 = { live: ['CO', 'BTN', 'SB'], folds: { folded: [{ seat: 'BB', range: '72o' }] } };
P.takeRange(taken, taken.players[0], { seat: 'SB', ...line3 });
eq('from preflop: seat and folds', [taken.live, taken.folded], [['SB', 'CO', 'BTN'], line3.folds]);
P.takeRange(taken, taken.players[1], { seat: 'BB', live: ['BB', 'BTN'], folds: null });
eq('from preflop: another line', [taken.live, taken.folded], [['SB', 'BB', 'BTN'], null]);
// A file without positions: the three are nobody's, so the page asks.
const unnamed = M.requestFields({ board: 'Kh7d2c5s9h', pot: 9, players: PLAYERS.map((p) => ({ name: 'X', stack: p.stack, range: p.range })), bets: RIVER });
eq('a file without positions: asked', P.asksFolds(M.spotForm(null, unnamed.fields)), true);
eq('typed ranges: asked who folded, whatever the algorithm', ['dcfr', 'mccfr'].map((algorithm) => P.asksFolds(form({ bunching: 'auto', algorithm, posGuess: true }))), [true, true]);
// A form this browser kept from before 2026-12-26: nothing chosen for the device, which was the CPU then.
const old = { ...structuredClone(M.DEFAULT_FORM), ...BASE, device: '' };
eq('an old form', [M.settle(structuredClone(old)).device, M.spotForm(old, { board: 'Kh7d2c' }).device, M.requestOf(old).device ?? 'left out'], ['auto', 'auto', 'left out']);
eq('an old form with a device', M.requestOf({ ...old, device: 'cpu' }).device, 'cpu');
refuses('one seat twice', () => M.requestOf(form({ players: [PLAYERS[0], PLAYERS[1], { ...PLAYERS[2], pos: 'CO' }] })), 'players', 'Two players are in the CO');
eq('sizes go as they are typed', M.requestOf(form({ bets: { ...BASE.bets, river: ['75, 33', '50 | a'] } })).bets, { river: { bet: '75, 33', raise: '50 | a' } });
{
  // One player's own sizes, with a lead, on the turn: by name, and back.
  const own = form({ board: 'Kh7d2c5s', ownSizes: { '0donk': { turn: '25' }, '2bet': { flop: '10', turn: '50' }, '1raise': { river: '60 | a' } } });
  const { bets } = M.requestOf(own);
  eq('own sizes by name, of the streets that are played', [bets.BB, bets.CO, bets.BTN], [{ turn: { donk: '25' } }, { river: { raise: '60 | a' } }, { turn: { bet: '50' } }]);
  eq('own sizes read back', M.requestOf(M.spotForm(null, M.requestFields(M.requestOf(own)).fields)).bets, bets);
}
eq('bets and raises: blank', [M.requestOf(form({ cap: '' })).cap, M.requestOf(form({ cap: 3 })).cap], [2, 3]);
refuses('bets and raises: 0', () => M.requestOf(form({ cap: 0 })), 'cap', 'at least 1');
refuses('FGS: the raised level\'s ante is asked', () => M.requestOf(form({ model: 'fgs', payouts: '50, 30, 20', table: TABLE, anteType: 'bb_blind_first', ante: 1, nextAt: 1, nextSb: 1, nextBb: 2 })), 'equity.next_level.ante', 'its ante is not given');
{
  const later = { model: 'fgs', payouts: '50, 30, 20', table: TABLE, anteType: 'none', nextAt: 1, nextSb: 1, nextBb: 2, nextAnte: 2 };
  refuses('FGS: who pays the raised ante is asked', () => M.requestOf(form(later)), 'equity.next_level.ante', 'nobody is said to pay');
  const sent = M.requestOf(form({ ...later, nextAnteType: 'bb_blind_first' }));
  eq('3-way: the raised ante and who pays it', [sent.ante, sent.ante_type, M.requestOf(M.spotForm(null, M.requestFields(sent).fields))], [0, 'bb_blind_first', sent]);
}
refuses('FGS: the ante is asked', () => M.requestOf(form({ model: 'fgs', payouts: '50, 30, 20', table: TABLE })), 'ante', 'does not say their ante');
refuses('seats missing', () => M.requestOf(form({ model: 'icm', payouts: '50, 30', table: '12, 25' })), 'table.seats', 'no CO');

// From a preflop line: chips at 100 a big blind, seats HJ CO BU SB BB, the CO opened, BU and BB called.
// What was put in before the flop goes along where it was typed, and is the server's to fill in (and to say) where it was not.
{
  const puts = (...put) => M.requestOf(form({ model: 'icm', payouts: '50, 30, 20', table: TABLE, players: PLAYERS.map((p, i) => ({ ...p, put: put[i] ?? '' })) })).players.map((p) => p.invested);
  eq('put in before: nobody said', puts(), [undefined, undefined, undefined]);
  eq('put in before: as typed', puts('1', '4', '4'), [1, 4, 4]);
  eq('put in before: one said, the server refuses it', puts('1'), [1, undefined, undefined]);
}
const args = { big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_blind_first', stacks: [1200, 2500, 3000, 2550, 2300], equity: { model: 'icm', payouts: [50, 30, 20] } };
const st = { stacks: [1200, 2280, 2780, 2500, 1980] };
const spot = M.flopSpot({ args, pot: 810, table: st.stacks, folded: null, players: M.livePlayers({ args, st, live: [4, 1, 2], seats: ['HJ', 'CO', 'BU', 'SB', 'BB'], range: () => 'AA,KK' }) });
const handed = M.requestOf(M.spotForm(null, { ...spot.fields, board: 'Kh7d2c' }));
eq('from preflop', [spot.note, handed.pot, handed.players, handed.table_stacks], [null, 810, [['BB', 1980, 320, 4], ['CO', 2280, 220, 1], ['BTN', 2780, 220, 2]].map(([name, stack, invested, seat]) => ({ name, stack, range: 'AA,KK', invested, seat })), [1200, 2280, 2780, 2500, 1980]]);
eq('from preflop: its blinds, ante and step, under ICM too', [handed.small_blind, handed.big_blind, handed.ante, handed.ante_type, handed.round_to], [50, 100, 100, 'bb_blind_first', 1]);
for (const [sb, bb] of [[0.5, 1], [2500, 5000]]) for (const [type, ante] of [['regular', 0.125], ['bb_blind_first', 1], ['bb_ante_first', 1], ['regular', 0]]) {
  const x = (v) => v * bb;
  const hand = { big_blind: bb, small_blind: sb, ante: x(ante), ante_type: type, moving_button: true, stacks: [12, 25, 30, 25.5, 23].map(x), equity: { model: 'fgs', payouts: [50, 30, 20], depth: 1, next_level: { at_depth: 1, big_blind: x(2), small_blind: x(1), ante: x(2) } } };
  const left = { stacks: [12, 22.8, 27.8, 25, 19.8].map(x) };
  const q = M.requestOf(M.spotForm(null, { ...M.flopSpot({ args: hand, pot: x(8.1), table: left.stacks, folded: null, players: M.livePlayers({ args: hand, st: left, live: [4, 1, 2], seats: ['HJ', 'CO', 'BU', 'SB', 'BB'], range: () => 'AA,KK' }) }).fields, board: 'Kh7d2c' }));
  eq(`from preflop at ${sb}/${bb}, ${type} ${ante}`, [q.small_blind, q.big_blind, q.ante, q.ante_type, q.moving_button, q.table_stacks, q.equity, q.players.map((p) => p.seat)], [sb, bb, x(ante), type, true, left.stacks, hand.equity, [4, 1, 2]]);
}
// A cash game's rake and bet limits go along, as to a 2-way flop: without them the pot is solved free of rake.
const cashLine = { ...args, ante: 0, equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 300 } }, tree: { max_bet: 9000 }, postflop: { postflop_max_bet: 5000, postflop_max_bet_total: 8000, postflop_max_raises_per_street: 3, postflop_bet_increment: 50, postflop_min_bet: 200 } };
const raked = M.requestOf(M.spotForm(null, { ...M.flopSpot({ args: cashLine, pot: 810, table: st.stacks, folded: null, players: M.livePlayers({ args: cashLine, st, live: [4, 1, 2], seats: ['HJ', 'CO', 'BU', 'SB', 'BB'], range: () => 'AA,KK' }) }).fields, board: 'Kh7d2c' }));
eq('from preflop: rake and bet limits', [raked.rake, raked.caps], [{ fraction: 0.05, cap: 300 }, { max_bet: 5000, max_bet_total: 8000, max_raises_per_street: 3, bet_increment: 50, min_bet: 200 }]);
eq('the smallest bet: only one above the big blind, or a file\'s "none"', [1, 'none', 0.5, 3].map((min_bet) => M.requestOf(M.spotForm(null, M.requestFields({ ...api({}), caps: { min_bet } }).fields)).caps?.min_bet), [undefined, 'none', undefined, 3]);

// Every field of the form is an amount, which goes with the blinds and is shown in the unit on screen, or it is said here that it is none: a new one is asked.
{
  const U = await load('amounts.js');
  const NONE = `board bets cap cash rake iterations accuracy threads bunching folded lineFolded bunchCount dealt potType depth posGuess blindsOf model payouts seated deadSb
    fieldLeft mttMethod satSeats satValue satExtra bountyMode koAmount bounties pkoFactor otherBounty mysteryPool mysteryEnvelopes anteType movingButton fgsDepth fgsDepth3 nextAt nextAnteType
    contPlayers contSteps contPot amounts bigBlind chipsTyped rules parts_of_a_chip allinThreshold commitFlop commitTurn commitRiver maxRaises spikeGuard spikeGrace cache storage lowMemory memoryMb device algorithm samples isomorphic
    ownSizes live players locks sb`.split(/\s+/); // (The last three have amounts inside, and setBlinds looks there.)
  const { one, lists, player } = U.AMOUNT_FIELDS;
  const all = [...one, ...lists, ...U.STEPS];
  eq('every field of the form is an amount or none', Object.keys(M.freshForm()).filter((k) => all.includes(k) === NONE.includes(k)), []);
  eq('every field of a player', Object.keys(M.freshForm().players[0]).filter((k) => !player.includes(k) && !['pos', 'range', 'name'].includes(k)), []);
  const f = form({});
  for (const k of one) f[k] = 2.5;
  for (const k of U.STEPS) f[k] = 0.02;
  for (const k of lists) f[k] = '2.5 0.5';
  for (const p of f.players) for (const k of player) p[k] = 2.5;
  U.setBlinds(f, { sb: 50, bigBlind: 100 });
  eq('each goes with the blinds', [...one.map((k) => f[k]), ...f.players.flatMap((p) => player.map((k) => p[k]))].filter((x) => x !== 250), []);
  eq('and each list and step', [lists.map((k) => f[k]).filter((x) => x !== '250, 50'), U.STEPS.map((k) => f[k])], [[], U.STEPS.map(() => 2)]);
  // Shown and typed in big blinds: no box takes the form's own number.
  for (const page of ['multiway.js', 'payoutform.js']) {
    const code = readFileSync(path.join(jsDir, page), 'utf8');
    eq(`${page}: no amount beside the unit`, [...one, ...lists, ...player].filter((k) => new RegExp(`\\b(num|text)\\([fp]\\.${k}\\b`).test(code)), []);
  }
  // A file at 50/100, in big blinds and back in chips.
  const file = { board: 'Kh7d2c5s9h', pot: 2100, players: [['LJ', 5000, 800], ['CO', 0, 100], ['BTN', 5000, 800]].map(([name, stack, invested]) => ({ name, stack, invested, range: 'AA' })), bets: RIVER, small_blind: 50, big_blind: 100, ante: 0, folded_invested: [250], seats: { in_pot: ['LJ', 'CO', 'BTN'], players: 6 } };
  const g = M.spotForm(null, M.requestFields(file).fields);
  g.amounts = 'bb';
  eq('folded players in big blinds', [U.shownList(g, g.foldedPut), U.shown(g, g.pot), M.requestOf(g).folded_invested], ['2.5', 21, [250]]);
  g.foldedPut = U.keptList(g, '3 1.5');
  eq('typed there', [M.requestOf(g).folded_invested, M.requestOf(g).pot], [[300, 150], 2100]);
}

// A decision as the Sims screen's node.
const ctx = { board: 'Kh7d2c5s9h', pot: 9, players: [{ pos: 'BB', stack: 20 }, { pos: 'CO', stack: 25 }, { pos: 'BTN', stack: 30 }] };
const n = M.multiwayNode({ table: { pot: 22.5, pot_start: 9, behind: [20, 18.25, 23.25], put: [0, 6.75, 6.75], folded: [false, false, false], to_call: 6.75, spr: 20 / 9, actions: [{}, {}, { to: 20, all_in: true, pct_pot: 45 }] }, path: 'x-b6.75-c', player: 'BB', pot: '22.5', actions: ['f', 'c', 'b20'], frequencies: [0.5, 0.3, 0.2], range_combos: [10, 5, 5], ev: [1, 2, 3], strategy: { AhAd: [0, 0.5, 0.5] }, hand_ev: { AhAd: 4 }, classes: { AA: { combos: 6, strategy: [0, 0.5, 0.5], ev: 4 } } }, ctx);
eq('node', [n.type, n.actor, n.other, n.pot, n.potStart, n.toCall, n.behind, n.actions.map((a) => a.label)], ['decision', 'BB', 'CO, BTN', 22.5, 9, 6.75, { p0: 20, p1: 18.25, p2: 23.25 }, ['All-in 20bb', 'Call 6.75bb', 'Fold']]);
// A player's name is his, whatever position he has; one that is a position goes when he moves.
{
  const f = M.spotForm(null, M.requestFields({ board: 'Kh7d2c5s9h', pot: 9, players: ['A', 'B', 'C', 'BU'].map((name) => ({ name, stack: 20, range: 'AA' })), bets: RIVER, locks: [{ line: '', player: 'A', strategy: {} }, { line: 'x', player: 'BU', strategy: {} }] }).fields);
  eq('four without positions keep their order and names', [f.live, M.requestOf(f).players.map((p) => p.name)], [['BB', 'HJ', 'CO', 'BTN'], ['A', 'B', 'C', 'BU']]);
  M.moving(f, () => { f.players[0].pos = 'SB'; f.players[3].pos = 'BB'; });
  eq('moved: A stays A, BU is where he sits', [f.players.map(M.nameOf), f.locks.map((l) => l.player)], [['A', 'B', 'C', 'BB'], ['A', 'BB']]);
  const turned = M.spotForm(null, M.requestFields({ board: 'Kh7d2c5s9h', pot: 9, players: ['CO', 'BB', 'BTN'].map((name) => ({ name, stack: 20, range: 'AA' })), bets: RIVER }).fields);
  eq('positions in another order: only names', M.requestOf(turned).players.map((p) => p.name), ['CO', 'BB', 'BTN']);
}
const suited = M.strategyRanges({ actions: [{ token: 'x', index: 0 }], cells: { AKs: { cls: 'AKs', strategy: [0.5] }, AA: { cls: 'AA', strategy: [0.25] } }, hands: [['AhKh', 'AKs', 1], ['AsKs', 'AKs', 0], ['AhAs', 'AA', 0.25], ['AcAd', 'AA', 0.25]].map(([combo, cls, x]) => ({ combo, cls, strategy: [x] })) });
eq('suits that play differently stay apart', suited, { x: 'AhKh,AA:0.25' });
const plainFile = M.requestFields({ board: 'Kh7d2c5s9h', pot: 9, players: PLAYERS.map((p) => ({ name: p.pos, stack: p.stack, range: p.range })), bets: { river: { bet: [75] } } }).fields;
eq('a file by API: what it does not say is the solver\'s', [plainFile.roundTo, plainFile.bets.river], ['', ['75', '60']]);
const deadForm = M.spotForm(null, { ...BASE, players: [PLAYERS[0], { ...PLAYERS[1], pos: 'HJ' }, { ...PLAYERS[2], pos: 'CO' }], model: 'icm', payouts: '50, 30, 20', table: '20, 45, 30, 20', deadSb: true });
const deadSent = M.requestOf(deadForm);
eq('a dead small blind opened', M.requestOf(M.spotForm(null, M.requestFields(deadSent).fields)), deadSent);
for (const method of ['separable', 'exact']) {
  const asked = M.requestFields(api({ bunching: { ...MODELS.bunching[1].bunching, method } }));
  eq(`${method} bunching in a file: marginal, and said`, [asked.fields.bunching, asked.note], ['auto', `bunching is marginal with three or more players (the file asks for ${method})`]);
}
// A file whose hand is counted otherwise than a new one says so, and a solve from its form too; another spot does not.
{
  const counted = M.spotForm(null, M.requestFields({ ...deadSent, parts_of_a_chip: 100 }).fields);
  eq('how finely a file counts chips', [M.requestOf(counted).parts_of_a_chip, 'parts_of_a_chip' in M.requestOf(M.spotForm(counted, M.requestFields(deadSent).fields)), 'parts_of_a_chip' in M.requestOf(M.freshForm())], [100, false, false]);
}
eq('marginal bunching in a file: nothing to say', M.requestFields(MODELS.bunching[1]).note, null);
const limped = form({ pot: 3, bunching: 'auto', folded: null, players: [{ ...PLAYERS[0], pos: 'SB' }, PLAYERS[1], PLAYERS[2]] });
eq('an unraised pot without the BB: its cards stay random', P.foldsText(limped).replace(/\d+bb/, 'bb'), 'Folded: U8 U7 LJ HJ. 8-max charts, bb. Random cards: BB');
// A nodelock goes with its player when he moves to another seat, also in a swap; one of a player who is not there stays as it is.
const moved = form({ locks: [LOCK, { line: 'x-x', player: 'BTN', strategy: { x: 'AA' } }, { line: '', player: 'HJ', strategy: {} }] });
M.moving(moved, () => { const [co, btn] = [moved.players.find((p) => p.pos === 'CO'), moved.players.find((p) => p.pos === 'BTN')]; co.pos = 'BTN'; btn.pos = 'CO'; });
eq('nodelocks go with their players', moved.locks.map((l) => l.player), ['BTN', 'CO', 'HJ']);
eq('ranges to nodelock', M.strategyRanges(n), { b20: 'AA:0.5', c: 'AA:0.5', f: '' });
done();
