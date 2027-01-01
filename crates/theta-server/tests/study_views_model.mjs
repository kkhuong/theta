// Run by tests/study_views_model.rs: drives the Blockers tab's model (web/app/js/blockersmodel.js) and the Fold view's
// model (web/app/js/foldmodel.js) in node and prints one JSON object: every check as {name, ok, got, want}.
//
//   node tests/study_views_model.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const load = (f) => import(pathToFileURL(path.join(jsDir, f)).href);
const B = await load('blockersmodel.js');
const { cardIndex, comboIndex } = await load('range.js');
const F = await load('foldmodel.js');
const { classOf } = await load('simsmodel.js');
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });
const near = (name, got, want, tol = 1e-9) => checks.push({ name, ok: Number.isFinite(got) && Math.abs(got - want) <= tol, got, want });

// ---------- Blockers ----------
eq('cardIndex 2c', cardIndex('2c'), 0);
eq('cardIndex As', cardIndex('As'), 51);
eq('comboIndex 2c3c', comboIndex('2c3c'), 6);
eq('comboIndex 2c2d', comboIndex('2c2d'), 0);
eq('comboIndex either order', comboIndex('AsKh'), comboIndex('KhAs'));
eq('comboIndex AsAh', comboIndex('AsAh'), (51 * 50) / 2 + 50);

// The fixed class map.
eq('class: set', B.classOfMade('set').key, 'sets');
eq('class: trips are sets', B.classOfMade('trips').key, 'sets');
eq('class: quads are flush or better', B.classOfMade('quads').key, 'flush');
eq('class: top pair kickers', B.classOfMade('top_pair_weak_kicker').key, 'top_pair');
eq('class: middle pair is weaker pair', B.classOfMade('middle_pair').group, 'showdown');
eq('class: air group', B.classOfMade('nothing', [], 'river').group, 'bluff');
eq('class: flop flush draw row', B.classOfMade('king_high', ['flush_draw'], 'flop').key, 'flush_draw');
eq('class: turn straight draw row', B.classOfMade('nothing', ['gutshot'], 'turn').key, 'straight_draw');
eq('class: combo draw first', B.classOfMade('nothing', ['flush_draw', 'oesd', 'combo_draw'], 'flop').key, 'combo_draw');
eq('class: no draw rows on the river', B.classOfMade('nothing', ['flush_draw'], 'river').key, 'air');
eq('class: a pair keeps its row with a draw', B.classOfMade('weak_pair', ['flush_draw'], 'flop').key, 'weak_pair');

// A river: board Ks 9s 4d 2c 7s; the player has three kinds of combo, two actions (bet, check).
const hands = [
  { hand: 'AsQs', weight: 1, strategy: [1, 0], ev: 2, action_ev: [2, 0], equity: 0.8, eqr: 1.2 },
  { hand: 'AhQh', weight: 1, strategy: [0, 1], ev: 1.5, action_ev: [1, 1.5], equity: 0.5, eqr: 1.0 },
  { hand: 'JdTd', weight: 2, strategy: [0.5, 0.5], ev: 0.5, action_ev: [0.5, 0.4], equity: 0.4, eqr: 0.8 },
];
const oppRange = new Array(1326).fill(0);
const opp = [['AsAd', 1, 'overpair'], ['KhKd', 1, 'set'], ['6h5h', 2, 'nothing']];
for (const [hand, w] of opp) oppRange[comboIndex(hand)] = w;
const oppCurve = opp.map(([hand, , made]) => ({ hand, made, draws: [] }));
const m = B.blockerModel({ hands, oppRange, oppCurve, nActions: 2, board: ['Ks', '9s', '4d', '2c', '7s'] });
const card = (c) => m.cards.find((x) => x.card === c);
eq('model: 52 cards', m.cards.length, 52);
eq('model: street', m.street, 'river');
near('range: bet share', m.range.mix[0], 0.5);
// An action's EV is of the hands that take it, as often as they do: (1 x 2 + 2 x 0.5 x 0.5) / 2.
near('range: bet EV', m.range.aev[0], 1.25);
// A hand that leaves the opponent fewer combos counts less in an EV, not in a frequency.
const less = B.blockerModel({ hands: hands.map((x, i) => ({ ...x, ev_weight: i ? x.weight : 0 })), oppRange, oppCurve, nActions: 2, board: 'Ks9s4d2c7s' }).range;
near('dealt less: the bet share as before', less.mix[0], 0.5);
near('dealt less: the range EV without it', less.ev, (1.5 + 2 * 0.5) / 3);
eq('board card flagged', card('Ks').onBoard, true);
eq('card nobody holds has no mix', card('6d').mix, null);
near('As: combos', card('As').combos, 1);
near('As: bet frequency change', card('As').dFreq[0], 0.5);
near('As: check frequency change', card('As').dFreq[1], -0.5);
near('As: bet EV change', card('As').dEv[0], 0.75);
near('As: EQ', card('As').eq, 0.8);
near('Ah: bet frequency change', card('Ah').dFreq[0], -0.5);
near('Td: with-card mix is the combo\'s', card('Td').mix[0], 0.5);
near('As removes all overpairs', card('As').blocks.find((b) => b.key === 'overpair').removed, 1);
near('As: value removed (1 of 2)', card('As').valueRemoved, 0.5);
near('As: bluffs removed', card('As').bluffsRemoved, 0);
near('6h removes every bluff', card('6h').bluffsRemoved, 1);
near('6h: removed share of the range', card('6h').removed, 2 / 4);
eq('classes list holds the three rows', m.classes.map((c) => c.key), ['sets', 'overpair', 'air']);
near('class share', m.classes.find((c) => c.key === 'air').share, 0.5);
eq('rank: best blocker of bet is As', B.rankCards(m, 0, 'blockers', 1)[0].card, 'As');
eq('rank: best unblocker of bet is Ah or Qh', ['Ah', 'Qh'].includes(B.rankCards(m, 0, 'unblockers', 1)[0].card), true);
eq('rank: n limits', B.rankCards(m, 0, 'blockers', 3).length, 3);
eq('rank: never the board', B.rankCards(m, 0, 'blockers', 99).some((c) => c.onBoard), false);
near('gridValue freq', B.gridValue(card('As'), 'freq', 0), 0.5);
near('gridValue ev', B.gridValue(card('As'), 'ev', 0), 0.75);
near('gridValue value', B.gridValue(card('As'), 'value', 0), 0.5);
eq('gridValue on the board', B.gridValue(card('Ks'), 'freq', 0), null);

// A flop shows draw rows.
const fl = B.blockerModel({ hands, oppRange, oppCurve: [{ hand: '6h5h', made: 'nothing', draws: ['flush_draw'] }], nActions: 2, board: 'Ks9s4d' });
eq('flop: draw row', fl.classes.map((c) => c.key), ['flush_draw']);

// ---------- Fold ----------
const why = {
  parts: ['value', 'bluff', 'denial', 'draw', 'pays', 'bloat', 'raised', 'lost', 'split'], aside: false, target: { solved: true },
  check: { max_parts_minus_gain: 0 },
  lines: [{ kind: 'Sets and better' }, { kind: 'Second pair' }],
  hands: [
    { hand: '9h8h', weight: 1, frequency: 0.22, base_frequency: 0.78, gain: -0.38, kind: 'Second pair', parts: { value: 3.86, draw: 0.52, split: 0.11, pays: -4.47, bloat: -0.4 } },
    { hand: '9d8d', weight: 1, frequency: 0.22, base_frequency: 0.78, gain: -0.38, kind: 'Second pair', parts: { value: 3.86, draw: 0.52, split: 0.11, pays: -4.47, bloat: -0.4 } },
    { hand: 'AsAh', weight: 2, frequency: 1, base_frequency: 0, gain: 2.41, kind: 'Sets and better', parts: { value: 3.1, draw: 0, split: 0, pays: -0.41, bloat: -0.28 } },
  ],
};
const fm = F.foldModel(why, classOf);
eq('fold: classes', [...fm.classes.keys()].sort(), ['98s', 'AA']);
near('fold: class gain', fm.classes.get('98s').gain, -0.38);
near('fold: class combos', fm.classes.get('98s').combos, 2);
near('fold: class call share', fm.classes.get('98s').call, 0.22);
near('fold: class fold share', fm.classes.get('98s').fold, 0.78);
near('fold: parts add to the gain (gap)', fm.gap, 0, 1e-9);
near('fold: Chops part value', fm.classes.get('98s').parts.split, 0.11);
eq('fold: Chops shown when nonzero', fm.showChops, true);
eq('fold: five parts shown', fm.parts.map((p) => p.label), ['Favourite', 'Underdog, gains', 'Chops', 'Underdog, loses', 'Favourite, loses']);
eq('fold: a column heading is short words', F.FOLD_PARTS.every((p) => p.tip && p.head.split(' ').every((w) => w.length <= 5)), true);
eq('fold: kinds in the engine order', fm.kinds.map((k) => k.kind), ['Sets and better', 'Second pair']);
near('fold: kind gain', fm.kinds[0].gain, 2.41);
near('fold: max abs', fm.maxAbs, 2.41);
const noChops = F.foldModel({ ...why, hands: why.hands.map((x) => ({ ...x, gain: x.gain - (x.parts.split || 0), parts: { ...x.parts, split: 0 } })) }, classOf);
eq('fold: Chops hidden when zero everywhere', noChops.parts.map((p) => p.key), ['value', 'draw', 'pays', 'bloat']);
eq('fold: showChops false', noChops.showChops, false);
const broken = F.foldModel({ ...why, hands: [{ ...why.hands[0], gain: 0 }] }, classOf);
near('fold: gap reports a mismatch', broken.gap, 0.38, 1e-9);
eq('fold: aside flag', F.foldModel({ ...why, aside: true }, classOf).aside, true);
near('pot odds b75 into 20', F.potOdds(35, 15), 0.3);
near('EQR needed', F.eqrNeeded(0.3, 0.312), 0.9615384615, 1e-6);
eq('EQR needed without equity', F.eqrNeeded(0.3, 0), null);
near('EQR of the call: 40% of 50 is 20, brings back 18', F.eqrOfCall(3, 35, 15, 0.4), 0.9);
near('EQR of the call equals the EQR needed where Call - Fold is 0', F.eqrOfCall(0, 35, 15, 0.312), F.eqrNeeded(F.potOdds(35, 15), 0.312));
eq('EQR of the call without equity', F.eqrOfCall(1, 35, 15, 0), null);
eq('best of two: call', F.bestOfTwo(0.4), 'Call');
eq('best of two: fold', F.bestOfTwo(-0.38), 'Fold');
eq('best of two: tie', F.bestOfTwo(0.001), 'Either');

console.log(JSON.stringify({ checks }));
