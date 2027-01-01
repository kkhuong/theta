// Run by tests/spot_form.rs: the preflop spot form's Small blind field while "Dead small blind" is ticked
// (web/app/js/tourney.js sbFieldState, used by spotform.js). Exits 1 and prints the failures.
//
//   node tests/spot_form.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import './small_page.mjs';

const [jsDir] = process.argv.slice(2);
const { sbFieldState } = await import(pathToFileURL(path.join(jsDir, 'tourney.js')).href);
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
eq('ticked: disabled with the tooltip', sbFieldState({ skipSb: true, sb: 0.5 }), { disabled: true, title: 'Dead small blind: no small blind is posted' });
eq('unticked: enabled', sbFieldState({ skipSb: false, sb: 0.5 }), { disabled: false, title: '' });
eq('absent: enabled', sbFieldState({}), { disabled: false, title: '' });
// The form's value is never touched: ticking and unticking leaves sb as it was.
const f = { skipSb: false, sb: 0.5 };
f.skipSb = true; sbFieldState(f); f.skipSb = false;
eq('value kept through tick and untick', f, { skipSb: false, sb: 0.5 });
// Averaging on the postflop form and on its result.
const { AVERAGING, averagingLabel, DEFAULT_FORM } = await import(pathToFileURL(path.join(jsDir, 'postflopform.js')).href);
eq('averaging: automatic unless chosen', [DEFAULT_FORM.variant, AVERAGING[0].slice(0, 2)], ['', ['', 'Automatic']]);
// One control for it, in the Advanced section, with every weight; no second field that would send the same argument.
const { POSTFLOP_SETTINGS } = await import(pathToFileURL(path.join(jsDir, 'postflopsettings.js')).href);
const variant = POSTFLOP_SETTINGS.filter((s) => s.arg === 'cfr_variant');
eq('averaging: one control', [variant.length, variant[0].key, variant[0].def, DEFAULT_FORM.averaging], [1, 'variant', '', undefined]);
eq('averaging: every weight can be chosen', AVERAGING.filter(([v]) => !variant[0].options.some(([o]) => o === v)), []);
// Research methods: in no menu, but a spot, a file or a stored form that has one shows it, keeps it and sends it.
{
  const M = await import(pathToFileURL(path.join(jsDir, 'advancedmodel.js')).href);
  const { MULTIWAY_SETTINGS } = await import(pathToFileURL(path.join(jsDir, 'multiwaysettings.js')).href);
  const HIDDEN = ['linear', 'dcfr-pf', 'pcfr+', 'pdcfr+', 'sapcfr+', 'apcfr+', 'apdcfr+', 'sapdcfr+', 'iro-prm+'];
  const menu = (s, v) => M.menuOf(s, v).map((o) => o[0]);
  const [two, more] = [variant[0], MULTIWAY_SETTINGS.find((s) => s.key === 'algorithm')];
  eq('2-way menu', menu(two, ''), ['', 'dcfr', 'dcfr-g3', 'dcfr-g4', 'dcfr+']);
  eq('3-way menu', menu(more, 'dcfr'), ['dcfr', 'cfr+', 'dcfr+', 'vanilla', 'mccfr']);
  for (const [s, settings, names] of [[two, POSTFLOP_SETTINGS, HIDDEN], [more, MULTIWAY_SETTINGS, HIDDEN.filter((n) => !['pdcfr+', 'sapdcfr+', 'iro-prm+'].includes(n))]]) {
    for (const name of names) {
      const f = { ...M.readSettings(settings, { [s.arg]: name }), board: 'Kh7d2c5s' };
      eq(`${name}: its spot's menu has it, and no other hidden one`, menu(s, f[s.key]).filter((v) => HIDDEN.includes(v)), [name]);
      eq(`${name}: sent as it is`, M.sendSettings([s], f, {}), { [s.arg]: name });
    }
  }
}
eq('averaging used: automatic on a turn or a deep flop', averagingLabel({ cfr_variant: 'dcfr-g4' }), 't⁴');
eq('averaging used: chosen', averagingLabel({ cfr_variant: 'dcfr' }), 't²');
eq('averaging used: not named, or no averages', [averagingLabel({}), averagingLabel(null), averagingLabel({ cfr_variant: 'dcfr+' })], [null, null, null]);
// A hand that does not say what it is: a chip EV tournament opened as a cash game showed its chips as dollars and lost its ante.
const { gameKind } = await import(pathToFileURL(path.join(jsDir, 'spot.js')).href);
const chipEv = { equity: { model: 'chip_ev' }, big_blind: 100, small_blind: 50 };
eq('a tournament in chip EV', [gameKind({ ...chipEv, ante: 100 }), gameKind(chipEv), gameKind({ ...chipEv, big_blind: 2, ante: 0.25 })], ['tournament', 'tournament', 'tournament']);
eq('prizes are a tournament', gameKind({ equity: { model: 'icm', payouts: [5, 3] }, big_blind: 1 }), 'tournament');
eq('a cash game', [gameKind({ equity: { model: 'chip_ev', rake: { fraction: 0.05, cap: 5 } }, big_blind: 100 }), gameKind({ equity: { model: 'chip_ev' }, big_blind: 3 }), gameKind({ big_blind: 5 })], ['cash', 'cash', 'cash']);
// FGS with raised blinds: nothing about an ante is assumed. The new one's size is asked, and with no ante now who posts it.
const T = await import(pathToFileURL(path.join(jsDir, 'spot.js')).href);
// (The betting part of the form reads nash's schema: here one without bet settings.)
const kindsOf = (...types) => ({ oneOf: types.map((t) => ({ properties: { type: { const: t } } })) });
const operations = [{ name: 'nash', input_schema: { properties: { tree: kindsOf('simple', 'general', 'script'), postflop: kindsOf('off', 'basic', 'general') } } }];
globalThis.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, json: async () => ({ operations }), text: async () => JSON.stringify({ operations }) });
const { formFromArgs } = await import(pathToFileURL(path.join(jsDir, 'spotform.js')).href);
const fgs = (x, level = {}) => ({ ...T.defaultForm(), anteMode: 'bb', ante: 1, players: 3, stacks: [8, 14, 11], left: 3, payouts: '50, 30, 20', model: 'fgs', ...x, nextLevel: { on: true, at: 1, sb: 1, bb: 2, ante: 2, from: '', ...level } });
const sent = async (f) => { try { const a = await T.argsOf(f); return [a.ante, a.ante_type, a.equity.next_level.ante]; } catch (e) { return e.arg; } };
const none = { anteMode: 'none' };
for (const [name, f, want] of [
  ['the big blind\'s now', fgs({}), [100, 'bb_blind_first', 200]],
  ['no size', fgs({}, { ante: '' }), 'equity.next_level.ante'], ['no size, null', fgs({}, { ante: null }), 'equity.next_level.ante'],
  ['0 is none', fgs({}, { ante: 0 }), [100, 'bb_blind_first', 0]],
  ['none now, nobody pays the new one', fgs(none), 'equity.next_level.ante'],
  ['an ante of 0 now is none', fgs({ ante: 0 }), 'equity.next_level.ante'],
  ['none now, the big blind pays', fgs(none, { from: 'bb_ante_first' }), [0, 'bb_ante_first', 200]],
  ['none now, every player pays', fgs(none, { from: 'regular', ante: 0.25 }), [0, 'regular', 25]],
  ['none at all', fgs(none, { ante: 0 }), [0, undefined, 0]],
  ['no new small blind', fgs({}, { sb: null }), 'equity.next_level.small_blind'], ['no new big blind', fgs({}, { bb: null }), 'equity.next_level.big_blind'],
  ['this hand\'s ante without a size', fgs({ ante: null }), 'ante'], ['this hand without a small blind', fgs({ sb: null }), 'small_blind'],
]) eq(`the raised ante: ${name}`, await sent(f), want);
// And back from a question into the form.
for (const f of [fgs({}), fgs({}, { ante: 0 }), fgs(none, { from: 'bb_ante_first' }), fgs(none, { from: 'regular', ante: 0.25 })]) {
  eq('the raised ante, opened again', await sent(await formFromArgs('tournament', await T.argsOf(f), 'x')), await sent(f));
}
const old = await T.argsOf(fgs({}));
delete old.equity.next_level.ante;
eq('a level that does not say its ante, opened', await sent(await formFromArgs('tournament', old, 'x')), 'equity.next_level.ante');
// A dead small blind is dead in this hand only.
eq('dead small blind, FGS', [await sent(fgs({ sb: '', skipSb: true })), (await T.argsOf(fgs({ skipSb: true }))).small_blind, sbFieldState({ skipSb: true }, true).disabled], ['small_blind', 50, false]);
eq('dead small blind, ICM', [await sent({ ...fgs({ sb: '', skipSb: true }), model: 'icm' }), sbFieldState({ skipSb: true, sb: '' }).disabled], ['small_blind', false]);
// A form kept from before the size was asked: its 0 is nobody's word, a size is.
const kept = (nl) => T.keptForm({ ...fgs({}), nextLevel: nl }).nextLevel;
eq('a kept form', [kept({ on: false, at: 2, sb: 1, bb: 2, ante: 0 }).ante, kept({ on: true, at: 2, sb: 1, bb: 2, ante: 0.5 }).ante, kept({ on: true, at: 2, sb: 1, bb: 2, ante: 0, from: '' }).ante, T.keptForm({ players: 3 })], ['', 0.5, 0, { players: 3 }]);
{
  const box = { 'theta.preflop.tForm': JSON.stringify({ ...fgs({}), nextLevel: { on: false, at: 1, sb: 1, bb: 2, ante: 0 } }), 'theta.preflop.bbBlindFirst': 'true' };
  Object.assign(globalThis.localStorage, { getItem: (k) => box[k] ?? null, setItem: (k, v) => { box[k] = v; } });
  Object.assign(globalThis, { sessionStorage: { getItem: () => null, setItem() {} } });
  const { createSpotForm } = await import(pathToFileURL(path.join(jsDir, 'spotform.js')).href);
  const { tForm } = createSpotForm();
  eq('a form in the browser', [tForm.stacks, tForm.nextLevel.ante], [[8, 14, 11], '']);
  tForm.nextLevel.on = true;
  eq('and asked for', await sent(tForm), 'equity.next_level.ante');
}
// This hand's: a size for the table is none per player.
const m = fgs({});
T.changeAnteMode(m, 'bb');
eq('the same payer keeps the size', m.ante, 1);
T.changeAnteMode(m, 'all');
eq('every player: asked again, the raised one too', [m.anteMode, m.ante, m.nextLevel.ante, await sent(m)], ['all', '', '', 'ante']);
// What nash arguments do not say of their ante is asked, in both tournament forms.
for (const [name, change] of [['no ante', { ante: undefined, ante_type: undefined }], ['no kind', { ante_type: undefined }]]) {
  const given = { ...await T.argsOf({ ...fgs({}), model: 'icm' }), ...change };
  eq(`opened, ${name}`, [await (async () => { try { await T.argsOf(await formFromArgs('tournament', given, 'x')); return 'sent'; } catch (e) { return e.arg; } })(),
    await (async () => { const Q = await import(pathToFileURL(path.join(jsDir, 'tourney.js')).href); try { await Q.requestOf(Q.formFromSpotFile(given)); return 'sent'; } catch (e) { return e.arg; } })()], ['ante', 'ante']);
}
// A new form says nothing of an ante, nor does a preset: the one chosen stays.
const fresh = { ...T.defaultForm(), model: 'fgs', nextLevel: { on: true, at: 1, sb: 1, bb: 2, ante: 2, from: '' } };
eq('a new form', [await sent(fresh), await quick0()], ['ante', 'ante']);
T.changeAnteMode(fresh, 'none');
eq('None from the start: nobody is taken for the raised ante', [fresh.nextLevel.from, await sent(fresh)], ['', 'equity.next_level.ante']);
const preset = (x) => { const p = T.applyPreset({ ...T.defaultForm(), ...x }, 'bubble'); return [p.players, p.anteMode, p.ante]; };
eq('a preset', [preset({}), preset({ anteMode: 'all', ante: 0.125 })], [[8, '', ''], [8, 'all', 0.125]]);
async function quick0() { const Q = await import(pathToFileURL(path.join(jsDir, 'tourney.js')).href); try { await Q.requestOf({ ...Q.defaultQuick(), payouts: [50, 30, 20], left: 8 }); return 'sent'; } catch (e) { return e.arg; } }
// Another payer: a size for the table is none per player.
const p = fgs({});
T.changeAnte(p, () => { p.anteMode = 'none'; });
eq('None now: who posted it posts the new one', [p.nextLevel.from, p.nextLevel.ante], ['bb_blind_first', 2]);
T.changeAnte(p, () => { p.nextLevel.from = 'bb_ante_first'; });
eq('the other order keeps the size', p.nextLevel.ante, 2);
T.changeAnte(p, () => { p.nextLevel.from = 'regular'; });
eq('per player it is asked again', p.nextLevel.ante, '');
p.nextLevel.ante = 0.25;
T.changeAnte(p, () => { p.nextLevel.from = ''; });
eq('nobody chosen', [p.nextLevel.from, p.nextLevel.ante], ['', '']);
T.changeAnte(p, () => { p.anteMode = 'all'; });
T.changeAnte(p, () => { p.anteMode = 'none'; });
eq('None after every player', p.nextLevel.from, 'regular');
// No ante is one click and no question; a cash game says it by itself.
{
  const C = await import(pathToFileURL(path.join(jsDir, 'cash.js')).href);
  const none = { ...T.defaultForm(), players: 3, stacks: [8, 14, 11], left: 3, payouts: '50, 30, 20' };
  T.changeAnteMode(none, 'none');
  const sentNone = await T.argsOf(none);
  const cash = await C.argsOf({ ...C.defaultCashForm(), players: 3, stacks: [100, 140, 110] }, await T.capSettings());
  eq('no ante', [[sentNone.ante, sentNone.ante_type], [cash.ante, cash.ante_type]], [[0, undefined], [0, undefined]]);
  eq('no ante, opened again', (await T.argsOf(await formFromArgs('tournament', sentNone, 'x'))).ante, 0);
}
// The quick form too.
const Q = await import(pathToFileURL(path.join(jsDir, 'tourney.js')).href);
const quick = async (x) => { try { const a = await Q.requestOf({ ...Q.defaultQuick(), anteKind: 'bb', ante: 2000, players: 3, stacks: [16000, 28000, 22000], left: 3, payouts: [50, 30, 20], ...x }); return [a.small_blind, a.ante]; } catch (e) { return e.arg; } };
eq('quick form', [await quick({}), await quick({ ante: null }), await quick({ ante: null, anteKind: 'none' }), await quick({ ante: 0 }), await quick({ sb: null })], [[1000, 2000], 'ante', [1000, 0], [1000, 0], 'small_blind']);
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
