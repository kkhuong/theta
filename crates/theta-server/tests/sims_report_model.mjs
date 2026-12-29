// Run by tests/sims_report_model.rs: drives the Sims reports' model (web/app/js/simsreportmodel.js) in node on saved
// data (tests/data/sims_report: theta's six-flop report of results/settled_root_2026-12-18 and the K72 turn and river
// reads of results/k72_turn_river_reports_2026-12-18, both in chips, 1bb = 100) and prints one JSON object: every
// check as {name, ok, got, want}.
//
//   node tests/sims_report_model.mjs WEB_APP_JS_DIR DATA_DIR
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir, dataDir] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'simsreportmodel.js')).href);
const read = (f) => JSON.parse(fs.readFileSync(path.join(dataDir, f), 'utf8'));
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });
const near = (name, got, want, tol = 1e-6) => checks.push({ name, ok: got != null && Math.abs(got - want) <= tol, got, want });
const r1 = (x) => Math.round(x * 10) / 10;

// ---------- card groups: postflop_turn_cards's own groups on K72r, every card ----------
const tb = read('turn_bb.json');
const board = ['Ks', '7d', '2c'];
const diff = tb.cards.filter((c) => !isDeepStrictEqual(M.cardGroups(board, c.card), c.groups)).map((c) => c.card);
eq('cardGroups: the server\'s groups on all 49 turns of Ks7d2c', diff, []);
eq('cardGroups: A on K72 is an overcard', M.cardGroups(board, 'Ah'), ['overcard']);
eq('cardGroups: flush card (3rd of a suit)', M.cardGroups(['Ks', '7s', '2c'], 'Qs'), ['flush']);
eq('cardGroups: straight card on 9-8-4', M.cardGroups(['9h', '8d', '4c'], '6s'), ['straight']);
eq('cardGroups: river A on Ks7d2c4h: overcard and straight', M.cardGroups(['Ks', '7d', '2c', '4h'], 'As'), ['overcard', 'straight']);
eq('cardGroups: river 5 on Ks7d2c4h: straight', M.cardGroups(['Ks', '7d', '2c', '4h'], '5c'), ['straight']);
eq('cardGroups: river Q on Ks7d2c4h: blank', M.cardGroups(['Ks', '7d', '2c', '4h'], 'Qc'), ['blank']);

// ---------- textures ----------
eq('flopTexture: Ks7d2c', M.flopTexture(['Ks', '7d', '2c']), { high: 'K', pairing: 'unpaired', suits: 'rainbow', connected: false });
eq('flopTexture: Th9h6c connected two-tone', M.flopTexture(['Th', '9h', '6c']), { high: 'T', pairing: 'unpaired', suits: 'two-tone', connected: true });
eq('flopTexture: QsQd5c paired', M.flopTexture(['Qs', 'Qd', '5c']).pairing, 'paired');
eq('flopTexture: 6d5c4h low', M.flopTexture(['6d', '5c', '4h']).high, '9 or lower');
eq('flopTexture: Qs8s3s monotone', M.flopTexture(['Qs', '8s', '3s']).suits, 'monotone');

// ---------- report actions: bNN with the amount, rNN, All-in with the stack behind; most aggressive first ----------
const acts = M.reportActs([{ key: 'check' }, { key: 'bet 20' }, { key: 'bet 33' }, { key: 'bet 75' }, { key: 'allin' }], { pot: 6.1, behind: 37.7 });
eq('reportActs: order and labels', acts.map((a) => a.label), ['All-in 37.7bb', 'b75 (4.58bb)', 'b33 (2.01bb)', 'b20 (1.22bb)', 'Check']);
eq('reportActs: short', acts.map((a) => a.short), ['All-in', 'b75', 'b33', 'b20', 'Check']);
eq('reportActs: the action palette', acts.map((a) => a.color), ['#6616BB', '#B0574A', '#C9705F', '#DA9083', '#A5C9A2']);
eq('reportActs: index into the rows', acts.map((a) => a.index), [4, 3, 2, 1, 0]);
eq('reportActs: a saved "bet 607" (under a chip left) is All-in', M.reportActs([{ key: 'check' }, { key: 'bet 49' }, { key: 'bet 607' }], { pot: 6.1, behind: 37.7 }).map((a) => [a.kind, a.label, a.short]), [['allin', 'All-in 37.7bb', 'All-in'], ['bet', 'b49 (2.99bb)', 'b49'], ['check', 'Check', 'Check']]);
eq('reportActs: raise rNN', M.reportActs([{ key: 'raise 55' }], { pot: 7.3 })[0].short, 'r55');

// ---------- the six-flop report (theta, settle on): BB first and BTN after the check ----------
const six = read('report_six.json');
const fd = M.fromFlopReport(six);
eq('flop doc: six rows', fd.rows.map((x) => x.id), ['Ks7d2c', 'Ah9d4c', 'Qs8s3s', 'QsQd5c', 'Th9h6c', '6d5c4h']);
const k72 = fd.rows[0];
const chk = fd.first.acts.find((a) => a.key === 'check');
eq('flop doc: Ks7d2c BB checks at 86.7% frequency', r1(k72.first[chk.index] * 100), 86.7);
eq('flop doc: flops with unsure bunching', M.fromFlopReport({ flops: [{ flop: 'Kh7d2c' }, { flop: 'AsAd5c', bunching_warning: 'unsure' }] }).unsure, ['AsAd5c']);
eq('flop doc: unsettled flops flagged', fd.unsettled, ['Th9h6c']);
eq('flop doc: settled rows', fd.rows.map((x) => x.settled), [true, true, true, true, false, true]);
eq('flop doc: textures', fd.rows.map((x) => [x.tex.suits, x.tex.pair, x.tex.conn]), [['rainbow', 'unpaired', 'disconnected'], ['rainbow', 'unpaired', 'disconnected'], ['mono', 'unpaired', 'disconnected'], ['rainbow', 'paired', 'disconnected'], ['twotone', 'unpaired', 'connected'], ['rainbow', 'unpaired', 'connected']]);
near('flop doc: Ks7d2c BB EQR = EV / (EQ x pot)', k72.p.oop.eqr, k72.p.oop.ev / (k72.p.oop.eq * 610), 1e-3);
// Under a payout model the EVs are prize money: no EQR from them and a pot in chips, in the average as in a row without the server's own.
const paid = M.fromFlopReport({ spot: { pot: 100, stack: 200, equity: { model: 'icm' } }, flops: [{ flop: 'Kh9h5d', weight: 1, oop: { ev: 2.5, equity: 0.5, eqr: 0.9 }, ip: { ev: 2, equity: 0.5, eqr: 1.1 } }, { flop: '7s7h2d', weight: 1, oop: { ev: 2, equity: 0.4 }, ip: { ev: 2, equity: 0.6 } }] });
eq('ICM: each flop its own EQR, none made up', paid.rows.map((x) => x.p.oop.eqr), [0.9, null]);
eq('ICM: no average EQR', M.average(paid.rows, paid).p.oop.eqr, null);
near('chip EV: the average EQR', M.average(fd.rows, fd).p.oop.eqr, M.average(fd.rows, fd).p.oop.ev / (M.average(fd.rows, fd).p.oop.eq * fd.pot), 1e-9);
eq('flop doc: labels in the solve\'s units', fd.reply.acts.map((a) => a.short), ['All-in', 'b75', 'b33', 'b20', 'Check']);

// A report in the game's own chips (2,500 / 5,000), shown in big blinds unless chips are asked for; sizes stay in % of the pot, prize money is no chips.
{
  const own = (equity) => ({ spot: { pot: 27500, stack: 487500, small_blind: 2500, big_blind: 5000, ...(equity ? { equity } : {}) }, flops: [{ flop: 'Kh9h5d', weight: 1, oop: { ev: 13750, equity: 0.5, actions: [{ key: 'bet 33', frequency: 1 }] }, ip: { ev: 13750, equity: 0.5, actions_after_check: [{ key: 'check', frequency: 1 }] } }] });
  const says = (d) => [d.unit, d.pot, d.behind, d.rows[0].p.oop.ev, d.rows[0].p.oop.eqr, d.first.acts[0].label, M.metricText(d.rows[0].p.oop.ev, 'ev', 'chip', d.unit)];
  eq('own chips, shown in bb', says(M.fromFlopReport(own(), { unit: 'bb' })), ['bb', 5.5, 97.5, 2.75, 1, 'b33 (1.82bb)', '2.75bb']);
  eq('own chips, shown in chips', says(M.fromFlopReport(own(), { unit: 'chips' })), [' chips', 27500, 487500, 13750, 1, 'b33 (9075 chips)', '13750.00 chips']);
  eq('prize money is no chips', M.fromFlopReport(own({ model: 'icm', payouts: [5, 3] }), { unit: 'bb' }).rows[0].p.oop.ev, 13750);
}

// Averages: weighted; EQR from the averaged EV and EQ.
const avg = M.average(fd.rows, fd);
const wavg = (f) => fd.rows.reduce((s, x) => s + x.w * f(x), 0) / fd.rows.reduce((s, x) => s + x.w, 0);
near('average: BB check', avg.first[chk.index], wavg((x) => x.first[chk.index]));
near('average: BB EV', avg.p.oop.ev, wavg((x) => x.p.oop.ev));
near('average: EQR from the averages', avg.p.oop.eqr, avg.p.oop.ev / (avg.p.oop.eq * 610));
eq('average: one unsettled flop', avg.unsettled, 1);

// Filters: ranks, pairing, connectivity.
const ids = (rows) => rows.map((x) => x.id);
eq('keepRow: a Q on the flop', ids(fd.rows.filter((x) => M.keepRow(x, { slots: ['Q', '', ''] }))), ['Qs8s3s', 'QsQd5c']);
eq('keepRow: Q twice needs a pair', ids(fd.rows.filter((x) => M.keepRow(x, { slots: ['Q', 'Q', ''] }))), ['QsQd5c']);
eq('keepRow: paired', ids(fd.rows.filter((x) => M.keepRow(x, { pair: 'paired' }))), ['QsQd5c']);
eq('keepRow: connected', ids(fd.rows.filter((x) => M.keepRow(x, { conn: 'connected' }))), ['Th9h6c', '6d5c4h']);
eq('keepRow: no filter', fd.rows.filter((x) => M.keepRow(x, {})).length, 6);

// Sorting: by board (ranks high first), by value, by an action's frequency; both directions.
eq('sortRows: board', ids(M.sortRows(fd.rows, { key: 'board', dir: 1 })), ['Ah9d4c', 'Ks7d2c', 'QsQd5c', 'Qs8s3s', 'Th9h6c', '6d5c4h']);
eq('sortRows: board reversed', ids(M.sortRows(fd.rows, { key: 'board', dir: -1 })), ['6d5c4h', 'Th9h6c', 'Qs8s3s', 'QsQd5c', 'Ks7d2c', 'Ah9d4c']);
const byEv = M.sortRows(fd.rows, { key: 'val', dir: 1 }, { who: 'oop', metric: 'ev' });
eq('sortRows: BB EV best first', byEv[0].id, '6d5c4h');
const byChk = M.sortRows(fd.rows, { key: chk.index, dir: 1 }, { side: 'first' });
eq('sortRows: BB check highest first', byChk[0].id, 'Ah9d4c');

// Columns and groups.
const cols = M.columnsOf(fd, fd.rows);
eq('columnsOf: flops by suits', cols.map((c) => [c.title, c.rows.length]), [['Rainbow flops', 4], ['Two-tone flops', 1], ['Monotone flops', 1]]);
const gr = M.groupRowsOf(fd, fd.rows);
eq('groupRowsOf: textures', gr.map((g) => [g.label, g.rows.length]), [['All flops', 6], ['A-high', 1], ['K-high', 1], ['Q-high', 2], ['10-high', 1], ['9-high or lower', 1], ['Unpaired', 5], ['Paired', 1], ['Rainbow', 4], ['Two-tone', 1], ['Monotone', 1], ['Connected', 2], ['Disconnected', 4]]);

// ---------- the turn report: K72r, BB checks, BTN b20, BB calls (k72 solve, chips) ----------
// (The recorded answers are from before the server said them.)
tb.cards.forEach((c) => Object.assign(c, { invested: { oop: 120, ip: 120 }, behind: { oop: 3650, ip: 3650 } }));
const td = M.fromTurnCards(tb, read('turn_btn.json'), { line: 'r:0:c:b120:c' });
eq('turn doc: 49 cards', td.rows.length, 49);
eq('turn doc: pot and behind', [td.pot, td.behind], [850, 3650]);
eq('turn doc: BB first is check or all-in', td.first.acts.map((a) => a.short), ['All-in', 'Check']);
eq('turn doc: BTN after the check', td.reply.acts.map((a) => a.short), ['All-in', 'b55', 'Check']);
const t2d = td.rows.find((x) => x.id === '2d');
// EV is the pot share from the turn on (the solve's root-relative EV + the 120 each put in on the flop): both add up to the pot.
near('turn doc: 2d BB EV + BTN EV = the pot', t2d.p.oop.ev + t2d.p.ip.ev, 850, 1e-6);
near('turn doc: 2d BB EV', t2d.p.oop.ev, 273.0870879707122 + 120, 1e-6);
near('turn doc: 2d EQ adds up', t2d.p.oop.eq + t2d.p.ip.eq, 1, 1e-9);
near('turn doc: EQR', t2d.p.oop.eqr, t2d.p.oop.ev / (t2d.p.oop.eq * 850));
near('turn doc: weights average 1', td.rows.reduce((s, x) => s + x.w, 0) / 49, 1, 1e-9);
eq('turn doc: groups as columns', M.columnsOf(td, td.rows).map((c) => [c.key, c.rows.length]), [['overcard', 4], ['pairs_top', 3], ['pairs_lower', 6], ['blank', 36]]);
const tavg = M.average(td.rows, td);
const tchk = td.reply.acts.find((a) => a.key === 'check');
// The server's own BTN check frequency over the 49 cards weights by BTN's combos only; the report weights by both
// players' combos (results/k72_turn_river_reports_2026-12-18: check 46.3%, b55 53.1%).
eq('turn doc: BTN checks about 46% over every card', Math.round(tavg.reply[tchk.index] * 100), 46);
eq('turn doc: one-card slot', ids(td.rows.filter((x) => M.keepRow(x, { slots: ['A'] }))), ['Ac', 'Ad', 'Ah', 'As']);
eq('groupRowsOf: turn groups', M.groupRowsOf(td, td.rows).map((g) => g.label), ['All cards', 'Overcards', 'Pairs the top card', 'Pairs a lower card', 'Blanks']);

// ---------- the river report: after 4h, BB checks, BTN b55, BB calls ----------
const rv = read('river_nodes.json');
Object.values(rv.bb).forEach((n) => { n.behind = { oop: 3182, ip: 3182 }; });
const rd = M.fromRiverNodes(rv.chance, rv.bb, rv.btn);
eq('river doc: 48 cards', rd.rows.length, 48);
eq('river doc: pot and behind', [rd.pot, rd.behind], [1786, 3182]);
eq('river doc: BTN after the check: b75, all-in, check', rd.reply.acts.map((a) => a.short), ['All-in', 'b75', 'Check']);
const r2d = rd.rows.find((x) => x.id === '2d');
near('river doc: 2d BB EV is the pot share (EV + 588)', r2d.p.oop.ev, rv.bb['2d'].players.oop.ev + 588, 1e-6);
near('river doc: EVs add up to the pot', r2d.p.oop.ev + r2d.p.ip.ev, 1786, 1e-3);
near('river doc: EQR as the server\'s values.eqr', r2d.p.oop.eqr, rv.bb['2d'].players.oop.values.eqr, 1e-9);
eq('river doc: groups', [...new Set(rd.rows.flatMap((x) => x.groups))].sort(), ['blank', 'overcard', 'pairs_lower', 'pairs_top', 'straight']);
const rchk = rd.first.acts.find((a) => a.key === 'check');
eq('river doc: BB first checks about 98.6%', r1(M.average(rd.rows, rd).first[rchk.index] * 100) >= 98 && r1(M.average(rd.rows, rd).first[rchk.index] * 100) <= 99, true);
const icm = M.fromRiverNodes(rv.chance, rv.bb, rv.btn, { model: 'icm' });
eq('river doc: no EQR under ICM', icm.rows[0].p.oop.eqr, null);

// ---------- formats ----------
eq('metricText: EV', M.metricText(2.731, 'ev'), '2.73bb');
eq('metricText: negative EV', M.metricText(-0.5, 'ev'), '−0.50bb');
eq('metricText: EV in prize money', M.metricText(350.73, 'ev', 'icm'), '350.73');
eq('metricText: EQ', M.metricText(0.52, 'eq'), '52.0%');
eq('metricText: none', M.metricText(null, 'eqr'), '–');
eq('barPct', [M.barPct(0.867), M.barPct(0.003), M.barPct(0)], ['87%', '<1%', '0%']);

// ---------- what a report says of its solve ----------
const early = { exploitability_pct: 0.45, run: { stopped_by: 'target', iterations: 40, target_exploitability_pct: 0.5, settle: { early: true, settled: false, movement_pp: 15.8, band_pp: 2 } } };
const verdict = M.settleVerdict(early);
eq('stopped at its accuracy, still moving: Target, not "Not checked"', [verdict.settled, verdict.stop.label, verdict.stop.kind], [null, 'Target', 'moving']);
eq('stopped by a limit: unsettled', M.settleVerdict({ ...early, settle_warning: { movement_pp: 5 } }), { settled: false, movement_pp: 5 });
eq('settled, and without the check', [M.settleVerdict({ run: { settle: { settled: true } } }), M.settleVerdict({ run: { stopped_by: 'target' } }), M.settleVerdict(null)], [{ settled: true }, null, null]);

// Two reports side by side (report.js, "Compared with the other report").
const side = (ev, bet, equity) => ({ spot: { pot: 5, ...(equity ? { equity } : {}) }, flops: [['Kh7d2c', 3], ['9s8s7h', 1]].map(([flop, weight]) => ({ flop, weight, oop: { ev, actions: [{ key: 'check', frequency: 1 - bet }, { key: 'bet:33', frequency: bet }] }, ip: { actions_after_check: [{ key: 'check', frequency: 1 }] } })) });
const chips = M.compareReports(side(2, 0.2), side(2.5, 0.5));
eq('compared in chips: shares of the pot', [chips.rows.map((x) => Math.round(x.ev * 1000) / 1000), chips.ev, Math.round(chips.oop * 1000) / 1000, chips.ip], [[0.1, 0.1], true, 0.3, 0]);
const prizes = [M.compareReports(side(400, 0.2, { model: 'icm' }), side(410, 0.5, { model: 'icm' })), M.compareReports(side(2, 0.2), side(410, 0.5, { model: 'icm' })), M.compareReports(side(400, 0.2, { model: 'icm' }), side(2, 0.5, { model: 'chip_ev' }))];
eq('compared with prize money: no share of a pot in chips', prizes.map((x) => [x.ev, x.rows.map((y) => y.ev)]), Array(3).fill([false, [null, null]]));
eq('and the bets as before', prizes.map((x) => Math.round(x.oop * 1000) / 1000), [0.3, 0.3, 0.3]);

// A turn card counts by the deals where the answer has them, not by combos times combos.
const weighed = (w) => { const cards = tb.cards.filter((c) => c.actions).map((c, i) => ({ ...c, ev_weight: w ? (i ? 1 : 3) : undefined })); return M.fromTurnCards({ ...tb, cards }, null, {}).rows.map((x) => x.w); };
eq('the deals weigh a turn card', Math.round((weighed(true)[0] / weighed(true)[1]) * 1000) / 1000, 3);
eq('without them, as before', weighed(false), M.fromTurnCards(tb, null, {}).rows.map((x) => x.w));

process.stdout.write(JSON.stringify({ checks }));
