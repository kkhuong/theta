// Run by tests/bunching_form.rs: the postflop form's bunching effect (web/app/js/postflopform.js): what each setting sends to
// postflop_solve, the folds of a preflop line handed over, a solve's setting read back, the badge. Exits 1 and prints
// the failures.
//
//   node tests/bunching_form.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const P = await import(pathToFileURL(path.join(jsDir, 'postflopform.js')).href);
const Seats = await import(pathToFileURL(path.join(jsDir, 'seats.js')).href);
const { sayBlinds } = await import(pathToFileURL(path.join(jsDir, 'amounts.js')).href);
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const form = (x) => ({ ...structuredClone(P.DEFAULT_FORM), ...x });

// Typed ranges: nothing sent, so the server solves without and says why; off is sent as off.
// The charts by the two positions: on without being asked for, sent as `seats`.
eq('typed spot', P.foldArgs(form({})), { seats: { oop: 'BB', ip: 'BTN' } });
eq('typed spot, off', P.foldArgs(form({ bunching: 'none' })), { bunching: 'none', seats: { oop: 'BB', ip: 'BTN' } });
eq('typed spot, separable', P.foldArgs(form({ bunching: 'separable' })).bunching, { method: 'separable' });
eq('players, pot and depth chosen', Seats.seatsArg(form({ dealt: '6', potType: '3bet', depth: 40 })), { oop: 'BB', ip: 'BTN', players: 6, depth_bb: 40, pot_type: '3bet' });
// Positions that cannot say who folded: asked for, and no method alone is sent (an error on the server). The seats are: without them it would solve another game.
eq('one seat twice', [Seats.seatsAsk(form({ ipPos: 'BB' })), P.foldArgs(form({ ipPos: 'BB', bunching: 'separable' }))], ['Choose different positions', { seats: { oop: 'BB', ip: 'BB' } }]);
eq('no such seat at the table', Seats.seatsAsk(form({ ipPos: 'LJ', dealt: '5' })), 'Choose positions of a 5-handed table');
eq('U9 is a seat', Seats.seatsAsk(form({ ipPos: 'U9' })), null);
// Two dealt in: the big blind and the button, who posts the small blind and has one name.
eq('heads-up: no such seat', Seats.seatsAsk(form({ ipPos: 'CO', dealt: '2' })), 'With two players dealt in, choose BB and BTN');
for (const ipPos of ['SB', 'BTN']) for (const x of [{ dealt: '2' }, { folded: Seats.NOBODY }]) eq(`heads-up, ${ipPos}`, Seats.seatsArg(form({ ipPos, ...x })), { oop: 'BB', ip: 'BTN', players: 2 });
const three = (x) => form({ live: ['SB', 'BB', 'BTN'], players: [], ...x });
eq('three in the pot, two dealt in', [Seats.seatsAsk(three({ dealt: '2' })), Seats.seatsArg(three({ dealt: '2' })).players], ['Choose at least 3 players dealt in', 2]);
for (const [oopPos, ipPos, dealt] of [['BTN', 'BB', '2'], ['SB', 'BB', '2'], ['BTN', 'BB', '']]) eq(`a wrong order is sent: ${oopPos}, ${ipPos}`, P.foldArgs(form({ oopPos, ipPos, dealt, bunching: 'none' })).seats, { oop: dealt && oopPos === 'SB' ? 'BTN' : oopPos, ip: ipPos, ...(dealt ? { players: 2 } : {}) });
eq('three in the pot, nobody folded', Seats.seatsArg(three({ folded: Seats.NOBODY })).players, 3);
eq('players dealt in to choose from', [form({}), three({})].map((f) => Seats.dealtChoices(f).map((x) => x[0]).join(' ')), [' 2 3 4 5 6 7 8 9', ' 3 4 5 6 7 8 9']);

const folds = P.lineFolds([{ seat: 'CO', range: '72o' }, { seat: 'BTN', range: null }, { seat: 'SB', range: '83o' }, { seat: 'BB', range: null }], 'BTN raise, BB call');
eq('line folds', folds.folded.map((x) => x.seat), ['CO', 'SB']);
eq('nobody folded', P.lineFolds([{ seat: 'SB', range: null }, { seat: 'BB', range: null }], ''), 'nobody folded');
eq('nobody folded: sent', P.bunchingArg(form({ folded: Seats.NOBODY, bunching: 'separable' })), 'nobody folded');
const spot = P.spotForm(null, P.flopSpotFields({ args: { big_blind: 100, equity: { model: 'chip_ev' } }, pot: 550, behind: [1800, 1800], oop: 'AA', ip: 'KK', oopSeat: 'BB', ipSeat: 'BTN', folded: folds }).fields);
eq('line: source', P.foldsFrom(spot), 'line');
eq('line: sent', P.bunchingArg(spot), { ...folds, method: 'marginal', by_default: true });
eq('line: separable', P.bunchingArg({ ...spot, bunching: 'separable' }), { ...folds, method: 'separable' });
eq('line: off', P.bunchingArg({ ...spot, bunching: 'none' }), 'none');
eq('a new typed spot forgets the folds', P.bunchingArg(P.spotForm(spot, { board: 'Kh7d2c' })), undefined);

const moved = (x) => { const f = structuredClone({ ...spot, ...x }); P.movePositions(f); return [f.folded, f.lineFolded]; };
eq('moved: a folded seat in the pot', moved({ ipPos: 'CO' }), [null, null]);
eq('moved: the two swapped', moved({ oopPos: 'BTN', ipPos: 'BB' }), [folds, folds]);
eq('moved: nobody had folded', moved({ ipPos: 'CO', folded: Seats.NOBODY, lineFolded: Seats.NOBODY }), [null, null]);
const hand = { default: '8max', in_pot: ['BTN', 'BB'], raiser: 'HJ', left_out: ['HJ'], depth_bb: 40 };
eq('moved: a hand of other seats', moved({ ipPos: 'CO', folded: hand, lineFolded: hand }), [null, null]);

// "From preflop…": the range comes with its seat and, two left in, the other seat and the line's folds.
const took = (who, src, x = {}) => { const f = form(x); P.takeRange(f, who, src); return [f.oopPos, f.ipPos, f.folded, f.lineFolded]; };
eq('from preflop: two left', took('oop', { seat: 'BB', live: ['CO', 'BB'], folds }), ['BB', 'CO', folds, folds]);
eq('from preflop: heads-up', took('ip', { seat: 'SB', live: ['SB', 'BB'], folds: Seats.NOBODY }), ['BB', 'SB', Seats.NOBODY, Seats.NOBODY]);
eq('from preflop: more to act', took('ip', { seat: 'CO', live: ['CO', 'BTN', 'BB'], folds: null }), ['BB', 'CO', null, null]);
eq('from preflop: more to act, an older line of other seats', took('ip', { seat: 'CO', live: ['CO', 'BTN', 'BB'], folds: null }, { folded: folds, lineFolded: folds }), ['BB', 'CO', null, null]);
eq('from a postflop range: nothing said', took('oop', { label: 'OOP' }), ['BB', 'BTN', null, null]);

// A spot that names neither seats nor folds: the form's positions are not the spot's, so it asks; a changed position answers.
const lost = P.spotForm(null, P.solveSpotFields({ board: 'Kh7d2c', pot: 550, stack: 1800, oop_range: 'AA', ip_range: 'KK', bets: {}, cap: 2 }, 100).fields);
eq('positions not in the spot: asked', [P.asksFolds(lost), P.foldArgs(lost)], [true, {}]);
lost.ipPos = 'CO'; P.movePositions(lost);
eq('positions given', [P.asksFolds(lost), P.foldArgs(lost).seats.ip], [false, 'CO']);
eq('a fresh form knows', [P.asksFolds(P.freshForm()), P.foldsText(P.freshForm())], [false, 'Folded: U8 U7 LJ HJ CO SB. 8-max charts, 100bb']);

const backForm = (bunching, seats) => P.spotForm(null, P.solveSpotFields({ board: 'Kh7d2c', pot: 550, stack: 1800, oop_range: 'AA', ip_range: 'KK', bets: {}, cap: 2, bunching, seats }, 100).fields);
const back = (bunching, seats) => P.bunchingArg(backForm(bunching, seats));
eq('back: marginal', back({ ...folds, method: 'marginal' }), { ...folds, method: 'marginal', by_default: true });
eq('back: exact by the server itself is On', back({ ...folds, method: 'exact', by_default: true }), { ...folds, method: 'marginal', by_default: true });
eq('back: separable', back({ ...folds, method: 'separable' }), { ...folds, method: 'separable' });
eq('back: off', back('none'), 'none');
eq('back: nobody folded', back('nobody folded'), 'nobody folded');
for (const b of ['nobody folded', { method: 'none', reason: 'nobody folded before the flop' }]) eq('back: nobody folded, of a heads-up file', P.foldArgs(backForm(b, { oop: 'BB', ip: 'SB' })), { bunching: 'nobody folded', seats: { oop: 'BB', ip: 'BTN', players: 2 } });
eq('back: absent', back(undefined), undefined);
// A spot off for its own reason keeps it, and is not the user's Off.
const why = { method: 'none', reason: 'a reason' };
eq('back: a reason', [back(why), backForm(why).bunching], [why, 'auto']);
// The form's own solve comes back as the form was: positions, table, pot type, method; its charts follow the positions again.
const asked = form({ oopPos: 'SB', ipPos: 'CO', dealt: 6, potType: '3bet', depth: 40, bunching: 'separable' });
const seats = Seats.seatsArg(asked);
const again = backForm({ default: '8max', in_pot: ['CO', 'SB'], depth_bb: 40, read_from: { source: 'seats' }, method: 'separable' }, seats);
eq('back: the form', [P.foldArgs(again), again.folded], [P.foldArgs(asked), null]);
eq('back: the form, off', P.foldArgs(backForm('none', seats)), { bunching: 'none', seats });
// A reviewed hand's line: its seats are the form's positions, its folds the line's.
const h = backForm(hand);
eq('back: a hand', [h.oopPos, h.ipPos, P.foldsFrom(h), h.folded], ['BB', 'BTN', 'line', hand]);
eq('back: a hand, the blinds first', [backForm({ ...hand, in_pot: ['HJ', 'SB'] }).oopPos, backForm({ ...hand, in_pot: ['HJ', 'BTN'] }).oopPos], ['SB', 'HJ']);

eq('badge: none', P.bunchingLabel({ run: { bunching: { method: 'none', reason: 'nobody folded' } } }), { label: 'No bunching', tip: 'Folded cards random: nobody folded' });
eq('badge: marginal', P.bunchingLabel({ run: { bunching: { method: 'marginal', folded: ['CO', 'SB'], line: 'F-F' } } }), { label: 'Bunching', tip: 'Folded CO SB\nF-F' });
eq('badge: positions missing', P.bunchingLabel({ run: { bunching: { method: 'none', reason: 'who folded before the flop is not known: give seats (oop, ip) and big_blind, or bunching' } } }).tip, 'Folded cards random: who folded before the flop is not known: choose the positions');
{ const b = P.bunchingLabel({ run: { bunching: { method: 'marginal', folded: ['HJ'], warning: 'the cheap method can be off' } } }); eq('badge: narrow folds', [b.label, b.warning, b.tip.split('\n')[0]], ['Bunching, unsure', 'the cheap method can be off', 'the cheap method can be off']); }
eq('badge: a seat left out', P.bunchingLabel({ run: { bunching: { method: 'marginal', folded: ['LJ'], left_out: ['HJ'], source: 'default', depth_bb: 40 } } }).tip, 'Folded LJ\nRandom cards HJ\n8-max charts, 40bb');
eq('badge: separable', P.bunchingLabel({ run: { bunching: { method: 'separable', folded: ['SB'] } } }).label, 'Bunching, more exact');

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
// What the form sends, for the Rust side to resolve (bunching_form.rs): name, folded seats expected, request.
const river = { board: 'Kh7d2c5s9h', pot: 5.5, stack: 18 };
const sends = (x) => { const f = form({ ...river, ...x }); return { ...sayBlinds(f, { pot: f.pot, stack: f.stack, ...P.foldArgs(f) }), said: P.foldsText(f) }; };
console.log(JSON.stringify([
  ['typed', 'U8 U7 LJ HJ CO SB', sends({})],
  ['nine players', 'U8 U7 LJ HJ CO BTN SB', sends({ ipPos: 'U9' })],
  ['six players', 'LJ HJ CO SB', sends({ dealt: '6' })],
  ['three players', 'SB', sends({ dealt: '3' })],
  ['a 3-bet pot by its size', 'U8 U7 LJ HJ', sends({ oopPos: 'CO', pot: 20, stack: 30 })],
  ['off', '', sends({ bunching: 'none' })],
  ['two players', '', sends({ dealt: '2' })],
  ['one seat twice', '', sends({ ipPos: 'BB' })],
  ['a limped pot', 'U8 U7 LJ HJ CO SB', sends({ pot: 3.5 })],
  ['a tournament table', 'CO SB', sends({ model: 'icm', payouts: '50, 30, 20', others: '20, 9' })],
  ['a preflop line', 'CO SB', sends({ folded: folds, lineFolded: folds })],
  ['a hand with a squeezed opener', 'U8 U7 LJ CO SB', sends({ folded: hand, lineFolded: hand })],
]));
