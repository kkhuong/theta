// Run by tests/preflop_settings.rs: the preflop setup forms' Advanced settings and payout models (web/app/js/
// preflopsettings.js, spot.js, cash.js, tourney.js) without a page. Exits 1 and prints the failures.
//
//   node tests/preflop_settings.mjs WEB_APP_JS_DIR OPS_JSON            the checks
//   node tests/preflop_settings.mjs WEB_APP_JS_DIR OPS_JSON --cases    JSON for the solver: what the forms send
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, opsFile, mode] = process.argv.slice(2);
// The forms ask the server for the operations' schemas and whether a size can be read; nothing else here.
const ops = readFileSync(opsFile, 'utf8');
// ui.js listens to the page when it is loaded; the forms' models never touch it.
globalThis.document ??= { addEventListener() {}, documentElement: { dataset: {}, style: {}, classList: { toggle() {} } } };
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.fetch = async (url, init) => {
  const name = new URL(url).pathname.split('/api/')[1];
  if (name === 'operations') return { ok: true, status: 200, json: async () => JSON.parse(ops) };
  if (name !== 'sizing_notation') throw new Error(`not in this test: ${name}`);
  const asked = JSON.parse(init.body);
  return { ok: true, status: 200, json: async () => ({ result: Object.fromEntries(Object.entries(asked).map(([k, v]) => [k, v.map((t) => ({ valid: true, notation: t }))])) }) };
};
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const S = await load('preflopsettings.js');
const { usedPreflop } = await load('usedmodel.js');
const M = await load('advancedmodel.js');
const T = await load('spot.js');
const C = await load('cash.js');
const Q = await load('tourney.js');
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const refuses = async (name, run, arg, says) => { try { await run(); bad.push(`${name}: not refused`); } catch (e) { if ((arg && e.arg !== arg) || !e.message.includes(says)) bad.push(`${name}: ${e.arg}: ${e.message}`); } };

/** The three forms: fields -> { args, engine, context }. */
const tournament = async (x) => { const f = { ...T.defaultForm(), anteMode: 'bb', ante: 1, players: 3, stacks: [8, 14, 11], left: 3, payouts: '50, 30, 20', ante: 1, ...structuredClone(x) }; return { args: await T.argsOf(f), engine: T.engineOf(f), context: T.contextOfForm(f) }; };
const cash = async (x) => {
  const f = { ...C.defaultCashForm(), players: 3, stacks: [100, 140, 110], bb: 10, sb: 5, thirdBlind: false, straddle: false, rake: 5, rakeCap: 10, maxBet: '', maxRaises: '', increment: '', minBet: '', ...structuredClone(x) };
  return { args: await C.argsOf(f, await T.capSettings()), engine: f.engine === 'full' ? 'monte_carlo' : 'enumerated', context: C.contextOfForm(f) };
};
const quick = async (x) => { const f = { ...Q.defaultQuick(), anteKind: 'bb', ante: 2000, players: 3, stacks: [16000, 28000, 22000], left: 3, payouts: [50, 30, 20], ...structuredClone(x) }; return { args: await Q.requestOf(f), engine: 'enumerated', context: Q.contextOfForm(f) }; };

/** Every payout model of the Tournament form, and the same hand written by hand as an API call. */
const HAND = { stacks: [800, 1400, 1100], big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_blind_first' };
const field = { left: 6, mttMode: 'typed', mttText: '10, 33.5, 60' };
const others = [1000, 3350, 6000];
const pays = { payouts: [50, 30, 20] };
const MODELS = {
  'chip EV': [{ model: 'chip' }, { model: 'chip_ev' }],
  ICM: [{ model: 'icm' }, { model: 'icm', ...pays }],
  'tournament ICM': [{ model: 'icm', ...field }, { model: 'mtt_icm', ...pays, other_stacks: others }],
  'tournament ICM, HRC': [{ model: 'icm', ...field, more: { method: 'hrc' } }, { model: 'mtt_icm', ...pays, other_stacks: others, method: 'hrc' }],
  satellite: [{ model: 'satellite', satSeats: 2, satValue: 215 }, { model: 'satellite', seats: 2, seat_value: 215 }],
  'satellite with bubble cash': [{ model: 'satellite', satSeats: 1, satValue: 215, satExtra: '100, 50' }, { model: 'satellite', seats: 1, seat_value: 215, extra: [100, 50] }],
  'satellite with bubble cash in a field': [{ model: 'satellite', satSeats: 4, satValue: 215, satExtra: '100', ...field }, { model: 'satellite', seats: 4, seat_value: 215, extra: [100], other_stacks: others }],
  'satellite, target stack': [{ model: 'satellite', satSeats: 1, satValue: 215, satExtra: '40', satTarget: 20 }, { model: 'satellite', seats: 1, seat_value: 215, extra: [40], milestone: { target: 2000 } }],
  FGS: [{ model: 'fgs', fgsAuto: false, fgsDepth: 1 }, { model: 'fgs', ...pays, depth: 1, depth_3way: 1 }],
  continuation: [{ model: 'continuation', contPlayers: 3, contSteps: 6, contPot: 2 }, { model: 'continuation', ...pays, players: 3, steps: 6, max_active: 2 }],
  'progressive KO': [{ model: 'icm', bountyMode: 'pko', bounties: [5, 10, 15], pkoFactor: 25 }, { model: 'icm', ...pays, bounty: { type: 'progressive', bounties: [5, 10, 15], factor: 0.25 } }],
};

/** The hands on which each setting, and each pair, is tried. `classes`: no card abstraction files are needed. */
const FULL = { engine: 'full', stacks: [6, 7, 6.5], bet: { ...T.defaultForm().bet, byClass: true, maxActive: 2 } };
const BASES = {
  'push or fold': () => ({ model: 'icm', iterations: 20 }),
  'full tree, exact': () => ({ ...FULL, model: 'icm', solver: 'enumerated' }),
  'full tree, Monte Carlo': () => ({ ...FULL, model: 'chip' }),
  'full tree, Monte Carlo, ICM': () => ({ ...FULL, model: 'icm' }),
  'full tree, Monte Carlo, field': () => ({ ...FULL, model: 'icm', ...field }),
  'push or fold, Monte Carlo': () => ({ model: 'icm', solver: 'monte_carlo' }),
};
const QUICKLY = { flops: 1, maxSpots: 1, flopIterations: 20, roundSamples: 2000, flopRounds: 1 };
const VALUES = {
  algorithm: ['cfr_plus'], sampling: ['explore', 'plain'], runouts: [1], seed: [7], bunching: ['none'], flopValues: ['leafnet'], method: ['hrc', 'de'], device: ['cpu', 'gpu'], memory: [2000],
  maxTotal: [3], maxTotalPost: [1], flopRounds: [1, 0], roundSamples: [500], flops: [2], maxSpots: [2], minFrequency: [30], flopBets: [{ flop: { size: '50' }, turn: { size: '50' } }], flopAllin: ['off'],
  flopCap: [1], flopMinBet: ['none', 2.5], flopTarget: [30], flopIterations: [30], flopFloor: [10], flopSmooth: [50], flopAverage: ['on'], flopDamping: [50], flopTournament: ['on'], leafIcm: ['on', 'off'] /* the hand with flop values has two players: Auto is the net for chips there */, flopThreeWay: ['on'],
};
const settings = S.preflopSettings();

/** One choice of settings: what the form sends, or why it stops; with what it greys out put in by force. */
async function choice(name, base, more) {
  const form = { ...base, more: { ...(base.more || {}), ...more } };
  const plain = await tournament({ ...base });
  const ctx = { ...form.more, ...plain.context };
  const out = { name: `${name}: ${Object.entries(more).map(([k, v]) => `${k}=${JSON.stringify(v)}`).join(', ')}`, engine: plain.engine };
  const idle = M.idleOf(settings, ctx);
  if (idle.length) out.why = idle.map(([s, w]) => `${s.label}: ${w}`).join('; ');
  try { out.args = (await tournament(form)).args; } catch (e) { out.stopped = e.message; }
  if (idle.length || out.stopped) {
    // The same without the reasons.
    const forced = structuredClone(out.args || plain.args);
    try {
      for (const s of out.stopped ? M.changedOf(settings, ctx) : idle.map((x) => x[0])) {
        const v = form.more[s.key];
        if (s.arg.startsWith('postflop.') && s.key !== 'flopValues' && !forced.postflop) continue;
        if (s.send) s.send(v, forced, form.more); else M.sendSettings([{ ...s, off: undefined, options: s.options?.map((o) => o.slice(0, 3)), check: undefined }], form.more, forced);
      }
      // Rounds deal hands of their own, which moves the random numbers of the rest: without them, only the values are left.
      if (idle.some((x) => x[0].key === 'flopValues') && forced.postflop) forced.postflop.round_iterations = 0;
      out.forced = forced;
      out.plain = plain.args;
    } catch { /* it cannot even be written */ }
  }
  return out;
}

if (mode === '--cases') {
  const cases = [];
  for (const [name, [form, equity]] of Object.entries(MODELS)) cases.push({ name, form: (await tournament(form)).args, api: { ...HAND, equity } });
  const single = [];
  const pairs = [];
  const keys = Object.keys(VALUES);
  for (const [name, make] of Object.entries(BASES)) {
    const base = make();
    single.push({ name, plain: true, ...(await tournament(base)) });
    for (const k of keys) for (const v of VALUES[k]) single.push(await choice(name, base, { [k]: v }));
    for (const [i, a] of keys.entries()) for (const b of keys.slice(i + 1)) if (!a.startsWith('flop') || a === 'flopValues') pairs.push(await choice(name, base, { [a]: VALUES[a][0], [b]: VALUES[b][0] }));
  }
  // With the flops valued: each other setting on top.
  const valued = [];
  for (const [name, how] of [['leaf net', { flopValues: 'leafnet', roundSamples: 2000 }], ['flop solves', { flopValues: 'realization', ...QUICKLY }], ['flop solves, 2 rounds', { flopValues: 'realization', ...QUICKLY, flopRounds: 2 }]]) {
    for (const model of ['chip', 'icm']) {
      const base = { ...FULL, players: 2, stacks: [6, 6], left: 2, payouts: '70, 30', model, more: how };
      const at = `${name}, ${model}`;
      valued.push({ name: at, plain: true, ...(await tournament(base)) });
      for (const k of keys) { const v = VALUES[k].find((x) => String(x) !== String(how[k])); if (k !== 'flopValues' && v !== undefined) valued.push(await choice(at, base, { [k]: v })); }
    }
  }
  const c = { 'cash, preflop': await cash({ more: { maxTotal: 40, bunching: 'none' } }), 'cash, whole hand': await cash({ engine: 'full', bet: { ...T.defaultForm().bet, byClass: true }, more: { maxTotal: 40, maxTotalPost: 20, runouts: 2 } }), quick: await quick({ more: { algorithm: 'cfr_plus', seed: 3 } }) };
  writeFileSync(1, JSON.stringify({ cases, single, pairs, valued, forms: c }));
  process.exit(0);
}

// ---------- the forms' contexts are the requests' ----------
const FORMS = [];
for (const engine of ['pushfold', 'full']) for (const solver of ['auto', 'monte_carlo', 'enumerated']) for (const [name, [x]] of Object.entries(MODELS)) for (const postflop of [true, false]) FORMS.push([`${engine}, ${solver}, ${name}, ${postflop}`, tournament, { ...x, more: {}, engine, solver, postflop }]);
for (const tree of ['simple', 'general', 'script']) for (const post of ['quick', 'off', 'basic', 'general']) for (const engine of ['full', 'preflop']) {
  const bet = { ...T.defaultForm().bet, tree, post, script: { source: 'function x() {}', settings: {}, path: '' } };
  FORMS.push([`cash, ${engine}, ${tree}, ${post}`, cash, { bet, engine }]);
  if (engine === 'full') FORMS.push([`tournament, ${tree}, ${post}`, tournament, { bet, engine, model: 'chip' }]);
}
FORMS.push(['quick', quick, {}]);
for (const [name, make, x] of FORMS) {
  const { args, engine, context } = await make(x);
  const want = S.contextOf(args, engine);
  // A script plays after the flop itself; the enumerated engine never does.
  if (!context.mc || context.tree === 'script') want.post = context.post;
  eq(`context: ${name}`, context, want);
}

// ---------- sent and read back ----------
for (const [name, make, unit, chips, x] of [['tournament', tournament, 'bb', 100, { ...FULL, model: 'chip' }], ['cash', cash, '$', 1, { engine: 'full' }]]) {
  const list = S.preflopSettings({ unit, chips });
  for (const [k, vs] of Object.entries(VALUES)) for (const v of vs) {
    const more = { ...(k.startsWith('flop') && k !== 'flopValues' || ['roundSamples', 'maxSpots', 'minFrequency'].includes(k) ? { flopValues: 'realization', ...(k === 'flopAverage' || k === 'flopDamping' ? { flopRounds: 3 } : {}) } : {}), [k]: v };
    const { context } = await make({ ...x, more: {} });
    if (list.find((s) => s.key === k).off?.({ ...more, ...context })) continue;
    const { args, engine } = await make({ ...x, more });
    eq(`${name}, ${k} read back`, S.moreFrom({ ...args, engine }, { unit, chips }), more);
  }
}
// The smallest bet a hand brings for its flop solves, in its own chips: read in big blinds, sent back whole (thirds too), and said in "Solved with".
for (const [blind, own, said] of [[3, 5, '1.667 bb'], [1000, 2500, '2.5 bb'], [1, 2.5, '2.5 bb'], [100, 'none', 'none'], [100, 100, null]]) {
  const hand = (postflop) => ({ engine: 'monte_carlo', big_blind: blind, stacks: [20 * blind, 20 * blind], tree: { type: 'general' }, postflop: { type: 'realization', ...postflop } });
  const came = hand({ caps: { min_bet: own } });
  const again = S.applySettings(hand({}), 'monte_carlo', S.moreFrom(came));
  const row = usedPreflop({ args: came, engine: 'monte_carlo' }).find((r) => r[0] === 'Also changed')?.[1];
  eq(`a smallest bet of ${own} at ${blind}`, [again.postflop.caps?.min_bet, row], said ? [own, `Smallest bet in the flop solves: ${said}`] : [undefined, undefined]);
}
// The rules of a file that was solved by others (amounts.js AMOUNTS): kept by the form, and said by its solve.
for (const make of [tournament, cash]) eq('the rules of a file', S.moreFrom({ ...(await make({ engine: 'full', more: { rules: 'hrc' } })).args, engine: 'monte_carlo' }).rules, 'hrc');
// And how finely it counts chips, where a new hand is counted otherwise.
for (const make of [tournament, cash]) {
  const solve = async (more) => (await make({ engine: 'full', more })).args;
  eq('how finely a file counts chips', [S.moreFrom({ ...(await solve({ parts_of_a_chip: 100 })), engine: 'monte_carlo' }).parts_of_a_chip, 'parts_of_a_chip' in (await solve({}))], [100, false]);
}
const plain = (await tournament({ model: 'icm' })).args;
eq('nothing changed, nothing sent', ['algorithm', 'seed', 'bunching', 'device', 'runouts', 'sampling', 'memory_mb', 'postflop'].filter((k) => k in plain), []);
eq('caps in chips', (await tournament({ ...FULL, model: 'chip', more: { maxTotal: 4.5, maxTotalPost: 2 } })).args.tree.max_bet_total, 450);
eq('caps in $', (await cash({ engine: 'full', more: { maxTotalPost: 20 } })).args.postflop.postflop_max_bet_total, 20);
eq('a script holds the cap after the flop', (await cash({ engine: 'full', bet: { ...T.defaultForm().bet, tree: 'script', script: { source: 'x', settings: {}, path: '' } }, more: { maxTotalPost: 20 } })).args.tree.postflop_max_bet_total, 20);

// ---------- refused, with the field ----------
await refuses('seed', () => quick({ more: { algorithm: 'cfr_plus', seed: 1.5 } }), 'seed', 'whole number');
await refuses('GPU with bunching', () => tournament({ more: { device: 'gpu' } }), 'device', 'bunching off');
await refuses('target stack', () => tournament({ model: 'satellite', satTarget: -1, satSeats: 1 }), 'equity.milestone.target', 'above 0');
await refuses('continuation in a field', () => tournament({ model: 'continuation', left: 9 }), null, 'everyone left has to sit here');
await refuses('continuation, players', () => tournament({ model: 'continuation', contPlayers: 7 }), 'equity.players', 'from 2 to 4');
// A look at a model that holds only this table keeps the field's players left.
const looked = { ...T.defaultForm(), anteMode: 'bb', ante: 1, players: 6, left: 120, model: 'icm' };
const seen = ['fgs', 'continuation', 'icm'].map((m) => { T.changeModel(looked, () => { looked.model = m; }); return looked.left; });
looked.model = 'satellite';
for (const target of [60, '']) { T.changeModel(looked, () => { looked.satTarget = target; }); seen.push(looked.left); }
eq('players left comes back', seen, [6, 6, 120, 6, 120]);
await refuses('every seat won', () => tournament({ model: 'satellite', satSeats: 3 }), null, 'already has a seat');

// ---------- the Preflop page's seat chance: a player's EV over the seat value, where that is his chance ----------
const Y = await load('payouts.js');
const { spotFromArgs } = await load('files.js');
// The page's own line; null leaves the column out.
const [, seatLine] = /const sat = (.*);/.exec(readFileSync(path.join(jsDir, 'preflop.js'), 'utf8'));
const seatOf = (spot) => new Function('spot', 'seatValueOf', `return ${seatLine};`)(spot, Y.seatValueOf);
const SEAT = { players: 3, left: 3, stacks: [8, 15, 10], model: 'satellite', satSeats: 1, satValue: 100, satExtra: '', bountyMode: 'none' };
for (const [name, x, want] of [
  ['no cash', {}, 100], ['cash for the next place', { satExtra: '60' }, null], ['cash as large as a seat', { satExtra: '100' }, null], ['cash of 0', { satExtra: '0' }, 100],
  ['two seats', { satSeats: 2 }, 100], ['a knockout bounty', { bountyMode: 'ko', koAmount: 20 }, null], ['a bounty of 0', { bountyMode: 'ko', koAmount: 0 }, 100],
  ['progressive bounties', { bountyMode: 'pko', bounties: [10, 20, 10] }, null], ['a mystery bounty', { bountyMode: 'mystery', mysteryPool: 100, mysteryEnvelopes: 4 }, null],
  ['a target stack', { satTarget: 20 }, 100], ['a target stack with cash', { satTarget: 20, satExtra: '60' }, null], ['FGS', { satFgs: true }, 100], ['FGS with cash', { satFgs: true, satExtra: '60' }, null],
  ['FGS with cash as large as a seat', { satFgs: true, satExtra: '100' }, null],
]) {
  const spot = await T.spotOf({ ...T.defaultForm(), anteMode: 'bb', ante: 1, ...SEAT, ...x });
  eq(`seat chance, ${name}`, seatOf(spot), want);
}
// An opened file that is not ours: its arguments alone, without the form.
// The method of a tournament's ICM: "auto" is sent as nothing, however the field changes, and a method by hand stays; opened again, both are as they were.
for (const method of ['auto', 'hrc', 'de']) {
  const more = method === 'auto' ? {} : { method };
  const f = { ...T.defaultForm(), anteMode: 'bb', ante: 1, players: 3, stacks: [8, 14, 11], payouts: '50, 30, 20', ante: 1, model: 'icm', mttMode: 'typed', more };
  const g = { ...Q.defaultQuick(), anteKind: 'bb', ante: 2000, players: 3, stacks: [16000, 28000, 22000], payouts: [50, 30, 20], fieldMode: 'list', more: { ...more } };
  for (const left of [20, 21, 120, 20]) {
    f.left = g.left = left;
    f.mttText = Array(left - 3).fill(20).join(', ');
    g.fieldText = Array(left - 3).fill(20000).join('\n');
    for (const [form, args] of [['Tournament', await T.argsOf(f)], ['quick', await Q.requestOf(g)]]) {
      eq(`${form}, ${left} left, ${method}`, [args.equity.other_stacks?.length, args.equity.method ?? 'auto', S.moreFrom(args).method ?? 'auto'], [left - 3, method, method]);
    }
  }
}

const openedSeat = (equity) => seatOf(spotFromArgs({ stacks: [800, 1500, 1000], big_blind: 100, equity }, 'x', 'x.hrcz'));
eq('seat chance, opened', [{}, { bounty: { type: 'knockout', amount: 20 } }, { bounty: { type: 'progressive', bounties: [10, 20, 10], factor: 0.5 } }].map((b) => openedSeat({ model: 'icm', payouts: [100, 100], ...b })), [100, null, null]);
eq('seat chance, opened, with cash or a field', [openedSeat({ model: 'icm', payouts: [100, 60] }), openedSeat({ model: 'mtt_icm', payouts: [100, 100, 100], other_stacks: [900, 900] }), openedSeat({ model: 'mtt_icm', payouts: [100, 100], other_stacks: [900], other_bounty: 5 })], [null, 100, null]);

// ---------- the ICM page takes the tournament spot over: the cash behind the seats goes along, what it cannot hold is said ----------
const I = await load('icm.js');
const taken = (x) => { const { fields, lost } = I.fieldsFromSpot({ ...T.defaultForm(), anteMode: 'bb', ante: 1, ...SEAT, ...x }); return [I.prizesOf(fields), lost, fields.others]; };
for (const [name, x, want] of [
  ['seats', {}, [[100], [], '']], ['seats and cash', { satSeats: 2, satExtra: '60, 20' }, [[100, 100, 60, 20], [], '']],
  ['payouts', { model: 'icm', payouts: '50, 30, 20' }, [[50, 30, 20], [], '']],
  ['a field by its average', { left: 5, avgStack: 25 }, [[100], [], '25, 25']], ['a field typed in', { left: 9, mttMode: 'typed', mttText: '12, 30' }, [[100], [], '12, 30']],
  ['a knockout bounty', { satExtra: '60', bountyMode: 'ko', koAmount: 20 }, [[100, 60], ['the bounties'], '']], ['a bounty of 0', { bountyMode: 'ko', koAmount: 0 }, [[100], [], '']],
  ['progressive bounties', { bountyMode: 'pko', bounties: [10, 20, 10] }, [[100], ['the bounties'], '']], ['a mystery bounty', { bountyMode: 'mystery', mysteryPool: 100 }, [[100], ['the bounties'], '']],
  ['chip EV', { model: 'chip', payouts: '50, 30' }, [[50, 30], ['chip EV (the payouts are those left in its form)'], '']],
  ['a target stack', { satTarget: 20, bountyMode: 'ko', koAmount: 20 }, [[100], ['the target stack that wins a seat'], '']],
  ['FGS with bounties', { satFgs: true, bountyMode: 'ko', koAmount: 20 }, [[100], ['the bounties', 'the next hands (FGS)'], '']],
]) eq(`the ICM page, ${name}`, taken(x), want);

// A final table where everyone is paid plays for the higher prizes; nothing is at stake only where all that are left get the same.
for (const [prizes, left, want] of [[[50, 30, 20], 3, false], [[50, 30, 20], 2, false], [[50, 30, 30], 3, false], [[60, 40], 3, false], [[100], 2, false], [[100, 100, 100], 3, true], [[100, 100, 100], 2, true], [[100, 100], 3, false], [[100, 100, 60], 3, false], [[100, 100, 60], 2, true]]) eq(`at stake: ${prizes}, ${left} left`, I.nothingAtStake(prizes, left), want);
// The page itself asks that before it refuses, and nothing else.
const icmPage = readFileSync(path.join(jsDir, 'icm.js'), 'utf8').split('async function calculate()')[1].split('} catch (e) {')[0];
eq('the ICM page refuses', [...icmPage.matchAll(/if \((.*?)\) throw/g)].map((m) => m[1]).filter((x) => /paid|payouts\.length|Stake/.test(x)), ['nothingAtStake(payouts, all.length)']);

// ---------- the rest ----------
eq('a hand with flop values cannot be sampled on', [!!S.notSampledOn({ postflop: { type: 'leafnet' } }), !!S.notSampledOn({ postflop: { type: 'realization' } }), S.notSampledOn({ postflop: { type: 'basic' } }), S.notSampledOn({})], [true, true, '', '']);
// Under payouts a leaf net left alone is the server's choice, the net for payouts; the net for chips is asked for by name.
for (const [v, sent] of [[undefined, undefined], ['on', true], ['off', false]]) eq(`which leaf net: ${v}`, (await tournament({ ...FULL, model: 'icm', more: { flopValues: 'leafnet', ...(v ? { leafIcm: v } : {}) } })).args.postflop, { type: 'leafnet', ...(sent === undefined ? {} : { icm: sent }) });
eq('chip EV twin', S.chipTwin({ equity: { model: 'icm' }, postflop: { type: 'leafnet', icm: true, rounds: 3 } }), { equity: { model: 'chip_ev' }, postflop: { type: 'leafnet', rounds: 3 } });
for (const s of settings) if (!s.help || /[—·]/.test(s.help + s.label)) bad.push(`${s.key}: help`);

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
