// Run by tests/postflop_form.rs: the Postflop form (web/app/js/postflopform.js), its memory, and FGS in it: the seats a position has, a
// preflop spot's table handed over, a saved spot opened, and the request the form sends. Exits 1 and prints the failures.
//
//   node tests/postflop_form.mjs WEB_APP_JS_DIR
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const [jsDir] = process.argv.slice(2);
const { seatOf, positionOf, flopSpotFields, solveSpotFields, spotForm, limitArgs, treeSize, treeFits } = await import(pathToFileURL(path.join(jsDir, 'postflopform.js')).href);
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const refuses = (name, form, says) => { try { limitArgs(form); bad.push(`${name}: not refused`); } catch (e) { if (!e.message.includes(says)) bad.push(`${name}: ${e.message}`); } };

// Amounts in chips (amounts.js): what is typed comes back, is sent, and stays when the big blind is another.
const U = await import(pathToFileURL(path.join(jsDir, 'amounts.js')).href);
{
  const f = spotForm({ amounts: 'chips', blindChips: 5000 }, { board: 'Kh7d2c', pot: 6.5, stack: 16.25 });
  eq('the unit stays with a new spot', [U.blindOf(f), U.unitText(f), U.shown(f, f.pot), U.shown(f, f.stack)], [5000, 'chips', 32500, 81250]);
  for (const blind of [3, 7, 60, 100, 2500, 5000]) for (const chips of [1, 33, 625, 12345, 200625, 0.5]) {
    const g = { amounts: 'chips', blindChips: blind };
    eq(`${chips} chips at ${blind}`, U.shown(g, U.kept(g, chips)), chips);
    eq(`${chips} chips at ${blind}, sent`, U.inUnit(g, { pot: U.kept(g, chips) }).pot, chips);
    eq(`${chips} chips at ${blind}, opened`, U.shown(g, solveSpotFields({ board: 'Kh7d2c5s9h', pot: chips, stack: 10 * chips }, blind).fields.pot), chips);
  }
  eq('in big blinds as typed', [U.kept({}, 4.33), U.shown({}, 4.33), U.shown({}, ''), U.kept(f, null)], [4.33, 4.33, '', null]);
  Object.assign(f, { model: 'fgs', payouts: '50, 30, 20', table: U.keptList(f, '62500, 200625, 100000, 81250'), seated: true, oopPos: 'BB', ipPos: 'BTN', ante: U.kept(f, 625), minBet: U.kept(f, 5000), rake: 5, rakeCap: U.kept(f, 15000) });
  const asked = U.inUnit(f, { pot: f.pot, stack: f.stack, chip_unit: 0.01, seats: { oop: 'BB', ip: 'BTN', big_blind: 1 }, ...limitArgs(f) });
  eq('the question in chips', [asked.pot, asked.stack, asked.chip_unit, asked.seats.big_blind, asked.caps, asked.rake.cap], [32500, 81250, 50, 5000, { min_bet: 5000 }, 15000]);
  eq('its table', [asked.table.table_stacks, asked.table.big_blind, asked.table.small_blind, asked.table.ante], [[62500, 200625, 100000, 81250], 5000, 2500, 625]);
  eq('the stacks as typed', U.shownList(f, f.table), '62500, 200625, 100000, 81250');
  U.setBlind(f, 10000);
  eq('another big blind: the chips stay', [U.shown(f, f.pot), f.pot, U.shownList(f, f.table), U.shown(f, f.ante), U.shown(f, f.sb)], [32500, 3.25, '62500, 200625, 100000, 81250', 625, 5000]);
  const g = { amounts: 'chips', blindChips: 100, pot: 6.5 };
  U.setBlind(g, 5000);
  eq('a spot typed in big blinds stays that', [g.pot, U.shown(g, g.pot)], [6.5, 32500]);
  eq('bb again', [U.shown({ ...f, amounts: 'bb' }, f.pot), U.inUnit({ ...f, amounts: 'bb' }, { pot: f.pot }).pot], [3.25, 3.25]);
}

eq('seats of six', ['LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB', 'U7'].map((p) => seatOf(p, 6)), [0, 1, 2, 3, 4, 5, -1]);
eq('dead small blind', ['HJ', 'CO', 'BTN', 'SB', 'BB'].map((p) => seatOf(p, 4, true)), [0, 1, 2, -1, 3]);
eq('heads-up', ['SB', 'BTN', 'BB', 'CO'].map((p) => seatOf(p, 2)), [0, 0, 1, -1]);
for (const dead of [false, true]) for (let n = 2; n <= 8; n++) for (let s = 0; s < n; s++) eq(`place ${s} of ${n}`, seatOf(positionOf(s, n, dead), n, dead), s);

// A 4-handed preflop spot (100-chip big blind, big blind ante) after BTN raises and BB calls, chips after the line.
const equity = { model: 'fgs', payouts: [50, 30, 20], depth_rules: 'auto', depth_3way: 1, next_level: { at_depth: 2, big_blind: 200, small_blind: 100, ante: 200 } };
const args = { big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_blind_first', moving_button: true, equity };
const line = { args, pot: 550, behind: [700, 1300], others: [900, 450], table: [900, 1300, 450, 700], seats: [3, 1], oop: 'AA', ip: 'KK', oopSeat: 'BB', ipSeat: 'BU' };
const { note, fields } = flopSpotFields(line);
eq('no note', note, null);
const form = spotForm({}, fields);
const sent = limitArgs(form);
eq('the table sent', sent.table, { table_stacks: [9, 13, 4.5, 7], seats: [3, 1], big_blind: 1, small_blind: 0.5, ante: 1, ante_type: 'bb_blind_first', moving_button: true });
eq('the model sent', sent.equity, { model: 'fgs', payouts: [50, 30, 20], depth_3way: 1, next_level: { at_depth: 2, big_blind: 2, small_blind: 1, ante: 2 } });
eq('a fixed depth', limitArgs({ ...form, fgsDepth: '2' }).equity.depth, 2);
eq('depth rules', limitArgs({ ...form, fgsDepth: '2,4,3;5,10,1' }).equity.depth_rules, '2,4,3;5,10,1');
eq('after a dead small blind', (() => { const f = spotForm({}, flopSpotFields({ ...line, args: { ...args, skip_sb: true }, table: [900, 1300, 700], seats: [2, 1] }).fields); return [f.oopPos, f.ipPos, f.deadSb, limitArgs(f).table.seats]; })(), ['BB', 'BTN', true, [2, 1]]);

// A saved request in chips comes back as it was, in big blinds; and what this form sends opens as the same form.
const chips = { pot: 550, stack: 700, equity: { model: 'fgs', payouts: [50, 30, 20], depth: 2 }, table: { table_stacks: [900, 1300, 450, 700], seats: [3, 1], big_blind: 100, small_blind: 50, ante: 12.5 } };
const opened = spotForm({}, solveSpotFields(chips).fields);
eq('opened: pot, stack, positions', [opened.pot, opened.stack, opened.oopPos, opened.ipPos], [5.5, 7, 'BB', 'BTN']);
eq('opened: the table', limitArgs(opened).table, { table_stacks: [9, 13, 4.5, 7], seats: [3, 1], big_blind: 1, small_blind: 0.5, ante: 0.125 });
const again = spotForm({}, solveSpotFields({ pot: form.pot, stack: form.stack, ...sent }).fields);
eq('sent and opened again', limitArgs(again), sent);
const two = spotForm({}, solveSpotFields({ pot: 400, stack: 500, equity: { model: 'fgs', payouts: [60, 40] }, table: { stacks: [500, 800], other_stacks: [], big_blind: 100 } }).fields);
eq('heads-up: the button is the small blind', [two.table, two.oopPos, two.ipPos, limitArgs(two).table.seats], ['8, 5', 'BB', 'SB', [1, 0]]);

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
refuses('short', { ...form, stack: 8 }, 'smaller than the effective stack');

// ICM keeps the seats too (the same values), and bounties come along; what the form cannot hold is chip EV with a note.
const icm = flopSpotFields({ ...line, args: { ...args, equity: { model: 'icm', payouts: [50, 30, 20] } } }).fields;
eq('ICM', limitArgs(spotForm({}, icm)), { equity: { model: 'icm', payouts: [50, 30, 20] }, table: { table_stacks: [9, 13, 4.5, 7], seats: [3, 1] } });
eq('chip EV', limitArgs(spotForm({}, {})), {});
eq('raises alone: a bet and that many', [spotForm({}, solveSpotFields({ ...chips, caps: { max_raises_per_street: 1 } }).fields).cap, spotForm({}, solveSpotFields({ ...chips, cap: 3, caps: { max_raises_per_street: 1 } }).fields).cap, spotForm({}, solveSpotFields(chips).fields).cap], [2, 3, 4]);
// A cash game's rake and every bet limit of the solve go along to the flop.
const cash = { ...args, equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 300 } }, tree: { max_bet: 9000 }, postflop: { postflop_max_bet: 5000, postflop_max_bet_total: 8000, postflop_max_raises_per_street: 3, postflop_bet_increment: 50, postflop_min_bet: 100 } };
const cashForm = spotForm({}, flopSpotFields({ ...line, args: cash }).fields);
eq('rake and bet limits', [limitArgs(cashForm).rake, limitArgs(cashForm).caps, cashForm.maxBetTotal], [{ fraction: 0.05, cap: 3 }, { max_bet: 50, max_raises_per_street: 3, bet_increment: 0.5, min_bet: 1 }, 80]);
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
const pages = ['postflop.js', 'myhands.js'].map((f) => readFileSync(path.join(jsDir, f), 'utf8'));
eq('no page compares the full-precision size', pages.map((t) => /\.mb\s*[<>]=?\s*\w+\.availableMb \* 0\.(7|85)/.test(t)), [false, false]);
eq('both pages ask', pages.map((t) => t.includes('treeFits(')), [true, true]);

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
