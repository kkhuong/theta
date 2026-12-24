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
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };
const form = (x) => ({ ...structuredClone(P.DEFAULT_FORM), ...x });

// Typed ranges: nothing sent, so the server solves without and says why; off is sent as off.
eq('unknown folds', P.bunchingArg(form({})), undefined);
eq('off', P.bunchingArg(form({ bunching: 'none' })), 'none');

// The folds of a preflop line: only the seats that folded, on by default with the marginal method.
const folds = P.lineFolds([{ seat: 'CO', range: '72o' }, { seat: 'BTN', range: null }, { seat: 'SB', range: '83o' }, { seat: 'BB', range: null }], 'BTN raise, BB call');
eq('line folds', folds.folded.map((x) => x.seat), ['CO', 'SB']);
eq('nobody folded', P.lineFolds([{ seat: 'SB', range: null }, { seat: 'BB', range: null }], ''), 'nobody folded');
eq('nobody folded: sent', P.bunchingArg(form({ folded: P.NOBODY, bunching: 'separable' })), 'nobody folded');
const spot = P.spotForm(null, P.flopSpotFields({ args: { big_blind: 100, equity: { model: 'chip_ev' } }, pot: 550, behind: [1800, 1800], oop: 'AA', ip: 'KK', oopSeat: 'BB', ipSeat: 'BTN', folded: folds }).fields);
eq('line: source', P.foldsFrom(spot), 'line');
eq('line: sent', P.bunchingArg(spot), { ...folds, method: 'marginal', by_default: true });
eq('line: separable', P.bunchingArg({ ...spot, bunching: 'separable' }), { ...folds, method: 'separable' });
eq('line: off', P.bunchingArg({ ...spot, bunching: 'none' }), 'none');
eq('a new typed spot forgets the folds', P.bunchingArg(P.spotForm(spot, { board: 'Kh7d2c' })), undefined);

// A position changed: a seat that folded on the line cannot be in the pot, so the line's folds go; the charts follow.
const moved = (x) => { const f = structuredClone({ ...spot, ...x }); P.movePositions(f); return [f.folded, f.lineFolded]; };
eq('moved: a folded seat in the pot', moved({ ipPos: 'CO' }), [null, null]);
eq('moved: the two swapped', moved({ oopPos: 'BTN', ipPos: 'BB' }), [folds, folds]);
eq('moved: charts chosen, the line gone', moved({ ipPos: 'CO', folded: { default: '8max', in_pot: ['BTN', 'BB'], depth_bb: 20 } }), [{ default: '8max', in_pot: ['CO', 'BB'], depth_bb: 20 }, null]);
eq('moved: nobody had folded', moved({ ipPos: 'CO', folded: P.NOBODY, lineFolded: P.NOBODY }), [null, null]);

// The charts, by the two positions in the order they act.
const charts = P.chartFolds(form({ oopPos: 'BB', ipPos: 'BTN', pot: 5, stack: 17.5 }));
eq('charts', charts, { default: '8max', in_pot: ['BTN', 'BB'], depth_bb: 20 });
const three = P.chartFolds(form({ oopPos: 'CO', ipPos: 'BTN' }), 40, true);
eq('charts, 3-bet pot', three, { default: '8max', in_pot: ['CO', 'BTN'], depth_bb: 40, three_bettor: 'BTN' });
eq('charts, 3-bet pot: source', P.foldsFrom(form({ folded: three })), 'charts3');
eq('charts, 3-bet by the BB: nobody behind', P.chartFolds(form({ oopPos: 'BB', ipPos: 'BTN' }), 40, true), null);
const three2 = form({ oopPos: 'BB', ipPos: 'CO', folded: three }); P.movePositions(three2);
eq('charts, 3-bet pot moved to the BB', three2.folded, { default: '8max', in_pot: ['CO', 'BB'], depth_bb: 40 });
eq('charts: no U9', P.chartFolds(form({ oopPos: 'U9', ipPos: 'BTN' })), null);
eq('charts: one seat twice', P.chartFolds(form({ oopPos: 'BB', ipPos: 'BB' })), null);
eq('charts: source', P.foldsFrom(form({ folded: charts })), 'charts');

// A solve's setting comes back into the form as it was solved.
const back = (bunching) => {
  const s = { board: 'Kh7d2c', pot: 550, stack: 1800, oop_range: 'AA', ip_range: 'KK', bets: {}, cap: 2, bunching };
  return P.bunchingArg(P.spotForm(null, P.solveSpotFields(s, 100).fields));
};
eq('back: marginal', back({ ...folds, method: 'marginal' }), { ...folds, method: 'marginal', by_default: true });
eq('back: separable', back({ ...folds, method: 'separable' }), { ...folds, method: 'separable' });
eq('back: off', back('none'), 'none');
eq('back: nobody folded', back('nobody folded'), 'nobody folded');
eq('back: absent', back(undefined), undefined);

// The badge names what the solve used.
eq('badge: none', P.bunchingLabel({ run: { bunching: { method: 'none', reason: 'HRC mode' } } }), { label: 'No bunching', tip: 'Folded cards random: HRC mode' });
eq('badge: marginal', P.bunchingLabel({ run: { bunching: { method: 'marginal', folded: ['CO', 'SB'], line: 'F-F' } } }), { label: 'Bunching', tip: 'Folded CO SB\nF-F' });
eq('badge: separable', P.bunchingLabel({ run: { bunching: { method: 'separable', folded: ['SB'] } } }).label, 'Bunching, separable');

if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
