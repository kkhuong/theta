// Run by tests/spot_form.rs: the preflop spot form's Small blind field while "Dead small blind" is ticked
// (web/app/js/tourney.js sbFieldState, used by spotform.js). Exits 1 and prints the failures.
//
//   node tests/spot_form.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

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
eq('averaging used: automatic on a turn or a deep flop', averagingLabel({ cfr_variant: 'dcfr-g4' }), 't⁴');
eq('averaging used: chosen', averagingLabel({ cfr_variant: 'dcfr' }), 't²');
eq('averaging used: not named, or no averages', [averagingLabel({}), averagingLabel(null), averagingLabel({ cfr_variant: 'dcfr+' })], [null, null, null]);
if (bad.length) { console.error(bad.join('\n')); process.exit(1); }
console.log('ok');
