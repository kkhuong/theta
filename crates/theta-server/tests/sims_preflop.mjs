// Run by tests/sims_preflop.rs: drives the preflop Sims screen's model (web/app/js/simspremodel.js) and the tournament
// setup's helpers (tourney.js: blinds in one field, stages, pay jumps, ladder bands, the players-left slider) in node
// and prints one JSON object: every check as {name, ok, got, want}.
//
//   node tests/sims_preflop.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const M = await import(pathToFileURL(path.join(jsDir, 'simspremodel.js')).href);
const T = await import(pathToFileURL(path.join(jsDir, 'tourney.js')).href);
const checks = [];
const eq = (name, got, want) => checks.push({ name, ok: isDeepStrictEqual(got, want), got, want });
const near = (name, got, want, tol = 1e-9) => checks.push({ name, ok: Math.abs(got - want) <= tol, got, want });

// Labels: preflop sizes in bb, the raise-to amount; all-in with the chips.
eq('label: raise', M.preflopLabel({ kind: 'raise', amount: 2.3 }), 'Raise 2.3bb');
eq('label: all-in', M.preflopLabel({ kind: 'allin', amount: 8.25 }), 'All-in 8.25bb');
eq('label: call', M.preflopLabel({ kind: 'call', amount: 2 }), 'Call 2bb');
eq('label: fold', M.preflopLabel({ kind: 'fold' }), 'Fold');
eq('label: check', M.preflopLabel({ kind: 'check' }), 'Check');

// The server's class order: 22 first, AA last; suited above, offsuit below.
eq('classes: 22 first', M.SERVER_CLASSES[0], '22');
eq('classes: AA last', M.SERVER_CLASSES[168], 'AA');
eq('classes: AKs', M.SERVER_CLASSES[13 * 12 + 11], 'AKs');
eq('classes: AKo', M.SERVER_CLASSES[13 * 11 + 12], 'AKo');
eq('classes: 169 distinct', new Set(M.SERVER_CLASSES).size, 169);

// The action that ends a line: a label with a comma (the call that ends the street) is one edge.
const nodes = new Map([['[]', 0], ['[F]', 0], ['[F, R220]', 0], ['[F, R220, F]', 0]]);
const pre = (p) => { const t = p.slice(1, -1).split(', '); return ['[]', ...t.map((_, i) => `[${t.slice(0, i + 1).join(', ')}]`)]; };
const edge = (p) => M.lastEdge(nodes, pre(p), p);
eq('last edge: the closing call', edge('[F, R220, F, C120, X]'), { parent: '[F, R220, F]', action: 'C120, X' });
eq('last edge: a plain action', edge('[F, R220, F, R770]'), { parent: '[F, R220, F]', action: 'R770' });
eq('last edge: from the root', edge('[R220]'), { parent: '[]', action: 'R220' });

// Units: chip EV in bb stays; an ICM solve in $ becomes CSTE (equity scaled to the table's chips).
near('scale: chip EV', M.evScale([20, 30, 50], [20, 30, 50]), 1);
near('scale: % of the table', M.evScale([20, 30, 50], [25, 30, 45]), 1);
near('scale: $', M.evScale([20, 30, 50], [2500, 3000, 4500]), 0.01);
near('scale: nothing known', M.evScale([20, 30], []), 1);

// A decision: BTN to act on a 4-handed table (CO folded), raise / all-in / fold, blinds posted, chips 100 a bb.
const reach = new Array(169).fill(0);
const AA = 168, AKs = 13 * 12 + 11, T2o = 13 * 0 + 8;
reach[AA] = 1; reach[AKs] = 0.5; reach[T2o] = 1;
const strat = (x) => { const a = new Array(169).fill(0); for (const [k, v] of Object.entries(x)) a[k] = v; return a; };
const state = { stacks: [2000, 2500, 1950, 900], bets: [0, 0, 50, 100], folded: [true, false, false, false], allIn: [false, false, false, false], pot: 175 };
const node = M.preflopNode({
  path: '[F]', seats: ['CO', 'BTN', 'SB', 'BB'], actor: 1, names: ['', 'Terrance Reid', '', ''], bb: 100, state,
  acts: [
    { token: 'F', kind: 'fold', frequency: 0.6, strategy: strat({ [T2o]: 1 }), ev: strat({ [AA]: 0, [AKs]: 0, [T2o]: 0 }), evAvg: 0 },
    { token: 'R200', kind: 'raise', amount: 2, frequency: 0.3, strategy: strat({ [AKs]: 0.4 }), ev: strat({ [AA]: 300, [AKs]: 120, [T2o]: -50 }), evAvg: 100 },
    { token: 'R2500', kind: 'allin', amount: 25, frequency: 0.1, strategy: strat({ [AA]: 1, [AKs]: 0.6 }), ev: strat({ [AA]: 500, [AKs]: 150, [T2o]: -300 }), evAvg: 200 },
  ],
  reach, eq: null, eqr: null, scale: 0.01,
});
eq('node: actor by position', [node.type, node.actor, node.actorKey, node.street, node.name], ['decision', 'BTN', 'BTN', 'preflop', 'Terrance Reid']);
eq('node: pot and to call in bb', [node.pot, node.toCall], [1.75, 1]);
eq('node: stacks behind, the actor first, folded players out', node.stacks, [['BTN', 25], ['SB', 19.5], ['BB', 9]]);
eq('node: actions most aggressive first', node.actions.map((a) => a.label), ['All-in 25bb', 'Raise 2bb', 'Fold']);
eq('node: colours', node.actions.map((a) => a.color), ['#6616BB', '#B0574A', '#6DA2C0']);
eq('node: index = the answer\'s order', node.actions.map((a) => a.index), [2, 1, 0]);
eq('node: frequencies', node.actions.map((a) => a.freq), [0.1, 0.3, 0.6]);
eq('node: only classes in range', Object.keys(node.cells).sort(), ['AA', 'AKs', 'T2o']);
eq('node: combos weighted by reach', [node.cells.AA.combos, node.cells.AKs.combos, node.cells.T2o.combos], [6, 2, 12]);
eq('node: range height share', node.cells.AKs.share, 0.5);
near('node: EV of the class in bb (mix x each action)', node.cells.AKs.ev, 0.4 * 1.2 + 0.6 * 1.5, 1e-12);
eq('node: action EVs scaled', node.cells.AA.actionEv, [0, 3, 5]);
eq('node: the players still to act', node.pending, ['SB', 'BB']);
eq('node: behind by position', node.behind, { CO: 20, BTN: 25, SB: 19.5, BB: 9 });

// The end of a line: everyone folds to the raiser; a call to the flop; an all-in called.
const win = M.preflopEnd({ path: '[F, R200, F, F]', seats: ['CO', 'BTN', 'SB', 'BB'], bb: 100, state: { stacks: [2000, 2300, 1950, 900], bets: [0, 200, 50, 100], folded: [true, false, true, true], allIn: [false, false, false, false], pot: 375 } });
eq('end: a win', [win.type, win.end, win.text], ['terminal', 'win', 'BTN wins 3.75bb']);
const fl = M.preflopEnd({ path: '[F, R200, F, C]', seats: ['CO', 'BTN', 'SB', 'BB'], bb: 100, state: { stacks: [2000, 2300, 1950, 800], bets: [0, 200, 50, 200], folded: [true, false, true, false], allIn: [false, false, false, false], pot: 475 } });
eq('end: the flop', [fl.end, fl.live, fl.text], ['flop', ['BTN', 'BB'], 'BTN vs BB, pot 4.75bb']);
const sd = M.preflopEnd({ path: '[F, R2500, F, C]', seats: ['CO', 'BTN', 'SB', 'BB'], bb: 100, state: { stacks: [2000, 1600, 1950, 0], bets: [0, 900, 50, 900], folded: [true, false, true, false], allIn: [false, false, false, true], pot: 1875 } });
eq('end: an all-in called', [sd.end, sd.text], ['showdown', 'All-in, pot 18.75bb']);

// The strip: seat cards with the action taken, the end card, the players still to act after the current one.
const strip = M.preflopStrip([{ node, token: 'R200' }, { node: fl, token: null }], { cur: 1, names: { BTN: 'Terrance Reid' }, stacks: { BTN: 25 } });
eq('strip: a seat card then the flop', strip.map((c) => c.kind), ['seat', 'street']);
eq('strip: the seat card', [strip[0].pos, strip[0].stack, strip[0].name, strip[0].status], ['BTN', 25, 'Terrance Reid', 'past']);
eq('strip: the action taken', strip[0].acts.filter((a) => a.chosen).map((a) => a.label), ['Raise 2bb']);
eq('strip: the flop card', [strip[1].street, strip[1].pot, strip[1].empty, strip[1].status], ['FLOP', 4.75, true, 'cur']);
const strip2 = M.preflopStrip([{ node, token: null }], {});
eq('strip: the players still to act', strip2.map((c) => `${c.kind}:${c.text || c.pos}`), ['seat:BTN', 'next:SB', 'next:BB']);
eq('strip: end card', M.preflopStrip([{ node: win, token: null }], {})[0], { kind: 'end', index: 0, status: 'cur', text: 'BTN wins 3.75bb' });

// ICM pressure: risk premium and bubble factor per pair, the actor's row, heat by risk premium.
const rows = M.pressureRows({ seats: ['BTN', 'SB', 'BB'], stacksBb: [20, 30, 10], bf: [[null, 1.5, 1.2], [1.8, null, 1.1], [1.3, 1.25, null]], rp: [[null, 10, 4.5], [14.3, null, 2], [6.5, 5.6, null]], actor: 0 });
eq('pressure: rows', rows.map((r) => [r.pos, r.stack, r.actor]), [['BTN', 20, true], ['SB', 30, false], ['BB', 10, false]]);
eq('pressure: the diagonal is empty', rows.map((r, i) => r.cells[i]), [null, null, null]);
eq('pressure: a cell', [rows[1].cells[0].text, rows[1].cells[0].sub], ['+14.3%', '1.80']);
near('pressure: heat 0..1 (25% RP = 1)', rows[0].cells[1].heat, 0.4);
eq('pressure: colours', [M.pressureColor(0), M.pressureColor(1)], ['rgb(246,243,236)', 'rgb(218,144,131)']);

// The tournament setup: blinds in one field (the owner's 100/200(200) form), both ways.
eq('blinds: BB ante', T.blindsText({ sb: 100, bb: 200, ante: 200, anteKind: 'bb' }), '100/200(200)');
eq('blinds: everyone antes', T.blindsText({ sb: 100, bb: 200, ante: 25, anteKind: 'all' }), '100(25)/200(25)');
eq('blinds: no ante', T.blindsText({ sb: 100, bb: 200, ante: 0, anteKind: 'none' }), '100/200');
eq('blinds: millions', T.blindsText({ sb: 2e6, bb: 4e6, ante: 4e6, anteKind: 'bb' }), '2M/4M(4M)');
eq('blinds: thousands', T.blindsText({ sb: 25000, bb: 50000, ante: 50000, anteKind: 'bb' }), '25K/50K(50K)');
eq('blinds: nobody said the ante', T.blindsText({ sb: 100, bb: 200, ante: '', anteKind: '' }), '100/200(?)');
eq('parse: BB ante', T.parseBlinds('100/200(200)'), { sb: 100, bb: 200, ante: 200, anteKind: 'bb' });
eq('parse: everyone', T.parseBlinds('100(25)/200(25)'), { sb: 100, bb: 200, ante: 25, anteKind: 'all' });
eq('parse: none', T.parseBlinds('100/200'), { sb: 100, bb: 200, ante: 0, anteKind: 'none' });
eq('parse: 2M/4M(4M)', T.parseBlinds(' 2M / 4M (4M) '), { sb: 2e6, bb: 4e6, ante: 4e6, anteKind: 'bb' });
eq('parse: 1.5K and commas', T.parseBlinds('1,500/3K(3,000)'), { sb: 1500, bb: 3000, ante: 3000, anteKind: 'bb' });
eq('parse: blinds of 0.5 and 1', T.parseBlinds('0.5(0.125)/1(0.125)'), { sb: 0.5, bb: 1, ante: 0.125, anteKind: 'all' });
eq('stacks in blinds of 0.5 and 1 stay as typed', T.tableChips({ unit: 'bb', bb: 1, players: 3, stacks: [12.5, 40.125, 0.4] }), [12.5, 40.125, 0.4]);
eq('and at the other tables', T.fieldChips({ unit: 'bb', bb: 1, fieldText: '12.5, 0.4' }), [12.5, 0.4]);
{
  // There and back, and what goes into the solve on the way.
  const f = { unit: 'chips', bb: 300, players: 3, stacks: [10000, 12345, 1], avg: 7777, fieldText: '10000\n333' };
  T.switchUnit(f, 'bb');
  eq('10,000 chips of 300 in big blinds', [T.tableChips(f), T.fieldChips(f), T.shownStack(f.stacks[0]), T.shownText(f.fieldText)], [[10000, 12345, 1], [10000, 333], 33.333333, '33.333333\n1.11']);
  T.switchUnit(f, 'chips');
  eq('and back', [f.stacks, f.avg, f.fieldText], [[10000, 12345, 1], 7777, '10000\n333']);
}
eq('in chips', T.tableChips({ unit: 'bb', bb: 5000, players: 2, stacks: [12.5, 40.125] }), [62500, 200625]);
const asked = []; const stub = (a) => { asked.push(a); return { other_stacks: a.stacks }; };
eq('generated stacks keep parts of a blind of 1', await T.generated(stub, { stacks: [12.5, 40.12], bb: 1, left: 20, average: 25.5 }), [12.5, 40.12]);
eq('asked for in hundredths', asked[0], { stacks: [1250, 4012], big_blind: 100, players: 20, average: 2550 });
let err = null; try { T.parseBlinds('100-200'); } catch (e) { err = e.message; }
eq('parse: a readable error', /100\/200\(200\)/.test(err || ''), true);
for (const t of ['100/200(200)', '100(25)/200(25)', '100/200', '2M/4M(4M)', '12.5K/25K(25K)', '0.5(0.125)/1(0.125)', '0.5/1(1)']) eq(`round trip ${t}`, T.blindsText(T.parseBlinds(t)), t);

// Stages, the prize everyone is sure of, the next jump, bands, the slider.
const f = { ...T.defaultQuick(), anteKind: 'bb', ante: 2000, players: 8, entries: 2891, left: 8, payouts: [10, 6, 4, 3, 2.35, 1.8, 1.4, 1.1, 0.85, 0.66, 0.66].map((x) => x * 1e6) };
eq('stages: at a final table', T.stages(f).map((s) => s.label), ['Bubble 12', 'FT bubble 9', 'Final table 8']);
eq('stages: left', T.stages(f).map((s) => s.left), [12, 9, 8]);
eq('prize everyone left is sure of', T.prizeAt(f), 1.1e6);
eq('next jump: 8th to 7th', T.nextJump(f), { from: 8, to: 7, gain: 300000 });
eq('no prize before the money', T.prizeAt({ ...f, left: 40 }), 0);
eq('bands', T.payoutBands([5, 3, 2, 2, 1, 1, 1]), [{ from: 1, to: 1, prize: 5 }, { from: 2, to: 2, prize: 3 }, { from: 3, to: 4, prize: 2 }, { from: 5, to: 7, prize: 1 }]);
eq('slider: the table is 0', T.leftToSlider(8, 8, 2891), 0);
eq('slider: the entries are 1000', T.leftToSlider(2891, 8, 2891), 1000);
eq('slider: back to players left', [0, 1000].map((v) => T.sliderToLeft(v, 8, 2891)), [8, 2891]);
eq('slider: monotone', T.sliderToLeft(500, 8, 2891) > 8 && T.sliderToLeft(500, 8, 2891) < 2891, true);

// ---------- who is out of position after the flop ----------
const H = await import(pathToFileURL(path.join(jsDir, 'hand.js')).href);
const flopOrder = (n, skip) => [...Array(n).keys()].sort((x, y) => H.postflopPlace(n, skip, x) - H.postflopPlace(n, skip, y));
eq('flop order: SB, BB, CO, BTN', flopOrder(4, false), [2, 3, 0, 1]);
eq('flop order: heads-up the BB first', flopOrder(2, false), [1, 0]);
eq('flop order: dead small blind, BB, HJ, CO, BTN', flopOrder(4, true), [3, 0, 1, 2]);
eq('flop order: no skip_sb given', flopOrder(3, undefined), [1, 2, 0]);

// A nodelocked decision says so: a frequency lock is on the decision, a nodelocked range on an action.
const acts = [{ action: 'F' }, { action: 'C100' }, { action: 'R250' }];
eq('no nodelock', M.nodelockText({ actions: acts }, ['Fold', 'Call', 'Raise']), '');
eq('no frequency asked', M.nodelockText({ actions: acts, frequency_lock: { targets: [null, null, null] } }), '');
eq('a frequency lock', M.nodelockText({ actions: acts, frequency_lock: { targets: [null, null, 0.4] } }, ['Fold', 'Call', 'Raise']), 'Raise 40%, the others free');
eq('a nodelocked range', M.nodelockText({ actions: [{ action: 'F', locked: true }, acts[1]] }), 'F by hand');
const cardOf = (locked) => M.preflopStrip([{ node: { type: 'decision', actor: 'SB', behind: { SB: 20 }, path: '[]', actions: [], locked }, token: null }])[0].locked;
eq('the strip marks it', [cardOf(true), cardOf(false)], [true, undefined]);

// The average EV of an action heads-up: a class counts as often as it is dealt against the other range.
const only = (...ks) => Array.from({ length: 169 }, (_, k) => (ks.includes(k) ? 1 : 0));
const at = (name) => M.SERVER_CLASSES.indexOf(name);
const left = M.combosLeft(only(at('AKo')));
eq('combos left of AKo by AA, AKs, AKo, KK, 22', ['AA', 'AKs', 'AKo', 'KK', '22'].map((n) => left[at(n)]), [6, 6, 7, 6, 12]);
eq('every hand leaves 1225', M.combosLeft(new Array(169).fill(1)).every((x) => x === 1225), true);
const evs = new Array(169).fill(null); evs[at('AA')] = 9; evs[at('22')] = 0;
eq('AA is dealt half as often as 22', M.actionEv({ ev: evs, strategy: only(at('AA'), at('22')), left }), 3);
eq('without the other range: by combos', M.actionEv({ ev: evs, strategy: only(at('AA'), at('22')) }), 4.5);
eq('nobody takes it', M.actionEv({ ev: evs, strategy: only(at('KK')) }), null);

process.stdout.write(JSON.stringify({ checks }));
