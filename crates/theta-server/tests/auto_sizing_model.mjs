// Run by tests/auto_sizing_model.rs: drives the Auto sizes model (web/app/js/autosizingmodel.js) in node and prints
// {checks: [{name, ok, got, want}]}.   node tests/auto_sizing_model.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'autosizingmodel.js')).href);
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });

// The shape postflop_auto_sizing returns (theta-study spots/auto_sizing.rs): sizes ascending, use per size, stages with rounds.
const result = {
  chosen: [
    { street: 'flop', player: 'OOP', kind: 'bet', sizes: ['b33', 'b75'], use: { b33: 0.44, b75: 0.18 }, split: { b75: 0.18, b33: 0.44, check: 0.38 } },
    { street: 'flop', player: 'IP', kind: 'raise', sizes: ['r33', 'r83', 'allin'], use: { r33: 0.07, r83: 0.04, allin: 0.01 }, split: { allin: 0.01, r83: 0.04, r33: 0.07, call: 0.5, fold: 0.38 } },
    { street: 'river', player: 'IP', kind: 'bet', sizes: ['b75'] },
    { street: 'turn', player: 'OOP', kind: 'donk', sizes: ['b50'], use: { b50: 0.19 }, split: { b50: 0.19, check: 0.81 } },
  ],
  ev_lost: { oop_bb: 0.021, ip_bb: 0.014, oop_pct_pot: 0.4, ip_pct_pot: 0.2 },
  rich: { ev: { oop_bb: 3.524, ip_bb: 2.376 }, exploitability_pct: 0.48, nodes: 2100000, decisions: [
    { path: 'r:0', player: 'OOP', oop: { ev_bb: 3.524, eq: 0.5512, eqr: 1.0836 }, ip: { ev_bb: 2.376, eq: 0.4488, eqr: 0.8973 },
      actions: [{ action: 'check', size: 'check', frequency: 0.4 }, { action: 'bet', size: 'b33', frequency: 0.3 }, { action: 'bet', size: 'b50', frequency: 0.2 }, { action: 'bet', size: 'allin', frequency: 0.1 }] },
    { path: 'r:0:c', player: 'IP', oop: { ev_bb: 2.9, eq: 0.5, eqr: 0.983 }, ip: { ev_bb: 3, eq: 0.5, eqr: 1.017 }, actions: [{ action: 'check', size: 'check', frequency: 1 }] }] },
  simplified: { ev: { oop_bb: 3.503, ip_bb: 2.362 }, exploitability_pct: 0.45, nodes: 900000, decisions: [
    { path: 'r:0', player: 'OOP', oop: { ev_bb: 3.503, eq: 0.5512, eqr: 1.0772 }, ip: { ev_bb: 2.362, eq: 0.4488, eqr: 0.892 },
      actions: [{ action: 'check', size: 'check', frequency: 0 }, { action: 'bet', size: 'b33', frequency: 1 }] },
    { path: 'r:0:c', player: 'IP', oop: { ev_bb: null, eq: null, eqr: null }, ip: { ev_bb: null, eq: null, eqr: null }, actions: [{ action: 'check', size: 'check', frequency: null }] }] },
  stages: [{ street: 'flop', stage: 'bets', rounds: [
    { round: 1, slots: [{ slot: 'flop OOP bet', nodelocked_loss_bb: 0.5, dropped: [{ size: 'b100', ev_lost_bb: 0.002 }] }] },
    { round: 2, slots: [
      { slot: 'flop OOP bet', nodelocked_loss_bb: 0.012, nodelocked_loss_pct_pot: 0.2, dropped: [{ size: 'b100', ev_lost_bb: 0.002 }, { size: 'b50', ev_lost_bb: 0.006 }, { size: 'b150', ev_lost_bb: 0.004 }] },
      { slot: 'flop IP raise', nodelocked_loss_bb: 0.009, nodelocked_loss_pct_pot: 0.2, dropped: [] },
    ] }] }],
  handle: 'h1', seconds: 312.4,
  settings: { units: 'chip EV', streets: ['flop'], menus: [{ street: 'flop', bets: ['b33', 'b50', 'b75'], leads: ['b25'], raises: ['r33', 'r55', 'allin'] }] },
};
const b = M.buildResult(result, { pos: { oop: 'BB', ip: 'BTN' }, board: 'Ks7d2c', pot: 5.9, stack: 96.8 });

eq('rows: street order', b.rows.map((r) => r.slot), ['flop OOP bet', 'flop IP raise', 'turn OOP donk']);
eq('rows: a decision nobody gets to has none', b.rows.some((r) => r.slot === 'river IP bet'), false);
eq('rows: street cell once per street', b.rows.map((r) => r.first), [true, false, true]);
eq('rows: decisions by position', b.rows.map((r) => r.decision), ['BB bet', 'BTN raise', 'BB donk']);
eq('sizes: most aggressive first', b.rows[0].sizes.map((s) => s.text), ['b75', 'b33']);
eq('sizes: all-in first, then raises big to small', b.rows[1].sizes.map((s) => s.text), ['All-in', 'r83', 'r33']);
eq('chips: % of the time', b.rows[0].sizes.map((s) => s.useText), ['18% of the time', '44% of the time']);
eq('chips: all-in colour is the all-in purple', b.rows[1].sizes[0].color, '#6616BB');
eq('bar: widths in order, then the check', b.rows[0].bar.map((x) => [x.label, x.width]), [['b75', 18], ['b33', 44], ['Check', 38]]);
eq('bar: a raise decision ends with call and fold', b.rows[1].bar.map((x) => x.label), ['All-in', 'r83', 'r33', 'Call', 'Fold']);
eq('chips: check, call and fold beside the sizes', b.rows[1].passive.map((s) => [s.text, s.useText, s.color]), [['Call', '50% of the time', '#A5C9A2'], ['Fold', '38% of the time', '#6DA2C0']]);
eq('decisions: by position', b.decisions.map((d) => d.title), ['BB first to act', 'BTN after a check']);
eq('decisions: both menus, most aggressive first', b.decisions[0].menus.map((m) => [m.name, m.actions.map((a) => [a.text, a.use])]),
  [['Full menu', [['All-in', 0.1], ['b50', 0.2], ['b33', 0.3], ['Check', 0.4]]], ['Chosen', [['b33', 1], ['Check', 0]]]]);
eq('decisions: no hands left, no actions', b.decisions[1].menus[1].actions, []);
eq('values: EQ and EQR, full menu and chosen', b.players.map((p) => [p.eqFull, p.eq, p.eqrFull, p.eqr]), [['55.1%', '55.1%', '108.4%', '107.7%'], ['44.9%', '44.9%', '89.7%', '89.2%']]);
eq('values after a check: no number for a player with no hands', b.after[0].players.map((p) => [p.player, p.evFull, p.ev, p.eqFull, p.eq, p.eqr]), [['BB', '2.9bb', null, '50%', null, null], ['BTN', '3bb', null, '50%', null, null]]);
const old = M.buildResult({ ...result, rich: { ...result.rich, decisions: undefined }, simplified: { ...result.simplified, decisions: undefined } }, {});
const bare = M.buildResult({ ...result, chosen: result.chosen.map(({ split, use, ...c }) => c) }, {}).rows[3];
eq('no use: chips without a number, no bar', [bare.sizes[0].useText, bare.bar, bare.passive], [null, [], []]);
eq('an answer without decisions still draws', [old.decisions, old.after, old.players[0].eq, old.players[0].full], [[], [], null, '3.524bb']);
eq('EV lost comes from the last round', [b.rows[0].evLost, b.rows[0].evLostPot], ['0.012bb', '0.2%']);
eq('EV lost missing: the cell is left out', [b.rows[2].evLost, b.rows[2].evLostPot], [null, null]);
const capped = M.buildResult(result, { maxBet: 25, stack: 96.8 });
eq('a largest bet: the all-in of the menu is that bet', [capped.rows[1].sizes[0].text, capped.rows[1].bar[0].label, capped.decisions[0].menus[0].actions[0].text], ['Max bet', 'Max bet', 'Max bet']);
eq('a largest bet over the stack: the all-in is an all-in', M.buildResult(result, { maxBet: 100, stack: 96.8 }).rows[1].sizes[0].text, 'All-in');
eq('% of pot: one form, no signed zero', M.buildResult({ ...result, ev_lost: { oop_bb: -0.035, ip_bb: 0, oop_pct_pot: -0.583, ip_pct_pot: -0.001 }, seconds: 0.34 }, {}).players.map((p) => p.lostPot), ['−0.6%', '0.0%']);
eq('time: a short run has a decimal', M.buildResult({ ...result, seconds: 0.34 }, {}).strip[3].value, '0.3 s');
eq('spot facts from the form', M.spotFacts({ board: 'Ks7d2c', pot: '5.9', stack: 96.8 }), [['Board', 'Ks7d2c'], ['Pot', '5.9bb'], ['Eff', '96.8bb']]);
eq('dropped: by loss, biggest first', b.dropped[0].sizes.map((s) => [s.text, s.evLost]), [['b50', '0.006bb'], ['b150', '0.004bb'], ['b100', '0.002bb']]);
eq('dropped: title', b.dropped[0].title, 'Flop, BB bet');
eq('dropped: empty slots not listed', b.dropped.length, 1);
eq('strip', b.strip.map((s) => s.value), ['0.48%', '0.45%', '2.1M → 0.9M', '312 s']);
eq('players', b.players.map((p) => [p.player, p.full, p.chosen, p.lost, p.lostPot]), [['BB', '3.524bb', '3.503bb', '0.021bb', '0.4%'], ['BTN', '2.376bb', '2.362bb', '0.014bb', '0.2%']]);
eq('facts', b.facts, [['Board', 'Ks7d2c'], ['Pot', '5.9bb'], ['Eff', '96.8bb'], ['Model', 'Chip EV']]);
eq('menu read back from the run', b.menu, { bets: ['b33', 'b50', 'b75', 'b25'], raises: ['r33', 'r55'] });
eq('no middle dot in any text', JSON.stringify(b).includes(' · '), false);

// Progress.
const mark = { street: 'flop', stage: 'bets', round: 1, rounds: 2, part: 'solve', step: 1, steps: 5, fraction: 0.05 };
eq('progress: before the first report', M.progressOf(null, 3.4), { fraction: null, label: '3 s' });
eq('progress: stage, round, exploitability, time', M.progressOf({ iterations: 40, exploitability_pct: 0.84, auto_sizing: mark }, 12), { fraction: 0.05, label: 'Flop bets 1/2, 0.84%, 12 s' });
eq('progress: measuring', M.progressOf({ auto_sizing: { ...mark, part: 'measure', fraction: 0.2 } }, 12), { fraction: 0.2, label: 'Flop bets 1/2, EV lost, 12 s' });
eq('progress: the weaker side beside it', M.progressOf({ iterations: 40, exploitability_pct: 0.84, weaker_side: { player: 'oop', gain_pct: 1.2 }, auto_sizing: mark }, 12).label.includes('0.84% (weaker side: out of position, 1.20%), 12 s'), true);
eq('progress: the last solve', M.progressOf({ iterations: 0, exploitability_pct: 90, auto_sizing: { ...mark, street: null, stage: 'chosen', fraction: 0.8 } }, 60).label, 'Chosen sizes, 60 s');

// The request.
const form = { board: 'Ks7d2c', pot: 5.9, stack: 96.8, oop: 'AA', ip: 'KK', bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2, model: 'chip' };
const st = M.defaultState(form.board);
const req = M.requestOf(form, st, { rake: { fraction: 0.05 } });
eq('request: preset theta', [req.preset, req.pot_type, req.bets, req.streets, req.max_bets, req.max_raises, req.single], ['theta', undefined, undefined, ['flop'], 2, 1, ['river']]);
eq('request: spot', [req.spot.board, req.spot.oop_range, Object.keys(req.spot.bets), req.spot.rake.fraction], ['Ks7d2c', 'AA', ['flop', 'turn', 'river'], 0.05]);
eq('request: the form\'s accuracy, iterations and threads', (({ accuracy, max_iterations, threads }) => [accuracy, max_iterations, threads])(M.requestOf({ ...form, accuracy: 1, maxIterations: 200, threads: 2 }, st).spot), [1, 200, 2]);
eq('request: blank leaves the defaults', ['accuracy', 'max_iterations', 'threads'].filter((k) => k in M.requestOf({ ...form, accuracy: '', maxIterations: '', threads: 0 }, st).spot), []);
eq('request: gtow preset with pot type', (({ preset, pot_type }) => [preset, pot_type])(M.requestOf(form, { ...st, preset: 'gtow_mtt8_100_3bp' })), ['gtow_mtt8_100', '3bp']);
const cu = M.requestOf(form, { ...st, preset: 'custom', custom: true, bets: [33, 75], raises: [55] });
eq('request: custom menu with all-in', [cu.bets, cu.raises, cu.preset], ['33,75,a', '55,a', undefined]);
let msg = null;
try { M.requestOf({ ...form, model: 'icm' }, st); } catch (e) { msg = e.message; }
eq('request: icm refused', /chip EV/.test(msg), true);
eq('state: streets before the board are dropped', M.cleanState({ streets: ['flop', 'turn'] }, 'Ks7d2cJh').streets, ['turn']);
const run = { preset: 'gtow_hu_60_3bp', menu: { bets: ['b33', 'b66'], raises: ['r50'] } };
const preset = { ...M.defaultState('Ks9s4d2c7h'), preset: 'gtow_hu_60_3bp' };
eq('menu: a preset shows every size of its own run', M.menuOf(preset, run), { bets: [33, 66], raises: [50] });
eq('menu: unknown before its run', M.menuOf({ ...preset, preset: 'gtow_simple' }, run), null);
eq('menu: Theta shows its own list', M.menuOf({ ...preset, preset: 'theta' }, run), { bets: M.THETA_BETS, raises: M.THETA_RAISES });
eq('menu: a size without a fixed chip gets one', M.chipsOf(M.RAISE_MENU, [50]), [33, 50, 55, 75, 83, 100, 120, 150]);
eq('state: a custom menu keeps such a size', M.cleanState({ custom: true, preset: 'custom', bets: [66, 33], raises: [50, 'x'] }).raises, [50]);
const neg = M.buildResult({ chosen: [], ev_lost: { oop_bb: -0.0004, ip_bb: -0.098, oop_pct_pot: -0.02, ip_pct_pot: -0.49 } }, {}).players;
eq('a gain reads with the minus sign, and no minus zero', neg.map((x) => [x.lost, x.lostPot]), [['0bb', '0.0%'], ['−0.098bb', '−0.5%']]);
eq('state: max sizes clamped', [M.cleanState({ maxBets: 9, maxRaises: 0 }).maxBets, M.cleanState({ maxBets: 9, maxRaises: 0 }).maxRaises], [3, 1]);

// Stop pressed before the job has its number: the cancel goes out as soon as it has (ui.js runJob; page globals stubbed).
const stub = new Proxy(function () {}, { get: (_, k) => (k === Symbol.toPrimitive ? () => '' : stub), apply: () => stub, set: () => true });
Object.assign(globalThis, { document: stub, window: globalThis, localStorage: { getItem: () => null, setItem() {} }, matchMedia: () => stub, addEventListener() {} });
const { runJob } = await import(pathToFileURL(path.join(jsDir, 'ui.js')).href);
const calls = [];
let stopped = false;
globalThis.fetch = async (url, init) => {
  const at = `${init?.method || 'GET'} ${String(url).replace(/^.*api\//, '')}`;
  calls.push(at);
  if (at.endsWith('/cancel')) stopped = true;
  const body = at === 'POST jobs/x' ? { job: 7 } : stopped ? { state: 'failed', error: 'stopped' } : calls.length > 5 ? { state: 'done', result: 1 } : { state: 'running' };
  return new Response(JSON.stringify(body), { status: 200, headers: { 'Content-Type': 'application/json' } });
};
const early = runJob('x', {}, null);
early.cancel();
eq('cancel before the job has its number still ends it', await early.promise.then((r) => r, (e) => e.message), 'stopped.');
eq('cancel before the job has its number: sent once', calls.filter((c) => c === 'POST jobs/7/cancel').length, 1);

process.stdout.write(JSON.stringify({ checks }));
