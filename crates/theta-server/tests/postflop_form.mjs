// Run by tests/postflop_form.rs: the Postflop form (web/app/js/postflopform.js), its memory, and FGS in it: the seats a position has, a
// preflop spot's table handed over, a saved spot opened, and the request the form sends. Exits 1 and prints the failures.
//
//   node tests/postflop_form.mjs WEB_APP_JS_DIR
import { readFileSync } from 'node:fs';
import { appFiles } from './app_files.mjs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const { seatOf, positionOf } = await import(pathToFileURL(path.join(jsDir, 'positions.js')).href);
const { flopSpotFields, solveSpotFields, spotForm, limitArgs, treeSize, treeFits, targetFields, typeHow, againArgs } = await import(pathToFileURL(path.join(jsDir, 'postflopform.js')).href);
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const refuses = (name, form, says) => { try { limitArgs(form); bad.push(`${name}: not refused`); } catch (e) { if (!e.message.includes(says)) bad.push(`${name}: ${e.message}`); } };

// Amounts (amounts.js): the form and its question are in the game's own chips with its blinds; "bb" is a way of typing and showing.
const U = await import(pathToFileURL(path.join(jsDir, 'amounts.js')).href);
const { sendSettings } = await import(pathToFileURL(path.join(jsDir, 'advancedmodel.js')).href);
const { POSTFLOP_SETTINGS } = await import(pathToFileURL(path.join(jsDir, 'postflopsettings.js')).href);
const { cashGame } = await import(pathToFileURL(path.join(jsDir, 'cashgames.js')).href);
const question = (f) => U.sayBlinds(f, sendSettings(POSTFLOP_SETTINGS, f, { pot: Number(f.pot), stack: Number(f.stack), ...limitArgs(f) }));
/** A form typed as `unit` shows it: every amount given in dollars. */
const typed = (unit, { sb, bigBlind }, dollars, more = {}) => {
  const f = spotForm({}, { board: 'Kh7d2c' });
  f.amounts = unit;
  U.setBlinds(f, { sb, bigBlind });
  for (const [k, x] of Object.entries(dollars)) f[k] = U.kept(f, unit === 'chips' ? x : x / bigBlind);
  return Object.assign(f, more);
};
eq('0.5 / 1: the question it always was, with its blinds', question(spotForm({}, { pot: 5.5, stack: 97.25 })), { pot: 5.5, stack: 97.25, chip_unit: 0.01, small_blind: 0.5, big_blind: 1 });
eq('a form of before, without blinds', [U.blindOf({ pot: 6 }), U.smallOf({ pot: 6 }), U.shown({ pot: 6 }, 6)], [1, 0.5, 6]);
{
  const game = { pot: 20, stack: 300, chipUnit: 1, rakeCap: 5 };
  const [dollars, bb] = ['chips', 'bb'].map((unit) => question(typed(unit, { sb: 1, bigBlind: 3 }, game, { rake: 10 })));
  eq('$1/$3 in dollars', [dollars.pot, dollars.stack, dollars.chip_unit, dollars.rake, dollars.small_blind, dollars.big_blind], [20, 300, 1, { fraction: 0.1, cap: 5 }, 1, 3]);
  eq('$1/$3 in bb: the same question', bb, dollars);
  const big = { pot: 45, stack: 1000, chipUnit: 5, rakeCap: 6, minBet: 10, maxBet: 300 };
  const [d5, b5] = ['chips', 'bb'].map((unit) => question(typed(unit, { sb: 3, bigBlind: 5 }, big, { rake: 10 })));
  eq('$3/$5/$10 in dollars', [d5.pot, d5.stack, d5.chip_unit, d5.caps, d5.small_blind, d5.big_blind], [45, 1000, 5, { max_bet: 300, min_bet: 10 }, 3, 5]);
  eq('$3/$5/$10 in bb: the same question', b5, d5);
  // The presets: their blinds, step, limits and rake, in dollars.
  for (const [id, want] of [['wa-1-3', [1, 3, 1, { max_bet: 300, max_raises_per_street: 3, bet_increment: 1, min_bet: 3 }, 5]], ['wa-3-5-10', [3, 5, 5, { max_bet: 300, max_raises_per_street: 3, bet_increment: 5, min_bet: 10 }, 6]]]) for (const amounts of ['bb', 'chips']) {
    const f = Object.assign(spotForm({}, { board: 'Kh7d2c', pot: 6, stack: 90 }), { amounts, cash: id });
    U.takeGame(f, cashGame(id), 'chipUnit');
    const q = question(f);
    eq(`${id}, ${amounts}`, [q.small_blind, q.big_blind, q.chip_unit, q.caps, q.rake.cap, q.pot, q.stack], [...want, 6 * want[1], 90 * want[1]]);
  }
}
for (const [blind, step] of [[1, 0.01], [3, 0.01], [5, 0.05], [100, 1], [5000, 50], [0.02, 0.0001], [10000, 100]]) eq(`round bets to, at ${blind}`, U.stepOf(blind), step);
eq('2.5 bb at 1/3 is 7.5 chips', U.kept({ bigBlind: 3 }, 2.5), 7.5);
for (const blind of [3, 7, 60, 100, 2500, 5000]) for (const chips of [1, 33, 625, 12345, 200625, 0.5]) for (const amounts of ['chips', 'bb']) {
  const g = { amounts, bigBlind: blind };
  eq(`${chips} chips at ${blind}, ${amounts}`, U.kept(g, U.shown(g, chips)), chips);
  eq(`${chips} chips at ${blind}, opened`, solveSpotFields({ board: 'Kh7d2c5s9h', pot: chips, stack: 10 * chips, big_blind: blind }).fields.pot, chips);
}
{
  // Another big blind: what was typed in chips stays, nodelocks and sizes by runout too; what was typed in big blinds stays that.
  const spot = () => ({ pot: 20, stack: 300, chipUnit: 0.01, table: '300, 600', runoutBets: '[{"street":"river","line":"c:b2:c"}]', locks: [{ line: 'x-b3', player: 'BB', strategy: { b12: 'AA' } }], sb: 1, bigBlind: 3 });
  const [chips, bb] = [Object.assign(spot(), { amounts: 'chips', chipsTyped: true }), Object.assign(spot(), { amounts: 'bb' })];
  for (const f of [chips, bb]) U.setBlinds(f, { sb: 5, bigBlind: 10 });
  eq('chips stay', [chips.pot, chips.table, chips.runoutBets, chips.locks[0], chips.chipUnit], [20, '300, 600', spot().runoutBets, spot().locks[0], 0.1]);
  eq('big blinds stay', [bb.pot / 10, U.shownList(bb, bb.table), bb.locks[0], U.shownRules(bb, bb.runoutBets)], [20 / 3, '100, 200', { line: 'x-b10', player: 'BB', strategy: { b40: 'AA' } }, U.shownRules(Object.assign(spot(), { amounts: 'bb' }), spot().runoutBets)].map((x, i) => (i ? x : bb.pot / 10)));
  if (Math.abs(bb.pot - 200 / 3) > 1e-5) bad.push(`big blinds stay: a pot of ${bb.pot}`);
  eq('the bets of a line in bb', [U.shownRules({ amounts: 'bb', bigBlind: 4 }, '{"line":"c:b2:c"}'), U.keptRules({ amounts: 'bb', bigBlind: 4 }, '{"line":"c:b0.5:c"}')], ['{"line":"c:b0.5:c"}', '{"line":"c:b2:c"}']);
}
// A file opens in its own unit, whatever the payouts and the positions say.
eq('a file at 1/3', (({ bigBlind, sb, amounts, pot }) => [bigBlind, sb, amounts, pot])(spotForm({}, solveSpotFields({ pot: 20, stack: 300, small_blind: 1, big_blind: 3 }).fields)), [3, 1, 'chips', 20]);
eq('a file at 0.5/1', spotForm({ amounts: 'chips' }, solveSpotFields({ pot: 20, stack: 300, small_blind: 0.5, big_blind: 1 }).fields).amounts, 'bb');

eq('seats of six', ['LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB', 'U7'].map((p) => seatOf(p, 6)), [0, 1, 2, 3, 4, 5, -1]);
eq('dead small blind', ['HJ', 'CO', 'BTN', 'SB', 'BB'].map((p) => seatOf(p, 4, true)), [0, 1, 2, -1, 3]);
eq('heads-up', ['SB', 'BTN', 'BB', 'CO'].map((p) => seatOf(p, 2)), [0, 0, 1, -1]);
{
  // A heads-up hand after the flop, chip EV: nobody folded, so two were dealt in, and the spot says so.
  const { foldArgs } = await import(pathToFileURL(path.join(jsDir, 'postflopform.js')).href);
  const { NOBODY } = await import(pathToFileURL(path.join(jsDir, 'seats.js')).href);
  const { fields } = flopSpotFields({ args: { big_blind: 2, small_blind: 1, equity: { model: 'chip_ev' } }, pot: 12, behind: [294, 294], oop: 'AA', ip: 'KK', oopSeat: 'BB', ipSeat: 'SB', folded: NOBODY });
  eq('heads-up after the flop', foldArgs(spotForm({}, fields)), { bunching: NOBODY, seats: { oop: 'BB', ip: 'BTN', players: 2 } });
}
for (const dead of [false, true]) for (let n = 2; n <= 8; n++) for (let s = 0; s < n; s++) eq(`place ${s} of ${n}`, seatOf(positionOf(s, n, dead), n, dead), s);

// A 4-handed preflop spot (100-chip big blind, big blind ante) after BTN raises and BB calls, chips after the line.
{
  const spot = { board: 'Kh7d2c5s9h', pot: 9, stack: 20, oop_range: 'AA', ip_range: 'KK' };
  eq('how finely a file counts chips', U.sayBlinds(spotForm(null, solveSpotFields({ ...spot, parts_of_a_chip: 100 }).fields), {}).parts_of_a_chip, 100);
}
const equity = { model: 'fgs', payouts: [50, 30, 20], depth_rules: 'auto', depth_3way: 1, next_level: { at_depth: 2, big_blind: 200, small_blind: 100, ante: 200 } };
const args = { big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_blind_first', moving_button: true, equity };
const line = { args, pot: 550, behind: [700, 1300], others: [900, 450], table: [900, 1300, 450, 700], seats: [3, 1], oop: 'AA', ip: 'KK', oopSeat: 'BB', ipSeat: 'BU' };
const { note, fields } = flopSpotFields(line);
eq('no note', note, null);
const form = spotForm({}, fields);
const sent = U.sayBlinds(form, limitArgs(form));
eq('the table sent', sent.table, { table_stacks: [900, 1300, 450, 700], seats: [3, 1], moving_button: true });
eq('the ante sent', [sent.ante, sent.ante_type], [100, 'bb_blind_first']);
eq('the model sent', sent.equity, { model: 'fgs', payouts: [50, 30, 20], depth_3way: 1, next_level: { at_depth: 2, big_blind: 200, small_blind: 100, ante: 200 } });
eq('its blinds and step', [form.bigBlind, form.sb, form.chipUnit, form.amounts, U.shown(form, form.pot)], [100, 50, 1, 'bb', 5.5]);
// A flop from a preflop solve has everything of it, in its own chips: blinds, the ante and who pays it, stacks, payouts, depth and the next level.
for (const [sb, bb] of [[0.5, 1], [2500, 5000]]) for (const [type, ante] of [['regular', 0.125], ['bb_blind_first', 1], ['bb_ante_first', 1], ['regular', 0]]) {
  const x = (v) => v * bb;
  const hand = { big_blind: bb, small_blind: sb, ante: x(ante), ante_type: type, equity: { model: 'fgs', payouts: [50, 30, 20], depth: 2, next_level: { at_depth: 1, big_blind: x(2), small_blind: x(1), ante: x(2) } } };
  const f = spotForm({}, flopSpotFields({ ...line, args: hand, pot: x(5.5), behind: [x(7), x(13)], others: [x(9), x(4.5)], table: [9, 13, 4.5, 7].map(x) }).fields);
  const q = question(f);
  eq(`from preflop at ${sb}/${bb}, ${type} ${ante}`, [q.pot, q.stack, q.small_blind, q.big_blind, q.ante, q.ante_type, q.table, q.equity], [x(5.5), x(7), sb, bb, x(ante), type,
    { table_stacks: [9, 13, 4.5, 7].map(x), seats: [3, 1] },
    { model: 'fgs', payouts: [50, 30, 20], depth: 2, next_level: { at_depth: 1, big_blind: x(2), small_blind: x(1), ante: x(2) } }]);
}
{ // Under chip EV too, and a cash game has none; typed by hand it is not known.
  const chip = (ante) => question(spotForm({}, flopSpotFields({ ...line, args: { ...args, ante, equity: { model: 'chip_ev' } } }).fields));
  eq('chip EV from preflop', [chip(100).ante, chip(100).ante_type, chip(undefined).ante], [100, 'bb_blind_first', undefined]);
  const cash = spotForm({}, { board: 'Kh7d2c' });
  eq('typed: not known', 'ante' in question(cash), false);
  U.takeGame(cash, cashGame('wa-1-3'), 'chipUnit');
  eq('a cash game', question(cash).ante, 0);
  // Forms kept from before the ante was asked for.
  const kept = (x) => question({ ...spotForm({}, { board: 'Kh7d2c' }), ...U.keptAnte({ anteType: 'regular', ante: '', ...x }) }).ante;
  eq('a kept form', [kept({ cash: 'wa-1-3' }), kept({}), kept({ ante: 0.125 })], [0, undefined, 0.125]);
  eq('from before the ante had a payer', [U.keptAnte({ cash: 'wa-1-3' }).anteType, U.keptAnte({}).anteType], ['none', '']);
  eq('chosen today, no size yet: stays', U.keptAnte({ anteType: 'regular', ante: '', cash: 'wa-1-3', bigBlind: 3 }).anteType, 'regular');
  eq('a kept form without a preset: not chosen', [U.keptAnte({ anteType: 'regular', ante: '' }).anteType, U.keptAnte({ anteType: 'regular', ante: '', bigBlind: 1 }).anteType], ['', 'regular']);
}
for (const type of ['bb_blind_first', 'regular']) {
  const hand = { big_blind: 100, small_blind: 50, ante: 0, ante_type: type, equity: { model: 'fgs', payouts: [50, 30, 20], next_level: { at_depth: 1, big_blind: 200, small_blind: 100, ante: 200 } } };
  const q = question(spotForm({}, flopSpotFields({ ...line, args: hand }).fields));
  eq(`from preflop: the ante comes with the next level, ${type}`, [q.ante, q.ante_type, q.equity.next_level.ante], [0, type, 200]);
}
eq('a fixed depth', limitArgs({ ...form, fgsDepth: '2' }).equity.depth, 2);
eq('depth rules', limitArgs({ ...form, fgsDepth: '2,4,3;5,10,1' }).equity.depth_rules, '2,4,3;5,10,1');
eq('after a dead small blind', (() => { const f = spotForm({}, flopSpotFields({ ...line, args: { ...args, skip_sb: true }, table: [900, 1300, 700], seats: [2, 1] }).fields); return [f.oopPos, f.ipPos, f.deadSb, limitArgs(f).table.seats]; })(), ['BB', 'BTN', true, [2, 1]]);

// A saved request in chips comes back as it was; and what this form sends opens as the same form.
const chips = { pot: 550, stack: 700, equity: { model: 'fgs', payouts: [50, 30, 20], depth: 2 }, table: { table_stacks: [900, 1300, 450, 700], seats: [3, 1] }, ante: 12.5, ante_type: 'regular', big_blind: 100, small_blind: 50 };
const opened = spotForm({}, solveSpotFields(chips).fields);
eq('opened: pot, stack, positions', [opened.pot, opened.stack, opened.oopPos, opened.ipPos], [550, 700, 'BB', 'BTN']);
// What a question does not say of its ante, the form asks: no kind, no size.
{
  const { anteFields } = U;
  eq('an ante without its kind', [anteFields({ ante: 1 }).anteType, anteFields({ ante: 0, equity: { next_level: { ante: 2 } } }).nextAnteType, anteFields({}).anteType], ['', '', '']);
}
eq('opened: the table and the ante', [limitArgs(opened).table, opened.ante, opened.anteType], [{ table_stacks: [900, 1300, 450, 700], seats: [3, 1] }, 12.5, 'regular']);
const again = spotForm({}, solveSpotFields({ pot: form.pot, stack: form.stack, ...sent }).fields);
eq('sent and opened again', U.sayBlinds(again, limitArgs(again)), sent);
const two = spotForm({}, solveSpotFields({ pot: 400, stack: 500, equity: { model: 'fgs', payouts: [60, 40] }, table: { stacks: [500, 800], other_stacks: [] }, big_blind: 100, ante: 0 }).fields);
// The two of a request that names them only for its folds: the first to act after the flop is out of position.
for (const [name, in_pot, players, order] of [['heads-up', ['BTN', 'BB'], 2, ['BB', 'BTN']], ['heads-up, the button as the small blind', ['SB', 'BB'], 2, ['BB', 'SB']],
  ['a full table, button and big blind', ['BTN', 'BB'], 8, ['BB', 'BTN']], ['a full table, the blinds', ['SB', 'BB'], 8, ['SB', 'BB']]]) {
  const { fields } = solveSpotFields({ board: 'Kh7d2c', pot: 5, stack: 20, oop_range: 'QQ', ip_range: 'AA', bunching: { folded: [], in_pot, players } });
  eq(`who is out of position: ${name}`, [fields.oopPos, fields.ipPos], order);
}
eq('heads-up: the button is the small blind', [two.table, two.oopPos, two.ipPos, limitArgs(two).table.seats], ['800, 500', 'BB', 'SB', [1, 0]]);

// What a request leaves out is what the server took for it, not the form's own sizes: a file of the program solved again asked
// another tree without a word.
const left = (x) => { const f = spotForm({}, solveSpotFields({ board: 'Qs8d3c4h9c', pot: 22, stack: 61, oop_range: 'QQ', ip_range: 'AA', ...x }).fields); return [f.bets.river, f.cap]; };
eq('no sizes: the server\'s', left({}), [['33,75', '60'], 4]);
eq('bets alone: its raises', left({ bets: { river: { bet: '50' } }, cap: 2 }), [['50', '60'], 2]);
eq('sizes alone are bets', [left({ bets: { river: '50' } })[0], left({ bets: { river: [50, 'a'] } })[0]], [['50', '60'], ['50,a', '60']]);
eq('no bets stay none', left({ bets: { river: { bet: '', raise: '' } }, cap: 1 }), [['', ''], 1]);

refuses('no such seat', { ...form, ipPos: 'HJ' }, 'no HJ');
refuses('one seat', { ...form, ipPos: 'BB' }, 'same seat');
refuses('no table', { ...form, table: '' }, 'every player');
refuses('short', { ...form, stack: 800 }, 'smaller than the effective stack');

// ICM keeps the seats too (the same values), and bounties come along; what the form cannot hold is chip EV with a note.
const icm = flopSpotFields({ ...line, args: { ...args, equity: { model: 'icm', payouts: [50, 30, 20] } } }).fields;
eq('ICM', limitArgs(spotForm({}, icm)), { equity: { model: 'icm', payouts: [50, 30, 20] }, table: { table_stacks: [900, 1300, 450, 700], seats: [3, 1] } });
eq('chip EV', limitArgs(spotForm({}, {})), {});
{
  // A file whose call named no sizes: those it was solved with, not today's.
  const menu = (bet, raise) => ({ bet, raise, reraise: [], donk: null, allin: false });
  const tree = { bets: [0, 1].map((p) => [menu([], []), menu([40], [70]), menu([p ? 45 : 90, 120], [])]), bets_and_raises_per_street: 3 };
  const of = (more) => { const { bets, cap } = solveSpotFields({ board: 'Qs8d3c4h', pot: 22, stack: 61, ...more }, 1, undefined, tree).fields; return [bets.flop, bets.turn, bets.river, cap]; };
  eq('sizes nobody typed are the file\'s', of({}), [['33,75', '60'], ['40', '70'], ['45,120', '60'], 3]);
  eq('typed ones stay', of({ bets: { turn: { bet: '25' }, ip: { river: { bet: '45,120' } } }, cap: 2 }), [['33,75', '60'], ['25', '70'], ['90,120', '60'], 2]);
}
eq('raises alone: a bet and that many', [spotForm({}, solveSpotFields({ ...chips, caps: { max_raises_per_street: 1 } }).fields).cap, spotForm({}, solveSpotFields({ ...chips, cap: 3, caps: { max_raises_per_street: 1 } }).fields).cap, spotForm({}, solveSpotFields(chips).fields).cap], [2, 3, 4]);
// A cash game's rake and every bet limit of the solve go along to the flop.
const cash = { ...args, equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 300 } }, tree: { max_bet: 9000 }, postflop: { postflop_max_bet: 5000, postflop_max_bet_total: 8000, postflop_max_raises_per_street: 3, postflop_bet_increment: 50, postflop_min_bet: 200 } };
const cashForm = spotForm({}, flopSpotFields({ ...line, args: cash }).fields);
eq('rake and bet limits', [limitArgs(cashForm).rake, limitArgs(cashForm).caps, cashForm.maxBetTotal], [{ fraction: 0.05, cap: 300 }, { max_bet: 5000, max_raises_per_street: 3, bet_increment: 50, min_bet: 200 }, 8000]);
// The smallest bet is the big blind, which the server takes by itself: only a larger one of the game's own is asked for and sent.
{
  const from = (more) => limitArgs(spotForm({}, solveSpotFields({ ...chips, big_blind: 100, ...more }).fields)).caps?.min_bet;
  eq('smallest bet of a spot', [from({}), from({ caps: { min_bet: 100 } }), from({ caps: { min_bet: 'none' } }), from({ caps: { min_bet: 50 } }), from({ caps: { min_bet: 250 } })], [undefined, undefined, 'none', undefined, 250]);
  const to = (straddle) => limitArgs(spotForm({}, flopSpotFields({ ...line, args: { ...args, straddle } }).fields)).caps?.min_bet;
  eq('smallest bet after a straddle', ['off', 'single', 'double'].map(to), [undefined, 2 * args.big_blind, 4 * args.big_blind]);
}
const pko = flopSpotFields({ ...line, args: { ...args, equity: { ...equity, bounty: { type: 'knockout', amount: 5 } } } });
for (const [straddle, model] of [['off', 'fgs'], ['single', undefined], ['button', undefined]]) {
  const s = flopSpotFields({ ...line, args: { ...args, straddle } });
  eq(`straddle ${straddle}`, [s.fields.model, !!s.note?.includes('straddle')], [model, model === undefined]);
}
const dead = spotForm({}, solveSpotFields({ ...chips, table: { ...chips.table, table_stacks: [900, 1300, 700], seats: [2, 1] } }).fields);
eq('opened after a dead small blind', [dead.oopPos, dead.ipPos, dead.deadSb, limitArgs(dead).table.seats], ['BB', 'BTN', true, [2, 1]]);
eq('bounties', [pko.note, pko.fields.model, limitArgs(spotForm({}, pko.fields)).equity.bounty], [null, 'fgs', { type: 'knockout', amount: 5 }]);
// What has to fit in the free memory is the tree in the storage it is solved in, not in full precision.
const est = (storage, mb, fits_in_memory = true) => ({ storage, memory_bytes: mb * 1e6, fits_in_memory });
eq('16-bit chosen', treeSize(4000, est('16bit', 2000), '16bit'), { storage: '16bit', storageMb: 2000 });
eq('compact chosen', treeSize(4000, est('compact', 600), 'compact'), { storage: 'compact', storageMb: 600 });
eq('chosen and too big: its own size', treeSize(40000, est('16bit', 20000, false), '16bit'), { storage: '16bit', storageMb: 20000 });
eq('auto takes compact', treeSize(4000, est('compact', 600), 'auto'), { storage: 'compact', storageMb: 600 });
eq('auto, nothing fits', treeSize(40000, est('compact', 6000, false)), { storage: 'f32', storageMb: 40000 });
eq('full precision', [treeSize(400, null), treeSize(400, est('f32', 400), 'f32')], [{ storage: 'f32', storageMb: 400 }, { storage: 'f32', storageMb: 400 }]);
eq('it fits', [treeFits({ availableMb: 3000, storageMb: 2000 }, 0.85), treeFits({ availableMb: 3000, storageMb: 4000 }, 0.85), treeFits({ availableMb: 0, storageMb: 4000 }, 0.85)], [true, false, true]);
// (The pages ask treeFits, not the full-precision size.)
const read = (file) => readFileSync(path.join(jsDir, file), 'utf8');
const postflopPage = appFiles(jsDir).filter((file) => /^postflop(\/.*)?\.js$/.test(file)).map(read).join('\n');
const pages = [postflopPage, read('myhands.js')];
eq('no page compares the full-precision size', pages.map((t) => /\.mb\s*[<>]=?\s*\w+\.availableMb \* 0\.(7|85)/.test(t)), [false, false]);
eq('both pages ask', pages.map((t) => t.includes('treeFits(')), [true, true]);

// An opened spot brings its own accuracy, rule and limit (postflop_load's `target`); what is typed then wins; the next spot has the person's own back.
{
  const how = (f) => [f.accuracy, f.maxIterations, f.accuracyOf];
  const own = spotForm({ accuracy: 0.2, maxIterations: '' }, { board: 'Kh7d2c' });
  const target = targetFields({ accuracy_pct: 0.05, max_iterations: 5000, accuracy_of: 'mean gain', from: 'the solve\'s own' });
  const opened = spotForm(own, { board: 'Kh7d2c', ...target });
  eq('opened: the file\'s', how(opened), [0.05, 5000, 'mean gain']);
  eq('and so its nodelocks', againArgs(opened), { accuracy: 0.05, max_iterations: 5000, accuracy_of: 'mean gain' });
  eq('a rule typed since wins', againArgs(opened, 'largest gain').accuracy_of, 'largest gain');
  eq('a spot solved here keeps its rule', againArgs({ ...own, accuracy: '0.2', maxIterations: 2000 }), { accuracy: 0.2, max_iterations: 2000 });
  eq('a blank field is what the spot was solved to', againArgs({ ...own, accuracy: '', maxIterations: '' }), {});
  eq('another file after it, then a new spot', how(spotForm(spotForm(opened, { ...target, accuracy: 1.5 }), { board: 'Qh7d2c' })), [0.2, '', '']);
  typeHow(opened, 'accuracy', 0.3);
  eq('typed: it wins', how(opened), [0.3, 5000, 'mean gain']);
  eq('and stays, the file\'s limit does not', how(spotForm(opened, { board: 'Qh7d2c' })), [0.3, '', '']);
  eq('the page: opening fills the form', postflopPage.includes('...targetFields(opened.target)'), true);
  const solves = [...postflopPage.matchAll(/ask\((?:op|'postflop_(?:resolve|lock|trust)'), [^\n]*/g)].map((m) => m[0]);
  eq('the page: every solve again goes by it', [solves.length, solves.every((s) => /\.\.\.(?:pageParts\.setup\.again\(\)|goingOn)/.test(s))], [6, true]);
}

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
