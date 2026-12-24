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
    { street: 'flop', player: 'OOP', kind: 'bet', sizes: ['b33', 'b75'], use: { b33: 0.44, b75: 0.18 } },
    { street: 'flop', player: 'IP', kind: 'raise', sizes: ['r33', 'r83', 'allin'], use: { r33: 0.07, r83: 0.04, allin: 0.01 } },
    { street: 'river', player: 'IP', kind: 'bet', sizes: ['b75'] },
    { street: 'turn', player: 'OOP', kind: 'donk', sizes: ['b50'], use: { b50: 0.19 } },
  ],
  ev_lost: { oop_bb: 0.021, ip_bb: 0.014, oop_pct_pot: 0.4, ip_pct_pot: 0.2 },
  rich: { ev: { oop_bb: 3.524, ip_bb: 2.376 }, exploitability_pct: 0.48, nodes: 2100000 },
  simplified: { ev: { oop_bb: 3.503, ip_bb: 2.362 }, exploitability_pct: 0.45, nodes: 900000 },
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

eq('rows: street order', b.rows.map((r) => r.slot), ['flop OOP bet', 'flop IP raise', 'turn OOP donk', 'river IP bet']);
eq('rows: street cell once per street', b.rows.map((r) => r.first), [true, false, true, true]);
eq('rows: decisions by position', b.rows.map((r) => r.decision), ['BB bet', 'BTN raise', 'BB donk', 'BTN bet']);
eq('sizes: most aggressive first', b.rows[0].sizes.map((s) => s.text), ['b75', 'b33']);
eq('sizes: all-in first, then raises big to small', b.rows[1].sizes.map((s) => s.text), ['All-in', 'r83', 'r33']);
eq('chips: % of the time', b.rows[0].sizes.map((s) => s.useText), ['18% of the time', '44% of the time']);
eq('chips: all-in colour is the all-in purple', b.rows[1].sizes[0].color, '#6616BB');
eq('bar: widths in order', b.rows[0].bar.map((x) => x.width), [18, 44]);
eq('bar: rest is the remainder', Math.round(b.rows[0].rest * 100), 38);
eq('no use: chips without a number, no bar', [b.rows[3].sizes[0].useText, b.rows[3].bar, b.rows[3].rest], [null, [], null]);
eq('EV lost comes from the last round', [b.rows[0].evLost, b.rows[0].evLostPot], ['0.012bb', '0.2%']);
eq('EV lost missing: the cell is left out', [b.rows[2].evLost, b.rows[2].evLostPot], [null, null]);
eq('dropped: by loss, biggest first', b.dropped[0].sizes.map((s) => [s.text, s.evLost]), [['b50', '0.006bb'], ['b150', '0.004bb'], ['b100', '0.002bb']]);
eq('dropped: title', b.dropped[0].title, 'Flop, BB bet');
eq('dropped: empty slots not listed', b.dropped.length, 1);
eq('strip', b.strip.map((s) => s.value), ['0.48%', '0.45%', '2.1M → 0.9M', '312 s']);
eq('players', b.players.map((p) => [p.player, p.full, p.chosen, p.lost, p.lostPot]), [['BB', '3.524bb', '3.503bb', '0.021bb', '0.4%'], ['BTN', '2.376bb', '2.362bb', '0.014bb', '0.2%']]);
eq('facts', b.facts, [['Board', 'Ks7d2c'], ['Pot', '5.9bb'], ['Eff', '96.8bb'], ['Model', 'Chip EV']]);
eq('menu read back from the run', b.menu, { bets: ['b33', 'b50', 'b75', 'b25'], raises: ['r33', 'r55'] });
eq('gaps are listed', b.gaps.includes('EQ and EQR per player'), true);
eq('no middle dot in any text', JSON.stringify(b).includes(' · '), false);

// The request.
const form = { board: 'Ks7d2c', pot: 5.9, stack: 96.8, oop: 'AA', ip: 'KK', bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2, model: 'chip' };
const st = M.defaultState(form.board);
const req = M.requestOf(form, st, { rake: { fraction: 0.05 } });
eq('request: preset theta', [req.preset, req.pot_type, req.bets, req.streets, req.max_bets, req.max_raises, req.single], ['theta', undefined, undefined, ['flop'], 2, 1, ['river']]);
eq('request: spot', [req.spot.board, req.spot.oop_range, Object.keys(req.spot.bets), req.spot.rake.fraction], ['Ks7d2c', 'AA', ['flop', 'turn', 'river'], 0.05]);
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

process.stdout.write(JSON.stringify({ checks }));
