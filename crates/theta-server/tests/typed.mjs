// Run by tests/typed.rs: every way a person types an amount, a list of them or blinds (web/app/js/typed.js). Exits 1 and prints the failures.
//
//   node tests/typed.mjs WEB_APP_JS_DIR
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const T = await import(pathToFileURL(path.join(process.argv[2], 'typed.js')).href);
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };

// ---------- one amount: a number, null for an empty field, or what the refusal has to say ----------
const AMOUNTS = [
  ['', null], ['  ', null], ['0', 0], ['12', 12], ['12.5', 12.5], ['12,5', 12.5], ['5,5', 5.5], ['.5', 0.5], [',5', 0.5], ['5.', 5], ['-3', -3], ['−3', -3],
  ['1,000', 1000], ['12,500', 12500], ['1,234,567', 1234567], ['1.234.567', 1234567], ['1,000.50', 1000.5], ['1.000,50', 1000.5], ['1.234,567', 1234.567],
  ['0.125', 0.125], ['0,125', 0.125], ['33.3333', 33.3333], ['1,25', 1.25], ['1 000', 1000], ['1 000 000', 1000000], ["1'000", 1000], ['1 000,50', 1000.5], ['1\u00a0000', 1000],
  ['$1,000', 1000], ['€ 12,50', 12.5], ['12,50 €', 12.5], ['2.5K', 2500], ['2,5k', 2500], ['4M', 4e6],
  ['1.000', 'can be 1,000 or 1.'], ['1.125', 'can be 1,125 or 1.125. Write 1125 or 1.1250.'], ['250.000', 'can be 250,000 or 250.'], ['1.500K', 'can be'],
  ['abc', '"abc" is not a number'], ['12bb', '"12bb" is not'], ['1,23,456', 'is not a number'], ['1.2.3', 'is not a number'], ['12 5', 'is not a number'], ['1,000,50', 'is not a number'], ['-', 'is not'], ['1e3', 'is not'], ['50%', 'is not'],
];
for (const [text, want] of AMOUNTS) {
  const r = T.readAmount(text);
  if (typeof want === 'string') { if (!r.why?.includes(want)) bad.push(`amount "${text}": ${JSON.stringify(r)}, want a refusal with "${want}"`); eq(`amountIn "${text}"`, T.amountIn(text), NaN); } else eq(`amount "${text}"`, r, { value: want });
}
// What the app writes into a field is read back as it is.
for (const x of [0, 0.125, 1.125, 12.5, 33.333, 999.999, 1000.125, 33.333333, 250, 1e6, 0.000001 * 7, -1.125]) eq(`written ${x}`, T.amountIn(T.plain(x)), x);
eq('a list written', T.numbersIn(T.listText([33.333, 20, 1.5, 1.125, 1000])), [33.333, 20, 1.5, 1.125, 1000]);

// ---------- lists ----------
const LISTS = [
  ['', []], ['50, 30, 20', [50, 30, 20]], ['50,30,20', [50, 30, 20]], ['50 30 20', [50, 30, 20]], ['50\n30\n20\n', [50, 30, 20]], ['50; 30; 20', [50, 30, 20]], ['50, 30 20', [50, 30, 20]], ['50%, 30%, 20%', [50, 30, 20]], ['50, 30, ', [50, 30]],
  ['$1,000 $500 $250', [1000, 500, 250]], ['$ 1,000 $ 500', [1000, 500]], ['1,000, 500, 250', [1000, 500, 250]], ['1,500, 800, 400', [1500, 800, 400]], ['1,000', [1000]], ['10,000', [10000]], ['1,000,000, 500,000', [1e6, 5e5]],
  ['1.000,50; 500,25', [1000.5, 500.25]], ['12,5; 10,5', [12.5, 10.5]], ['12,5\n10,5', [12.5, 10.5]], ['12.5, 10.5', [12.5, 10.5]], ['12.5,10.5', [12.5, 10.5]], ['1,234,567; 800000\n400,000', [1234567, 800000, 400000]], ['12,45,100', [12, 45, 100]], ['2.5K, 1K', [2500, 1000]],
  ['500,300,200', 'can be one number, 500,300,200, or 3'], ['1,500', 'can be one number, 1,500, or 2'], ['12,5', 'can be one number, 12.5, or 2'], ['12,5 10,5', 'can be one number'], ['1.500, 800', '"1.500" can be 1,500 or 1.5'],
  ['50, x, 20', '"x" is not a number'], ['1 000', '"000" is not a number'], ['1st 50', '"1st"'],
];
for (const [text, want] of LISTS) {
  const r = T.readList(text);
  if (typeof want === 'string') { if (!r.why?.includes(want) || !r.values.some(Number.isNaN)) bad.push(`list ${JSON.stringify(text)}: ${JSON.stringify(r)}, want a refusal with "${want}"`); } else eq(`list ${JSON.stringify(text)}`, r, { values: want });
}
const refusal = (run) => { try { return run(); } catch (e) { return `${e.field}: ${e.message}`; } };
const says = (name, got, want) => { if (!String(got).includes(want)) bad.push(`${name}: got ${JSON.stringify(got)}, want "${want}" in it`); };
eq('prizes', T.prizesIn('$1,000 $500 $500'), [1000, 500, 500]);
says('prizes that rise', refusal(() => T.prizesIn('20, 30, 50')), 'equity.payouts: Payouts: place 2 pays 30, more than the 20 above it.');
says('a list names what it is about', refusal(() => T.listIn('10, y', 'Other tables', { field: 'equity.other_stacks' })), 'equity.other_stacks: Other tables: "y" is not a number.');
says('a stack of 0', refusal(() => T.listIn('10, 0', 'Other tables', { above: true })), '0 is not above 0');

// ---------- blinds ----------
const B = (sb, bb, ante, payer) => ({ sb, bb, ante, payer });
const BLINDS = [
  ['100/200', B(100, 200, 0, 'none')], ['100/200(200)', B(100, 200, 200, 'bb')], ['100(25)/200(25)', B(100, 200, 25, 'all')], ['100/200(0)', B(100, 200, 0, 'none')], ['100/200/0', B(100, 200, 0, 'none')],
  ['1000/2000/2000', B(1000, 2000, 2000, 'bb')], ['250/500/500', B(250, 500, 500, 'bb')], ['1,000/2,000/2,000', B(1000, 2000, 2000, 'bb')], ['1,000-2,000-2,000', B(1000, 2000, 2000, 'bb')], ['100-200', B(100, 200, 0, 'none')],
  ['1k/2k/2k', B(1000, 2000, 2000, 'bb')], ['2M/4M(4M)', B(2e6, 4e6, 4e6, 'bb')], ['1000 / 2000 ante 2000', B(1000, 2000, 2000, 'bb')], ['1000/2000 BBA', B(1000, 2000, 2000, 'bb')], ['1000/2000 BB ante 1000', B(1000, 2000, 1000, 'bb')], ['1000/2000/2000 BB ante', B(1000, 2000, 2000, 'bb')],
  ['0.5/1(0.125)', B(0.5, 1, 0.125, 'bb')], ['0,5/1', B(0.5, 1, 0, 'none')], ['$1/$3', B(1, 3, 0, 'none')], ['0/100', B(0, 100, 0, 'none')],
  ['100/200/25', 'Who posts the ante of 25 is not said. Write 100/200(25) if the big blind posts it for the table, 100(25)/200(25) if every player does.'],
  ['100/200 ante 25', 'Who posts'], ['100/200(?)', 'do not say the ante'], ['', 'missing'], ['100', 'not read as blinds'], ['100/', 'not read as blinds'], ['100/200/', 'not read as blinds'], ['100/200 ante', 'not read as blinds'], ['200/100', 'larger than the big blind'],
  ['1.000/2.000', '"1.000" can be 1,000 or 1'], ['100(25)/200(50)', 'not the same size'], ['100/200(200)/25', 'not read as blinds'], ['100/0', 'above 0'], ['100/200/200/200', 'not read'],
];
for (const [text, want] of BLINDS) {

  const got = refusal(() => T.readBlinds(text));
  if (typeof want === 'string') says(`blinds "${text}"`, got, want); else eq(`blinds "${text}"`, got, want);
}

if (bad.length) { console.log(bad.join('\n')); process.exit(1); }
console.log(`${AMOUNTS.length} amounts, ${LISTS.length} lists, ${BLINDS.length} blinds`);
