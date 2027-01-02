// Run by tests/sims_model.rs: drives the Sims screen's model (web/app/js/simsmodel.js) in node and prints one JSON
// object: every check as {name, ok, got, want}.
//
//   node tests/sims_model.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'simsmodel.js')).href);
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });

// Amounts with their unit and no space; frequencies; signed EVs.
eq('bb: 1.22', M.bb(1.22), '1.22bb');
eq('bb: 37.7', M.bb(37.7), '37.7bb');
eq('bb: 40', M.bb(40), '40bb');
eq('bb: 0.125', M.bb(0.125), '0.125bb');
eq('bb: negative', M.bb(-2.5), '−2.5bb');
eq('pct: 43.5%', M.pct(0.435), '43.5%');
eq('pct: <0.1%', M.pct(0.0002), '<0.1%');
eq('pct: 0%', M.pct(0), '0%');
eq('pct: 100%', M.pct(1), '100%');
eq('signed: +', M.signed(1.371), '+1.37bb');
eq('signed: −', M.signed(-0.268), '−0.27bb');

// Postflop labels: bets bNN (amount), raises rNN (raise-to amount; NN as % of the pot after calling: the owner's example,
// BB facing b20 (1.2bb) into 7.3bb raises to 4bb = r33 and to 5.9bb = r55).
const raisePct = (to, toCall, pot) => ((to - toCall) / (pot + toCall)) * 100;
eq('label: check', M.postflopLabel({ action: 'check' }), 'Check');
eq('label: fold', M.postflopLabel({ action: 'fold' }), 'Fold');
eq('label: call', M.postflopLabel({ action: 'call', amount: 1.2 }), 'Call 1.2bb');
eq('label: bet b20', M.postflopLabel({ action: 'bet', amount: 1.22, to: 1.22, pct_pot: 20 }), 'b20 (1.22bb)');
eq('label: r33 (4bb)', M.postflopLabel({ action: 'raise', amount: 4, to: 4, pct_pot: raisePct(4, 1.2, 7.3) }), 'r33 (4bb)');
eq('label: r55 (5.9bb)', M.postflopLabel({ action: 'raise', amount: 5.9, to: 5.9, pct_pot: raisePct(5.9, 1.2, 7.3) }), 'r55 (5.9bb)');
// A turn re-raise: `to` counts the flop's chips since the root, `street_to` is the raise to on the street (2026-12-22).
eq('label: turn raise shows the street total', M.postflopLabel({ action: 'raise', amount: 12, to: 18, street_to: 14, pct_pot: 40 }), 'r40 (14bb)');
eq('label: all-in with the chips behind', M.postflopLabel({ action: 'bet', allin: true, amount: 37.7, to: 37.7, pct_pot: 618 }, 37.7), 'All-in 37.7bb');
eq('short: r55', M.postflopShort({ action: 'raise', pct_pot: 55.03 }), 'r55');

// Order: all-in, bets / raises big to small, call / check, fold; the app's action colours.
const ordered = M.orderActions([{ kind: 'fold' }, { kind: 'call' }, { kind: 'raise', size: 4 }, { kind: 'raise', size: 5.9 }, { kind: 'allin', size: 37.7 }]);
eq('order', ordered.map((a) => a.kind + (a.size ? a.size : '')), ['allin37.7', 'raise5.9', 'raise4', 'call', 'fold']);
eq('order: original index kept', ordered.map((a) => a.index), [4, 3, 2, 1, 0]);
eq('colours', ordered.map((a) => a.color), ['#6616BB', '#B0574A', '#C9705F', '#A5C9A2', '#6DA2C0']);

// Classes and blockers.
eq('169 classes', M.CLASS_NAMES.length, 169);
eq('class grid corners', [M.CLASS_NAMES[0], M.CLASS_NAMES[1], M.CLASS_NAMES[13], M.CLASS_NAMES[168]], ['AA', 'AKs', 'AKo', '22']);
eq('classOf', [M.classOf('AhKh'), M.classOf('Kd7c'), M.classOf('7d7c'), M.classOf('2s9s')], ['AKs', 'K7o', '77', '92s']);
eq('unblocked on Ks7d2c', ['AA', 'KK', 'AKs', 'AKo', 'K7o', '72s'].map((c) => M.unblocked(c, ['Ks', '7d', '2c'])), [6, 3, 3, 9, 7, 2]);
eq('steps of a path', M.postflopSteps('r:0:c:b1.22:c:4h'), ['c', 'b1.22', 'c', '4h']);
eq('steps of the root', M.postflopSteps('r:0'), []);
eq('card text', M.cardText('Ts'), { t: '10♠', color: '#1F1F1F' });

// A postflop_node answer: BB facing BTN's b20 on Ks7d2c (pot 6.1bb, 37.7bb behind): pot with the bet, every
// player's stack behind, SPR at the street's start, actions most aggressive first with their labels.
const raw = {
  type: 'decision', path: 'r:0:c:b1.22', board: 'Ks7d2c', player: 'OOP', pot: 7.32, invested: { oop: 0, ip: 1.22 }, to_call: 1.22, behind: { oop: 37.7, ip: 36.48 }, pot_start: 6.1, spr: 37.7 / 6.1,
  actions: [
    { token: 'f', action: 'fold', label: 'Fold', frequency: 0.318, ev: 0 },
    { token: 'c', action: 'call', amount: 1.22, label: 'Call 1.22', frequency: 0.435, ev: 2.1 },
    { token: 'b4', action: 'raise', allin: false, amount: 4, to: 4, pct_pot: raisePct(4, 1.22, 7.32), frequency: 0.176, ev: 2.3 },
    { token: 'b37.7', action: 'raise', allin: true, amount: 37.7, to: 37.7, pct_pot: 400, frequency: 0, ev: 1 },
  ],
  grid: { A7s: { combos: 3, strategy: [0, 0.35, 0.65, 0], ev: 4.34, equity: 0.668, eqr: 0.889, action_ev: [0, 4.62, 4.63, 2.26] }, '22': { combos: 0, strategy: [] } },
  hands: [{ hand: 'Ah7h', weight: 1, strategy: [0, 0.3, 0.7, 0], ev: 4.6, equity: 0.7, eqr: 0.9, action_ev: [0, 4.6, 4.63, 2.2] }, { hand: 'AsKs', weight: 0, strategy: [] }],
  players: { oop: { combos: 239, values: { ev: 1.93, eq: 0.445, eqr: 0.71 } }, ip: { combos: 202, values: { ev: 5.39, eq: 0.555, eqr: 1.33 } } },
};
const n = M.postflopNode(raw, { pos: { oop: 'BB', ip: 'BTN' } });
eq('node: actor by position', [n.actor, n.other], ['BB', 'BTN']);
eq('node: pot with the bet', n.pot, 7.32);
eq('node: stacks behind', n.stacks.map(([p, s]) => `${p} ${M.bb(s)}`), ['BB 37.7bb', 'BTN 36.48bb']);
eq('node: SPR at the flop', Math.round(n.spr * 10) / 10, 6.2);
eq('node: labels in order', n.actions.map((a) => a.label), ['All-in 37.7bb', 'r33 (4bb)', 'Call 1.22bb', 'Fold']);
eq('node: cells only in range', Object.keys(n.cells), ['A7s']);
eq('node: range height share', Math.round(n.cells.A7s.share * 100), 100);
eq('node: combos in range only', n.hands.map((x) => x.combo), ['Ah7h']);
eq('node: values', n.values.oop.eqr, 0.71);

// Cells: vertical parts by action (most aggressive first), fill height, the number of each view, ink.
const v = M.cellView(n.cells.A7s, n.actions, { view: 'ev', height: 'norm', layout: 'vert' });
eq('cell: parts', v.parts.map((p) => [p.color, Math.round(p.flex)]), [['#B0574A', 65], ['#A5C9A2', 35]]);
eq('cell: EV number', v.num, '4.34');
eq('cell: equity number', M.cellView(n.cells.A7s, n.actions, { view: 'equity' }).num, '66.8');
eq('cell: EQR number', M.cellView(n.cells.A7s, n.actions, { view: 'eqr' }).num, '89');
eq('cell: strategy has no number', M.cellView(n.cells.A7s, n.actions, { view: 'strategy' }).num, '');
eq('cell: range height', M.cellView({ ...n.cells.A7s, share: 0.5 }, n.actions, { height: 'range' }).fill, 50);
eq('cell: not in range', M.cellView(null, n.actions, {}).inRange, false);
eq('cell: horizontal bars', M.cellView(n.cells.A7s, n.actions, { layout: 'horiz', combos: n.hands }).bars.length, 1);

// The strip: FLOP card, BB checks (past, chosen), BTN b20 (past, chosen), BB to act (current), then a dashed card.
const root = M.postflopNode({ ...raw, path: 'r:0', pot: 6.1, invested: { oop: 0, ip: 0 }, behind: { oop: 37.7, ip: 37.7 }, to_call: 0, actions: [{ token: 'c', action: 'check', frequency: 1 }, { token: 'b2', action: 'bet', amount: 2, to: 2, pct_pot: 33, frequency: 0 }] }, { pos: { oop: 'BB', ip: 'BTN' } });
const ipNode = M.postflopNode({ ...raw, path: 'r:0:c', player: 'IP', pot: 6.1, invested: { oop: 0, ip: 0 }, behind: { oop: 37.7, ip: 37.7 }, to_call: 0, actions: [{ token: 'c', action: 'check', frequency: 0.09 }, { token: 'b1.22', action: 'bet', amount: 1.22, to: 1.22, pct_pot: 20, frequency: 0.576 }] }, { pos: { oop: 'BB', ip: 'BTN' } });
const cards = M.stripCards([{ node: root, token: 'c' }, { node: ipNode, token: 'b1.22' }, { node: n, token: null }], { cur: 2 });
eq('strip: kinds', cards.map((c) => `${c.kind}:${c.status}`), ['street:past', 'seat:past', 'seat:past', 'seat:cur', 'next:next']);
eq('strip: flop card', [cards[0].street, cards[0].cards, cards[0].pot], ['FLOP', ['Ks', '7d', '2c'], 6.1]);
eq('strip: the line taken', cards.filter((c) => c.kind === 'seat').map((c) => c.acts.find((a) => a.chosen)?.label || null), ['Check', 'b20 (1.22bb)', null]);
eq('strip: BTN card', [cards[2].pos, M.bb(cards[2].stack), cards[2].acts.map((a) => `${a.label} ${M.pct(a.freq)}`)], ['BTN', '37.7bb', ['b20 (1.22bb) 57.6%', 'Check 9%']]);
// A bet that leaves something behind is that bet, however little (3.75 of 4 was "All-in" until 2026-12-29).
const nearly = M.postflopNode({ ...raw, behind: { oop: 4, ip: 4 }, to_call: 0, actions: [{ token: 'b3.75', action: 'bet', allin: false, amount: 3.75, to: 3.75, pct_pot: 75, frequency: 1 }] }, {});
eq('node: 3.75 of 4 is no all-in', nearly.actions.map((a) => a.label), ['b75 (3.75bb)']);
const chance = { type: 'chance', path: 'r:0:c:b1.22:c', board: ['Ks', '7d', '2c'], street: 'flop', cards: ['4h'] };
const turnCards = M.stripCards([{ node: root, token: 'c' }, { node: ipNode, token: 'b1.22' }, { node: n, token: 'c' }, { node: chance, token: null, pot: 8.54 }], { cur: 3 });
eq('strip: the turn to pick', turnCards.slice(-1).map((c) => [c.kind, c.street, c.empty, c.status, c.pot]), [['street', 'TURN', true, 'cur', 8.54]]);

// The accuracy a blank form asks for: 0.05 % on a flop, 0.5 % on a turn or river (the server's default).
eq('accuracy: flop', M.defaultAccuracyPct('Kh7d2c'), 0.05);
eq('accuracy: flop with spaces', M.defaultAccuracyPct('Kh 7d 2c'), 0.05);
eq('accuracy: turn', M.defaultAccuracyPct('Kh7d2c5s'), 0.5);
eq('accuracy: river', M.defaultAccuracyPct('Kh7d2c5s9h'), 0.5);
// The iteration cap a blank form asks for: 2000 on a flop, 1200 on a turn or river (the server's default).
eq('max iterations: flop', M.defaultMaxIterations('Kh 7d 2c'), 2000);
eq('max iterations: turn', M.defaultMaxIterations('Kh7d2c5s'), 1200);
eq('max iterations: river', M.defaultMaxIterations('Kh7d2c5s9h'), 1200);

// How a solve stopped (stopLabel): Settled (the early stop, settle "early") vs Target, the numbers in the tooltip.
const settledRun = { exploitability_pct: 0.09, run: { iterations: 187, stopped_by: 'settled', target_exploitability_pct: 0.05, converged: false,
  settle: { early: true, settled: true, movement_pp: 1.42, band_pp: 2, floor_pct: 0.5, stopped_early: true } } };
eq('stop: settled label', M.stopLabel(settledRun)?.label, 'Settled');
eq('stop: settled tooltip', M.stopLabel(settledRun)?.tip, 'Moved 1.4 pts\nBand 2 pts\n0.09% of the pot on average\nFloor 0.5%\nTarget 0.05%\n187 it');
const targetRun = { exploitability_pct: 0.481, run: { iterations: 150, stopped_by: 'target', target_exploitability_pct: 0.5, converged: true,
  settle: { early: true, settled: false, movement_pp: 7.25, band_pp: 2, floor_pct: 1, stopped_early: false } } };
eq('stop: target label', M.stopLabel(targetRun)?.label, 'Target');
eq('stop: target still moving is amber', M.stopLabel(targetRun)?.kind, 'moving');
eq('stop: target and settled', M.stopLabel({ ...targetRun, run: { ...targetRun.run, settle: { ...targetRun.run.settle, settled: true, movement_pp: 1.1 } } })?.kind, 'target');
eq('stop: target tooltip (still moving)', M.stopLabel(targetRun)?.tip, '0.48% of the pot on average\nTarget 0.5%\nMoved 7.3 pts\nBand 2 pts\n150 it');
eq('stop: a run without the check (converged)', M.stopLabel({ exploitability_pct: 0.4, run: { iterations: 77, converged: true, target_exploitability_pct: 0.5 } })?.label, 'Target');
eq('stop: a limit has no label', M.stopLabel({ exploitability_pct: 0.9, run: { iterations: 1000, stopped_by: 'iterations', converged: false } }), null);
eq('stop: cancelled has no label', M.stopLabel({ run: { cancelled: true, stopped_by: 'settled' } }), null);
eq('stop: no run (an opened tree)', M.stopLabel({ exploitability_pct: 0.3 }), null);

// A file solved in chips: its amounts are chips, not big blinds; the next spot is in big blinds again.
eq('a big blind of 100', [{ big_blind: 100 }, { big_blind: 1 }, {}].map(M.chipsABlind), [100, null, null]);
M.setAmountUnit('chips');
eq('amounts in chips', [M.bb(2500), M.signed(-12.5), M.bare(M.bb(2500)), M.bare(M.signed(3))], ['2500 chips', '−12.50 chips', '2500', '+3.00']);
M.setAmountUnit();
eq('and in big blinds', [M.bb(25), M.bare(M.bb(25))], ['25bb', '25']);
// (A call of 4 with 3 behind puts 3 in.)
const over = (token, after = {}) => M.endText([{ node: { type: 'decision', actor: 'BB', actorKey: 'oop', pot: 10, toCall: 4, behind: { oop: 3, ip: 9 }, stacks: [['BB', 3], ['BTN', 9]], actions: [{ token: 'f', kind: 'fold' }, { token: 'c', kind: 'call' }, { token: 'a', kind: 'allin' }, { token: 'x', kind: 'check' }] }, token }, { node: { type: 'end', ...after }, token: null }], 1);
eq('the end of a line', [over('f'), over('c'), over('a'), over('x'), over('c', { text: 'BTN wins 3bb' })], ['BTN wins 6bb', 'Showdown for 13bb', 'Showdown for 13bb', 'Showdown for 10bb', 'BTN wins 3bb']);

// What reads as 0 has no sign.
eq('no minus zero', [M.bb(-0.0001), M.signed(-0.001), M.signed(0.004), M.bb(-0.5), M.signed(-0.27)], ['0bb', '0.00bb', '0.00bb', '−0.5bb', '−0.27bb']);

process.stdout.write(JSON.stringify({ checks }));
