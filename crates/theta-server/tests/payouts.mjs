// Run by tests/payouts.rs: the Postflop form's payout models, seats and Advanced settings (web/app/js/payouts.js,
// advancedmodel.js, postflopsettings.js, postflopform.js, usedmodel.js) without a page. Exits 1 and prints the failures.
//
//   node tests/payouts.mjs WEB_APP_JS_DIR            the checks
//   node tests/payouts.mjs WEB_APP_JS_DIR --cases    JSON for the server: what the form sends (payouts.rs solves it)
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, mode] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const P = await load('postflopform.js');
const Seats = await load('seats.js');
const Y = await load('payouts.js');
const M = await load('advancedmodel.js');
const S = await load('postflopsettings.js');
const U = await load('usedmodel.js');
const { sayBlinds } = await load('amounts.js');
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const refuses = (name, run, arg, says) => { try { run(); bad.push(`${name}: not refused`); } catch (e) { if (e.arg !== arg || !e.message.includes(says)) bad.push(`${name}: ${e.arg}: ${e.message}`); } };
const form = (x) => ({ ...structuredClone(P.DEFAULT_FORM), ...x });

// A river of BB against BTN, 6-handed, 20bb behind: both seats' stacks and the others'.
const RIVER = { board: 'Kh7d2c5s9h', pot: 6, stack: 20, oop: 'AA,KQs,QJs,76s,99:0.5', ip: 'KK,AKs,JTs,A5s,T9s', oopPos: 'BB', ipPos: 'BTN', bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2 };
const SEATS = { seated: true, table: '12, 45, 8, 30, 25.5, 20' }; // LJ HJ CO BTN SB BB
const LIST = { behind: '20, 30', others: '12, 45, 8, 25.5' };
/** What the page sends (postflop.js argsOf). */
const request = (f) => {
  const args = { board: f.board, pot: f.pot, stack: f.stack, oop_range: f.oop, ip_range: f.ip, bets: Object.fromEntries(['flop', 'turn', 'river'].slice(f.board.length / 2 - 3).map((s) => [s, { bet: f.bets[s][0], raise: f.bets[s][1] }])), cap: f.cap, settle: 'early', accuracy: 0.5, max_iterations: 200, mode: 'default' };
  const b = P.bunchingArg(f);
  if (b !== undefined) args.bunching = b;
  if (f.treePreset) { delete args.bets; delete args.cap; }
  return sayBlinds(f, M.sendSettings(S.POSTFLOP_SETTINGS, f, Object.assign(args, P.limitArgs(f))));
};

/** Every payout model from the form, and the same question written by hand as an API call. */
const table = { table_stacks: [12, 45, 8, 30, 25.5, 20], seats: [5, 3] };
const next = { ante: 1, ante_type: 'bb_blind_first' };
const pays = { payouts: [50, 30, 20] };
const MODELS = {
  'chip EV': [{}, {}],
  'ICM, a list': [{ model: 'icm', payouts: '50, 30, 20', ...LIST }, { equity: { model: 'icm', ...pays }, table: { stacks: [20, 30], other_stacks: [12, 45, 8, 25.5] } }],
  'ICM, by seat': [{ model: 'icm', payouts: '50, 30, 20', ...SEATS }, { equity: { model: 'icm', ...pays }, table }],
  'tournament ICM': [{ model: 'icm', payouts: '50, 30, 20', ...SEATS, fieldStacks: '10, 33.5, 60' }, { equity: { model: 'mtt_icm', ...pays, other_stacks: [10, 33.5, 60] }, table }],
  'tournament ICM, HRC': [{ model: 'icm', payouts: '50, 30, 20', ...SEATS, fieldStacks: '10, 33.5, 60', mttMethod: 'hrc' }, { equity: { model: 'mtt_icm', ...pays, other_stacks: [10, 33.5, 60], method: 'hrc' }, table }],
  'knockout': [{ model: 'icm', payouts: '50, 30, 20', ...SEATS, bountyMode: 'ko', koAmount: 5 }, { equity: { model: 'icm', ...pays, bounty: { type: 'knockout', amount: 5 } }, table }],
  'mystery': [{ model: 'icm', payouts: '50, 30, 20', ...SEATS, bountyMode: 'mystery', mysteryPool: 100, mysteryEnvelopes: 8 }, { equity: { model: 'icm', ...pays, bounty: { type: 'knockout', amount: 12.5 } }, table }],
  'progressive KO, by seat': [{ model: 'icm', payouts: '50, 30, 20', ...SEATS, bountyMode: 'pko', bounties: '1, 2, 3, 4, 5, 6' }, { equity: { model: 'icm', ...pays, bounty: { type: 'progressive', bounties: [1, 2, 3, 4, 5, 6], factor: 0.5 } }, table }],
  'progressive KO, a list': [{ model: 'icm', payouts: '50, 30, 20', ...LIST, bountyMode: 'pko', bounties: '6, 4, 1, 2, 3, 5' }, { equity: { model: 'icm', ...pays, bounty: { type: 'progressive', bounties: [6, 4, 1, 2, 3, 5], factor: 0.5 } }, table: { stacks: [20, 30], other_stacks: [12, 45, 8, 25.5] } }],
  'progressive KO in a field': [{ model: 'icm', payouts: '50, 30, 20', ...SEATS, fieldStacks: '10, 33.5', bountyMode: 'pko', bounties: '1, 2, 3, 4, 5, 6', pkoFactor: 25, otherBounty: 3 }, { equity: { model: 'mtt_icm', ...pays, other_stacks: [10, 33.5], bounty: { type: 'progressive', bounties: [1, 2, 3, 4, 5, 6], factor: 0.25 }, other_bounty: 3 }, table }],
  'satellite': [{ model: 'satellite', satSeats: 2, satValue: 215, satExtra: '100, 50', ...SEATS }, { equity: { model: 'satellite', seats: 2, seat_value: 215, extra: [100, 50] }, table }],
  'satellite in a field': [{ model: 'satellite', satSeats: 7, satValue: 1, ...SEATS, fieldStacks: '10, 33.5, 60' }, { equity: { model: 'satellite', seats: 7, seat_value: 1, other_stacks: [10, 33.5, 60] }, table }],
  'target stack': [{ model: 'satellite', satSeats: 2, satTarget: 60, ...SEATS }, { equity: { model: 'satellite', seats: 2, seat_value: 1, milestone: { target: 60 } }, table }],
  'FGS': [{ model: 'fgs', payouts: '50, 30, 20', ...SEATS, ante: 1, anteType: 'bb_blind_first', fgsDepth: 1 }, { equity: { model: 'fgs', ...pays, depth: 1 }, table, ...next }],
  'FGS, knockout, blinds up': [{ model: 'fgs', payouts: '50, 30, 20', ...SEATS, ante: 1, anteType: 'bb_blind_first', fgsDepth: 2, fgsDepth3: 0, nextAt: 1, nextSb: 1, nextBb: 2, nextAnte: 2, movingButton: true, bountyMode: 'ko', koAmount: 5 }, { equity: { model: 'fgs', ...pays, depth: 2, depth_3way: 0, next_level: { at_depth: 1, big_blind: 2, small_blind: 1, ante: 2 }, bounty: { type: 'knockout', amount: 5 } }, table: { ...table, moving_button: true }, ...next }],
  'continuation': [{ model: 'continuation', payouts: '50, 30, 20', seated: false, table: '20, 30, 20', contSteps: 12, contPot: 2, contPlayers: 3, anteType: 'none' }, { equity: { model: 'continuation', ...pays, steps: 12, max_active: 2, players: 3 }, table: { table_stacks: [20, 30, 20], seats: [2, 0] }, ante: 0 }],
};
const HANDS = { board: RIVER.board, pot: 6, stack: 20, oop_range: RIVER.oop, ip_range: RIVER.ip, bets: { river: { bet: '75,a', raise: 'a' } }, cap: 2, chip_unit: 0.01, settle: 'early', accuracy: 0.5, max_iterations: 200, mode: 'default', small_blind: 0.5, big_blind: 1 };
const CHARTS = { default: '8max', in_pot: ['BTN', 'BB'], depth_bb: 23 };

if (mode === '--cases') {
  const cases = Object.entries(MODELS).map(([name, [f, api]]) => ({ name, form: request(form({ ...RIVER, ...f, folded: CHARTS })), api: { ...HANDS, ...api, bunching: { ...CHARTS, method: 'marginal' } } }));
  // Every pair of changed settings: what the form lets through, and what it stops (with why).
  const values = (s) => (s.kind === 'select' ? s.options.map((o) => o[0]).filter((v) => String(v) !== String(s.def)) : s.kind === 'grid' ? [{ donk: { river: '50' }, ipRaise: { river: '60' } }] : s.kind === 'json' ? ['[{"street":"river","oop":{"bet":"33"}}]'] : [VALUES[s.key]]);
  const VALUES = { allinThreshold: 300, commitFlop: 65, commitTurn: 15, commitRiver: 15, maxBetTotal: 12, chipUnit: 0.05, timeLimit: 30, settleBand: 3, settleFloor: 0.4, settleMin: 20, spikeGrace: 10, memoryMb: 4000, gpuShare: 40 };
  const all = S.POSTFLOP_SETTINGS.flatMap((s) => values(s).map((v) => ({ s, v })));
  // The form's own rules, not the solver's: a whole tree has no sizes beside it, and a threshold would turn a check that
  // is off on again.
  const formRule = (k, f) => (k === 'ownSizes' && f.treePreset) || (/^settle./.test(k) && f.settle === 'off') || (k === 'settleFloor' && f.settle === 'on');
  const open = S.POSTFLOP_SETTINGS.map((s) => ({ ...s, off: (f) => (formRule(s.key, f) ? 'the form\'s rule' : ''), colOff: {}, options: s.options?.map((o) => o.slice(0, 3)) }));
  const one = (name, f) => {
    const why = M.idleOf(S.POSTFLOP_SETTINGS, f).map((x) => `${x[0].key}: ${x[1]}`);
    // `forced`: the same with every reason of the form ignored.
    const force = () => {
      const { bets: _, cap: __, ...plain } = request({ ...form({ board: f.board, pot: f.pot, stack: f.stack, oop: f.oop, ip: f.ip, bets: f.bets, cap: f.cap }), bunching: 'none' });
      return M.sendSettings(open, f, { ...plain, ...(f.treePreset ? {} : { bets: _, cap: __ }) });
    };
    try { return { name, args: request(f), ...(why.length ? { why, forced: force() } : {}) }; } catch (e) { return { name, stopped: e.message, forced: force() }; }
  };
  const base = form({ ...RIVER, bunching: 'none' });
  const pairs = [];
  all.forEach((a, i) => all.slice(i).forEach((b, j) => {
    if (j && a.s.key === b.s.key) return;
    const [x, y] = [a, b].map((z) => `${z.s.key}=${JSON.stringify(z.v)}`);
    pairs.push(one(j ? `${x} + ${y}` : x, { ...base, [a.s.key]: a.v, [b.s.key]: b.v }));
  }));
  // Each alone on a turn, where a street is still to come.
  const turn = form({ ...base, board: 'Kh7d2c5s', bets: { ...RIVER.bets, river: ['75', 'a'] } });
  const turns = all.map((a) => one(`turn: ${a.s.key}=${JSON.stringify(a.v)}`, { ...turn, [a.s.key]: a.v }));
  writeFileSync(1, JSON.stringify({ cases, pairs, turns, plain: { river: request(base), turn: request(turn) } }));
  process.exit(0);
}

// ---------- the payout models: sent as by hand, and back into the form ----------
for (const [name, [f, api]] of Object.entries(MODELS)) {
  const F = form({ ...RIVER, ...f });
  const asks = (f) => sayBlinds(f, P.limitArgs(f));
  const sent = asks(F);
  eq(`${name}: sent`, sent, { ...api, small_blind: 0.5, big_blind: 1 });
  const again = P.spotForm({}, P.solveSpotFields({ board: F.board, pot: F.pot, stack: F.stack, ...sent }).fields);
  eq(`${name}: opened and sent again`, asks({ ...again, bets: F.bets }), { ...api, small_blind: 0.5, big_blind: 1 });
}
// The method of a tournament's ICM: "auto" is sent as nothing, however the field changes, and a method by hand stays; opened again, both are as they were.
for (const mttMethod of ['auto', 'hrc', 'de']) {
  let F = form({ ...RIVER, model: 'icm', payouts: '50, 30, 20', ...SEATS, mttMethod });
  for (const left of [20, 21, 120, 20]) {
    F = { ...F, fieldStacks: Array(left - 6).fill(20).join(', ') };
    const sent = P.limitArgs(F);
    eq(`${left} left, ${mttMethod}`, [sent.equity.other_stacks.length, sent.equity.method ?? 'auto'], [left - 6, mttMethod]);
    F = { ...F, ...P.spotForm({}, P.solveSpotFields({ board: F.board, pot: F.pot, stack: F.stack, ...sent }).fields), bets: F.bets };
    eq(`${left} left, ${mttMethod}, opened`, F.mttMethod, mttMethod);
  }
}
// In chips at 100 a big blind: stacks, target and levels are divided, prizes and bounties are not.
const chips = P.solveSpotFields({ board: RIVER.board, pot: 600, stack: 2000, equity: { model: 'mtt_icm', payouts: [500, 300], other_stacks: [1000, 3350], bounty: { type: 'knockout', amount: 25 } }, table: { table_stacks: [1200, 3000, 2550, 2000], seats: [3, 1] } }, 100).fields;
eq('an opened spot in its own chips', P.limitArgs(P.spotForm({}, chips)), { equity: { model: 'mtt_icm', payouts: [500, 300], other_stacks: [1000, 3350], bounty: { type: 'knockout', amount: 25 } }, table: { table_stacks: [1200, 3000, 2550, 2000], seats: [3, 1] } });
eq('pasted ladder', Y.numbersIn('1,234,567; 800000\n400,000'), [1234567, 800000, 400000]);
eq('a ladder without spaces', [Y.numbersIn('500,300,200'), Y.numbersIn('12,45,100'), Y.numbersIn('10,000'), Y.numbersIn('1,000, 500')], [[500, 300, 200], [12, 45, 100], [10000], [1000, 500]]);
eq('standing', Y.standing(form({ ...RIVER, model: 'icm', payouts: '50, 30, 20', ...SEATS, fieldStacks: '10, 33' })), '8 left, 3 paid');
eq('dealt in', [Y.dealtIn(form({ folded: CHARTS })), Y.dealtIn(form({ folded: { ...CHARTS, players: 6 } })), Y.dealtIn(form({ folded: { folded: [{ seat: 'CO', range: 'AA' }] } })), Y.dealtIn(form({}))], [8, 6, 3, 8]);

// ---------- what is refused, and the field it is about ----------
const icm = { ...RIVER, model: 'icm', payouts: '50, 30, 20', ...SEATS };
const L = (x) => () => P.limitArgs(form({ ...icm, ...x }));
refuses('no payouts', L({ payouts: '' }), 'equity.payouts', 'the payouts are missing');
refuses('payouts upside down', L({ payouts: '20, 30, 50' }), 'equity.payouts', 'Enter first place first');
refuses('payouts not numbers', L({ payouts: '50, x' }), 'equity.payouts', 'not a number');
refuses('no such seat', L({ ipPos: 'U8' }), 'table.seats', 'no U8');
refuses('short seat', L({ table: '12, 45, 8, 15, 25.5, 20' }), 'table.table_stacks', 'BTN (15)');
refuses('nobody could bust, by seat', () => P.limitArgs(form({ ...icm, stack: 10 })), 'table.table_stacks', 'at least 20');
refuses('nobody could bust, a list', () => P.limitArgs(form({ ...icm, seated: false, ...LIST, stack: 10 })), 'table.stacks', 'at least 20');
refuses('bounties missing', L({ bountyMode: 'pko', bounties: '1, 2' }), 'equity.bounty.bounties', '6 bounties');
refuses('no knockout amount', L({ bountyMode: 'ko' }), 'equity.bounty.amount', 'above 0');
refuses('everyone has a seat', L({ model: 'satellite', satSeats: 6 }), 'equity.seats', 'everyone has one');
// The models that play the next hands ask for the ante: none is assumed. The others never do.
for (const model of ['fgs', 'continuation']) {
  refuses(`${model}: the ante is asked`, L({ model }), 'ante', 'does not say their ante');
  refuses(`${model}: an ante without a size`, L({ model, anteType: 'bb_blind_first' }), 'ante', 'has no size');
  refuses(`${model}: an ante below 0`, L({ model, anteType: 'bb_blind_first', ante: -1 }), 'ante', 'has no size');
  eq(`${model}: a typed 0`, (({ ante, ante_type }) => [ante, ante_type])(sayBlinds(form({ ...icm, model, anteType: 'bb_blind_first', ante: 0 }), L({ model, anteType: 'bb_blind_first', ante: 0 })())), [0, undefined]);
  eq(`${model}: no ante by choice`, sayBlinds(form({ ...icm, model, anteType: 'none', ante: 3 }), {}).ante, 0);
}
eq('ICM and chip EV do not ask', [sayBlinds(form(icm), L({})()).ante, P.limitArgs(form({}))], [undefined, {}]);
eq('the next hands in words', [U.blindsText({ small_blind: 0.5, big_blind: 1, ante: 1, ante_type: 'bb_blind_first' }), U.blindsText({ small_blind: 2500, big_blind: 5000, ante: 625 }), U.blindsText({ ante: 0 }), U.blindsText({})], ['0.5/1 (1)', '2,500/5,000 (625 each)', '0.5/1', '0.5/1 (ante not given)']);
eq('the raised level in words', [U.blindsText({ ante: 1, ante_type: 'bb_blind_first', equity: { next_level: { at_depth: 1, small_blind: 1, big_blind: 2, ante: 2 } } }), U.blindsText({ ante: 0, equity: { next_level: { at_depth: 3, small_blind: 1, big_blind: 2, ante: 0 } } })], ['0.5/1 (1), after 1 hand 1/2 (2)', '0.5/1, after 3 hands 1/2']);
eq('the raised level without its ante in words', U.blindsText({ ante: 0, equity: { next_level: { at_depth: 1, small_blind: 1, big_blind: 2 } } }), '0.5/1, after 1 hand 1/2 (ante not given)');
eq('FGS in words', U.payoutsText({ model: 'fgs', payouts: [5, 3], depth: 2 }, { table_stacks: [1, 2, 3] }, 1, { small_blind: 0.5, big_blind: 1, ante: 1, ante_type: 'bb_ante_first' }), 'FGS, 3 left, 2 paid, 2 hands ahead, next hands 0.5/1 (1)');
// The raised level says its ante too; a 0 is an answer, and comes back as one.
const up = { model: 'fgs', anteType: 'bb_blind_first', ante: 1, nextAt: 1, nextSb: 1, nextBb: 2 };
refuses('the raised level without an ante', L(up), 'equity.next_level.ante', 'its ante is not given');
eq('the raised level with none', L({ ...up, nextAnte: '0' })().equity.next_level, { at_depth: 1, big_blind: 2, small_blind: 1, ante: 0 });
{
  const f = P.spotForm({}, P.solveSpotFields({ board: RIVER.board, pot: 6, stack: 20, ...sayBlinds(form({ ...icm, ...up, nextAnte: 0 }), L({ ...up, nextAnte: 0 })()) }).fields);
  eq('the raised level opened', [f.nextAnte, P.limitArgs(f).equity.next_level.ante], [0, 0]);
}
// No ante now and one at the raised level: who pays it is asked, sent, and read back.
const later = { model: 'fgs', anteType: 'none', nextAt: 1, nextSb: 1, nextBb: 2, nextAnte: 2 };
refuses('the raised ante without a payer', L(later), 'equity.next_level.ante', 'nobody is said to pay');
refuses('the same with a typed 0', L({ ...later, anteType: 'regular', ante: 0 }), 'equity.next_level.ante', 'nobody is said to pay');
for (const type of ['regular', 'bb_blind_first', 'bb_ante_first']) {
  const asks = (f) => sayBlinds(f, P.limitArgs(f));
  const sent = asks(form({ ...icm, ...later, nextAnteType: type }));
  eq(`the raised ante from ${type}`, [sent.ante, sent.ante_type, sent.equity.next_level.ante], [0, type, 2]);
  const back = P.spotForm({}, P.solveSpotFields({ board: RIVER.board, pot: 6, stack: 20, ...sent }).fields);
  eq(`the raised ante from ${type}, opened`, [back.anteType, back.nextAnteType, asks(back)], ['none', type, sent]);
}
{
  const sent = sayBlinds(form({ ...icm, ...later, nextAnte: 0, nextAnteType: 'bb_blind_first' }), L({ ...later, nextAnte: 0 })());
  eq('no ante at all: nobody pays', [sent.ante, sent.ante_type], [0, undefined]);
}
refuses('the raised level without its small blind', L({ ...up, nextSb: '', nextAnte: 2 }), 'equity.next_level', 'small and big blind');
eq('a level without its ante opened: asked', P.spotForm({}, P.solveSpotFields({ board: RIVER.board, pot: 6, stack: 20, ante: 0, table, equity: { model: 'fgs', ...pays, next_level: { at_depth: 1, small_blind: 1, big_blind: 2 } } }).fields).nextAnte, '');
// Another payer: a size for the table is not one per player.
{
  const sizes = (types) => { const f = { anteType: 'bb_blind_first', ante: 1 }; return types.map((t) => { Y.chooseAnte(f, t); return f.ante; }); };
  eq('the size by who pays', [sizes(['bb_ante_first', 'bb_blind_first']), sizes(['regular']), sizes(['none', 'bb_blind_first'])], [[1, 1], [''], ['', '']]);
  const raised = (types) => { const f = { anteType: 'bb_blind_first', ante: 1, nextAnte: 2, nextAnteType: '' }; return types.map(([t, r]) => { Y.chooseAnte(f, t, { raised: r }); return [f.nextAnte, f.nextAnteType]; }); };
  eq('the raised size by who pays', [raised([['bb_ante_first']]), raised([['regular']]), raised([['none'], ['bb_ante_first', true], ['regular', true]]), raised([['none'], ['regular']])],
    [[[2, '']], [['', '']], [[2, 'bb_blind_first'], [2, 'bb_ante_first'], ['', 'regular']], [[2, 'bb_blind_first'], ['', '']]]);
}
refuses('half a level', L({ model: 'fgs', anteType: 'none', nextAt: 1 }), 'equity.next_level', 'big blind');
refuses('depth', L({ model: 'fgs', anteType: 'none', fgsDepth: 'x' }), 'equity.depth', 'whole number');
refuses('other tables', L({ fieldStacks: '10, 0' }), 'equity.other_stacks', 'above 0');

// ---------- Advanced: nothing changed sends nothing; a changed one is counted, sent, read back ----------
const plain = request(form(RIVER));
eq('defaults send only the early stop and the unit', Object.keys(plain).filter((k) => S.POSTFLOP_SETTINGS.some((s) => s.arg.split('.')[0] === k && !['bets', 'caps'].includes(k))), ['settle', 'chip_unit']);
eq('nothing changed', M.changedOf(S.POSTFLOP_SETTINGS, form(RIVER)).length, 0);
const turned = form({ ...RIVER, storage: '16bit', timeLimit: 30, commitRiver: 65, settle: 'on', settleBand: 3, ownSizes: { donk: { river: '50' }, ipBet: { flop: '20', river: '' } }, maxBetTotal: 12 });
eq('changed', M.changedOf(S.POSTFLOP_SETTINGS, turned).map((s) => s.key), ['ownSizes', 'commitRiver', 'maxBetTotal', 'timeLimit', 'settle', 'settleBand', 'storage']);
const sentAll = request(turned);
eq('sent', [sentAll.storage, sentAll.time_limit, sentAll.allin_commit, sentAll.settle, sentAll.bets, sentAll.caps], ['16bit', 30, { river: 0.65 }, { band_pp: 3 }, { river: { bet: '75,a', raise: 'a' }, oop: { river: { donk: '50' } } }, { max_bet_total: 12 }]);
eq('read back', M.sendSettings(S.POSTFLOP_SETTINGS, { ...form(RIVER), ...M.readSettings(S.POSTFLOP_SETTINGS, sentAll) }, { settle: 'early', bets: { river: { bet: '75,a', raise: 'a' } } }), { settle: { band_pp: 3 }, bets: sentAll.bets, storage: '16bit', time_limit: 30, allin_commit: { river: 0.65 }, caps: { max_bet_total: 12 }, chip_unit: 0.01 });
eq('early with its own floor', request(form({ ...RIVER, settleFloor: 0.3 })).settle, { early: true, floor_pct: 0.3 });
eq('off', request(form({ ...RIVER, settle: 'off' })).settle, false);
eq('without effect: not sent, said', [request(form({ ...RIVER, gpuShare: 40 })).gpu_share, M.idleOf(S.POSTFLOP_SETTINGS, form({ ...RIVER, gpuShare: 40 })).map((x) => x[1])], [undefined, ['only with CPU and GPU']]);
refuses('out of range', () => request(form({ ...RIVER, timeLimit: -5 })), 'time_limit', 'at least 1');
refuses('storage against low memory', () => request(form({ ...RIVER, storage: '16bit', lowMemory: 'on' })), 'storage', 'low memory is on');
// Another spot: how to solve stays, what to solve does not. An opened one brings its own.
const handed = P.spotForm(turned, { board: 'Kh7d2c' });
eq('a new spot', [handed.storage, handed.timeLimit, handed.commitRiver, handed.ownSizes], ['16bit', 30, '', {}]);
const opened = P.spotForm(turned, P.solveSpotFields({ board: RIVER.board, pot: 6, stack: 20, device: 'cpu', settle: 'early' }).fields);
eq('an opened spot', [opened.storage, opened.device, opened.timeLimit], ['auto', 'cpu', '']);

// ---------- bunching: on, said in one line, asked when not known ----------
eq('a fresh form knows', [P.asksFolds(P.freshForm()), P.foldsText(P.freshForm())], [false, 'Folded: U8 U7 LJ HJ CO SB. 8-max charts, 100bb']);
eq('typed ranges: asked', [P.asksFolds(form({ posGuess: true })), P.asksFolds(form({ bunching: 'none', posGuess: true })), P.asksFolds(form({ algorithm: 'pio_cfr', posGuess: true }))], [true, false, false]);
eq('6-handed', P.foldsText(form({ folded: { ...CHARTS, players: 6 } })), 'Folded: LJ HJ CO SB. 6-handed charts, 25bb');
eq('Pio\'s algorithms', P.bunchingArg(form({ folded: CHARTS, algorithm: 'pio_cfr' })), undefined);
eq('deals', P.bunchingArg(form({ folded: CHARTS, bunchCount: '200000' })).counting, { samples: 200000 });
// The charts' depth follows the pot and the stack until it is typed.
// An opened spot keeps its own unit: chips, its own, or the server's rule (blank, not sent).
const unit = (spot, bb) => P.solveSpotFields({ board: 'Kh7d2c', pot: 6 * bb, stack: 20 * bb, oop_range: 'AA', ip_range: 'KK', ...spot }, bb).fields.chipUnit;
eq('the unit of an opened spot', [unit({}, 1), unit({}, 200), unit({ chip_unit: 5 }, 100), unit({ chip_unit: 0.05 }, 1)], ['', '', 5, 0.05]);
eq('blank is the server\'s rule', 'chip_unit' in M.sendSettings(S.POSTFLOP_SETTINGS, form({ chipUnit: '' }), {}), false);
// A player with nothing left behind still has a bounty; a range from a file is said, not replaced by the form's own.
eq('a bounty for a stack of 0', Y.equityArgs(form({ model: 'icm', stack: 20, payouts: '50, 30', behind: '20, 30', others: '0, 25', bountyMode: 'pko', bounties: '1, 2, 3, 4' })).equity.bounty.bounties, [1, 2, 3, 4]);
const filed = P.solveSpotFields({ board: 'Kh7d2c', pot: 6, stack: 20, oop_range: { gtow: 'x.json' }, ip_range: 'KK' });
eq('a range from a file', [filed.fields.oop, filed.fields.ip, filed.note], ['', 'KK', 'without the range of OOP: the spot takes it from a file']);
eq('the depth follows the stack', [P.foldsText(form({ pot: 6, stack: 20 })), P.foldsText(form({ pot: 6, stack: 20, depth: 40 }))].map((x) => x.split(', ')[1]), ['25bb', '40bb']);
// What does not count under a model is said; a list made from the seats keeps every stack and bounty with its player.
eq('not used', [Y.unusedText(form({ ...icm, model: 'fgs', fieldStacks: '10' })), Y.unusedText(form({ ...icm, model: 'continuation', fieldStacks: '10', bountyMode: 'ko' })), Y.unusedText(form(icm))], ['Not used with FGS: the other tables', 'Not used with the continuation model: the other tables and the bounties', '']);
const listed = form({ ...icm, bountyMode: 'pko', bounties: '1, 2, 3, 4, 5, 6' });
eq('seats to a list', [Y.listTheSeats(listed), listed.behind, listed.others, listed.bounties], [true, '20, 30', '12, 45, 8, 25.5', '6, 4, 1, 2, 3, 5']);
// An opened spot has the positions its folds name, a dead small blind too.
const seatsOf = (bunching, table) => { const x = P.spotForm({}, P.solveSpotFields({ board: RIVER.board, pot: 6, stack: 20, bunching, ...(table ? { equity: { model: 'icm', payouts: [5, 3] }, table } : {}) }).fields); return [x.oopPos, x.ipPos, x.deadSb]; };
eq('positions of an opened spot', [seatsOf({ ...CHARTS, in_pot: ['BTN', 'SB'] }), seatsOf({ ...CHARTS, in_pot: ['HJ', 'CO'] }), seatsOf({ ...CHARTS, in_pot: ['CO', 'BB'] }, { table_stacks: [12, 45, 30, 20], seats: [3, 1] }), seatsOf(CHARTS, { table_stacks: [12, 45, 30, 20], seats: [3, 1] })],
  [['SB', 'BTN', false], ['HJ', 'CO', false], ['BB', 'CO', true], ['BB', 'BTN', false]]);
// After a dead small blind, without the button in the pot: opened and sent again it is the same seats.
const deadSent = { ...P.limitArgs(form({ ...RIVER, model: 'icm', payouts: '50, 30, 20', seated: true, table: '12, 45, 30, 20', deadSb: true, ipPos: 'CO' })), seats: { oop: 'BB', ip: 'CO', players: 4, dead_sb: true } };
const deadAgain = P.spotForm({}, P.solveSpotFields({ board: RIVER.board, pot: 6, stack: 20, ...deadSent }).fields);
eq('a dead small blind opened', [deadAgain.ipPos, deadAgain.deadSb, P.limitArgs(deadAgain).table, Seats.seatsArg(deadAgain)], ['CO', true, deadSent.table, deadSent.seats]);
eq('nine at the table, no small blind: eight have names', Seats.seatsArg(form({ ...RIVER, model: 'icm', seated: true, table: Array(9).fill(20).join(', '), deadSb: true })).players, 8);
refuses('no file', () => P.bunchingArg(form({ folded: { from_preflop: { file: '' } } })), 'bunching.from_preflop.file', 'choose');

// What an answer warns of: texts or { code, message }, the serious ones first, nothing the page shows elsewhere.
const APART = 'Matching hands were played differently. Solve again with "isomorphism": false for an answer.';
eq('warnings', U.answerWarnings({ warnings: ['stack 10.5: played as 10', 'on the CPU', { code: 'amount_rounded', message: 'pot: 1 was played as 2. <b>x</b>' }, { code: 'suits_apart', message: APART }, 'not saved: No space'], range_warnings: [{ range: 'AA,AA', warning: 'AA stands twice' }] }, ['on the CPU', undefined]), [
  { text: 'Matching hands were played differently. Solve again with "Merge equal suits" off for an answer.', serious: true }, { text: 'Not saved: No space.', serious: true }, { text: 'Range AA,AA: AA stands twice.', serious: true },
  { text: 'Stack 10.5: played as 10.', serious: false }, { text: 'Pot: 1 was played as 2. <b>x</b>.', serious: false }]);
eq('a slower tree is no reason to solve again', U.answerWarnings({ warnings: [{ code: 'suits_written_out', message: 'Not tested with x, so every suit was solved on its own: a larger tree and a slower solve.' }] })[0].serious, false);
eq('no warnings', [U.answerWarnings({}), U.answerWarnings(null)], [[], []]);

// ---------- what the solve used ----------
const rows = Object.fromEntries(U.usedRows({ run: { device: 'cpu', device_note: 'CPU: measured', total_iterations: 96, stopped_by: 'target', estimate: { storage: 'f32', memory_bytes: 35e6 }, bunching: { method: 'marginal', folded: ['CO', 'SB'], source: 'default', depth_bb: 25 } }, accuracy: { text: 'accurate to 0.09% of the pot' } }, request(form({ ...icm, fieldStacks: '10, 33', timeLimit: 30 }))).map(([k, v]) => [k, v]));
eq('used', rows, { Accuracy: 'accurate to 0.09% of the pot, 96 iterations', Payouts: 'Tournament ICM, 8 left, 3 paid', Bunching: 'On, marginal', 'Solved on': 'CPU', Storage: '32-bit, 35 MB', 'Also changed': 'Time limit' });

eq('used: the smallest bet', U.usedRows({ tree: { smallest_bet: 1 } }).find((x) => x[0] === 'Smallest bet')?.[1], '1 bb');

// An opened file's notes stand under its accuracy; a solve's own warnings are shown elsewhere.
const withNotes = { exploitability_pct: 1, storage_note: 'rounded', warnings: ['guessed'], file_info: { notes: ['to study'] }, spot: {} };
eq('file notes', U.usedRows(withNotes).filter((x) => x[0] === 'Note').map((x) => x[1]), ['rounded', 'guessed', 'to study']);
eq('no file', U.fileNotes({ warnings: ['x'] }), []);
// Solved again, nothing of it stands any more, whatever the file had said; how the spot is stored does, and a solve's own warnings.
const fromFile = { ...withNotes, file_info: { notes: ['to study', 'IP plays as the player model "nit" here'], contents: 'strategy', solved_with: [{}], accuracy_of: 'average' } };
const again = U.solvedOverFile(fromFile);
eq('solved over a file', [U.usedRows(again).filter((x) => x[0] !== 'Accuracy' && x[0] !== 'Payouts').map((x) => x[1]).slice(0, 1), U.fileNotes(again), U.fileHolds(again), U.answerSays(again).map((w) => w.text)], [['rounded'], ['rounded'], '', ['Rounded.']]);
eq('solved over a solve', U.solvedOverFile({ warnings: ['x'], run: {} }), { warnings: ['x'], run: {} });
// A solve's own stand there too, once, the serious ones out; not those with a badge.
const warned = { exploitability_pct: 1, warnings: ['stack 10.5: rounded', 'on the CPU', 'not saved: no room'], run: { device_warning: 'on the CPU' }, spot: {} };
eq('a solve\'s warnings', U.usedRows(warned).filter((x) => x[0] === 'Note'), [['Note', 'Not saved: no room.', '', true], ['Note', 'Stack 10.5: rounded.', '', false]]);
// An opened 3-way file: its warnings, then what the file says.
const file3 = { warnings: [{ code: 'amount_rounded', message: 'pot: rounded.' }], storage_note: 'held in 16 bits', file_info: { notes: ['saved in 16 bits', 'to study'] } };
eq('an opened 3-way file', U.answerSays(file3), [{ text: 'Pot: rounded.', serious: false }, ...['Held in 16 bits.', 'Saved in 16 bits.', 'To study.'].map((text) => ({ text, serious: false, file: true }))]);
// A storage without averages that stopped above the accuracy: once in the list of settings, once under the Solve button, with an opened file solved on too.
const swings = { exploitability_pct: 1, last_iterate_note: 'stopped above its target: storage low_memory keeps no average strategy', spot: {} };
eq('a last iterate', [U.usedRows(swings).filter((x) => x[0] === 'Note').map((x) => x[1]), U.solveSays(swings).map((w) => w.text), U.fileNotes({ ...swings, file_info: { notes: ['a file'] } }), U.solveSays({})],
  [[swings.last_iterate_note], ['Stopped above its target: storage low_memory keeps no average strategy.'], [swings.last_iterate_note, 'a file'], []]);
eq('a note sent twice stands once', U.fileNotes({ storage_note: 'held in 16 bits', file_info: { notes: ['held in 16 bits', 'to study'] } }), ['held in 16 bits', 'to study']);
const study = { exploitability_pct: 1, file_info: { contents: 'strategy' }, spot: {} };
eq('strategies only', [U.answerSays(study).map((w) => w.text), U.usedRows(study)[1].slice(0, 2), U.fileHolds({ file_info: { contents: 'full' } })], [['Strategies only: to study; solving on starts anew.'], ['File', 'strategies only: to study; solving on starts anew'], '']);
eq('a 3-way solve', U.answerSays({}), []);
// The page of a 2-way file opened after a solve does not keep that solve's accuracy line.
const opens = readFileSync(path.join(jsDir, 'postflop.js'), 'utf8').split('async function openTree(')[1].split('\n  }\n')[0];
eq('opening a file takes the line away', /solveInfo = r;\s*accEl\.hidden = true;/.test(opens), true);

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
