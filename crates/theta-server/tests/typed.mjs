// Run by tests/typed.rs: every way a person types an amount, a list of them, a lobby's payouts or blinds (web/app/js/typed.js). Exits 1 and prints the failures.
//
//   node tests/typed.mjs WEB_APP_JS_DIR
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

const T = await import(pathToFileURL(path.join(process.argv[2], 'typed.js')).href);
const bad = [];
const eq = (name, got, want) => { if (!isDeepStrictEqual(got, want)) bad.push(`${name}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`); };

// ---------- one amount: a number, null for an empty field, or what the refusal has to say ----------
const AMOUNTS = [
  ['', null], ['  ', null], ['0', 0], ['12', 12], ['12.5', 12.5], ['12.500', 12.5], ['1.000', 1], ['1.125', 1.125], ['16.667', 16.667], ['33.333', 33.333], ['250.000', 250], ['.5', 0.5], ['5.', 5], ['-3', -3], ['−3', -3],
  ['1,000', 1000], ['12,500', 12500], ['99999999999999999999', 'is too large'], ['1,234,567', 1234567], ['1,000.50', 1000.5], ['12,500.125', 12500.125], ['0.125', 0.125], ['33.3333', 33.3333],
  ['$1,000', 1000], ['$ 12.50', 12.5], ['12.50 €', 12.5], ['2.5K', 2500], ['1.500k', 1500], ['4M', 4e6], ['1,000K', 1e6],
  ['12,5', 'Use a point for decimals: 12.5.'], ['5,5', 'Use a point for decimals: 5.5.'], [',5', 'decimals: 0.5.'], ['0,125', 'decimals: 0.125.'], ['1,25', 'decimals: 1.25.'], ['2,5k', 'decimals: 2.5k.'], ['-1,5', 'decimals: -1.5.'], ['-1.234.567K', 'Write -1,234,567K.'],
  ['1.000,50', 'decimals: 1,000.50.'], ['1.234,567', 'decimals: 1,234.567.'], ['1.234.567', 'Write 1,234,567.'], ['1 000', 'Write 1,000.'], ['1 000 000', 'Write 1,000,000.'], ["1'000", 'Write 1,000.'],
  ['abc', '"abc" is not a number'], ['12bb', '"12bb" is not'], ['1,23,456', 'is not a number'], ['1.2.3', 'is not a number'], ['12 5', 'is not a number'], ['1,000,50', 'is not a number'], ['-', 'is not'], ['1e3', 'is not'], ['50%', 'is not'], ['?', 'is not'],
];
for (const [text, want] of AMOUNTS) {
  const r = T.readAmount(text);
  if (typeof want === 'string') { if (!r.why?.includes(want)) bad.push(`amount "${text}": ${JSON.stringify(r)}, want a refusal with "${want}"`); eq(`amountIn "${text}"`, T.amountIn(text), NaN); } else eq(`amount "${text}"`, r, { value: want });
}
// The table the command line and the operations are held to as well (theta-runtime's number_text.rs). `write`: the number meant, null where nobody can tell; `read`: the app reads it.
for (const { text, read, write } of JSON.parse(fs.readFileSync(new URL('data/numbers.json', import.meta.url), 'utf8'))) {
  const r = T.readAmount(text);
  eq(`"${text}" is read`, r.why === undefined && r.value !== null, read);
  if (read) eq(`"${text}"`, r.value, Number(write));
  else if (write) eq(`"${text}" is told how to write it`, r.why, `Use a point for decimals: ${write}.`);
}
// What the app writes into a field is read back as it is.
for (const x of [0, 0.125, 1.125, 12.5, 33.333, 999.999, 1000.125, 33.333333, 250, 1e6, 0.000001 * 7, -1.125]) eq(`written ${x}`, T.amountIn(T.plain(x)), x);
eq('no number in a field', [NaN, undefined, null, Infinity].map(T.plain), ['', '', '', '']);
eq('a list written', T.numbersIn(T.listText([33.333, 20, 1.5, 1.125, 1000, 12500])), [33.333, 20, 1.5, 1.125, 1000, 12500]);
eq('no number in a list keeps its place', [T.listText([10, NaN, 5]), T.numbersIn(T.listText([10, NaN, 5]))], ['10, ?, 5', [10, NaN, 5]]);

// ---------- bet sizes, other tables ----------
eq('sizes', T.sizesIn('33, 75% b50 B125 2.5'), [33, 75, 50, 125, 2.5]);
eq('a comma separates sizes, always', T.sizesIn('25, 33,125'), [25, 33, 125]);
eq('a space before %', T.sizesIn('33 %, 75 % 120'), [33, 75, 120]);
eq('no sizes', T.sizesIn('a bb 5x b'), [NaN, NaN, NaN, NaN]);
eq('a player who is out is left out', T.othersIn('12, 0, 20'), [12, 20]);
const fix = (t) => { try { T.listIn(t, 'Stacks'); return 'taken'; } catch (e) { return e.fix || ''; } };
eq('a reason that says how to write it stands alone', [fix('12,5x'), fix('1.000,50'), fix('500,300,200')].map(Boolean), [true, false, false]);
eq('to the millionth', [T.exact(0.1 + 0.2), T.exact('33.33333333')], [0.3, 33.333333]);

// ---------- a board: Kh7d2c or Kh 7d 2c, never with commas ----------
const Board = await import(pathToFileURL(path.join(process.argv[2], 'boardtext.js')).href);
const KHI = ['Kh', '7d', '2c'];
for (const t of ['Kh7d2c', 'Kh 7d 2c', ' KH7D2C ', 'kh7d2c']) { eq(`board "${t}"`, Board.boardCards(t), KHI); eq(`typed board "${t}"`, Board.typedBoard(t), { cards: KHI }); }
for (const t of ['Kh,7d,2c', 'Kh, 7d, 2c', 'Kh;7d;2c', 'Kh-7d-2c', 'Kh7d2', 'Kh7d2x', 'board']) { eq(`no board "${t}"`, Board.boardCards(t), []); eq(`typed "${t}" is refused`, typeof Board.typedBoard(t).error, 'string'); }
for (const t of ['Kh,7d,2c', 'Kh;7d;2c', 'Kh7d2x', 'board']) eq(`what "${t}" is told`, Board.typedBoard(t), { error: 'Write the board like Kh7d2c.' });
eq('a board on its way', ['', 'Kh', 'Kh7d'].map((t) => Board.typedBoard(t).cards?.length), [0, 1, 2]);
eq('a card twice', [Board.typedBoard('KhKh').error, Board.typedBoard('Kh7dKh').error], ['A card appears twice.', 'A card appears twice.']);
eq('the shorthand', [Board.typedBoard('K72r').cards, Board.typedBoard('J84dcs').cards], [['Ks', '7h', '2d'], ['Jd', '8c', '4s']]);

// ---------- lists ----------
const LISTS = [
  ['', []], ['50, 30, 20', [50, 30, 20]], ['50,30,20', [50, 30, 20]], ['50 30 20', [50, 30, 20]], ['50\n30\n20\n', [50, 30, 20]], ['50; 30; 20', [50, 30, 20]], ['50, 30 20', [50, 30, 20]], ['50%, 30%, 20%', [50, 30, 20]], ['50%,30%,20%', [50, 30, 20]], ['50, 30, ', [50, 30]],
  ['$1,000 $500 $250', [1000, 500, 250], '1,000 · 500 · 250'], ['$ 1,000 $ 500', [1000, 500], '1,000 · 500'], ['1,000, 500, 250', [1000, 500, 250], '1,000 · 500 · 250'], ['1,500, 800, 400', [1500, 800, 400], '1,500 · 800 · 400'], ['20, 15,100', [20, 15100], '20 · 15,100'],
  ['1,000', [1000]], ['10,000', [10000]], ['1,000,000', [1e6]], ['1,000,000, 500,000', [1e6, 5e5], '1,000,000 · 500,000'], ['1,250,000, 800,000', [1250000, 800000], '1,250,000 · 800,000'], ['1,000.50; 500.25', [1000.5, 500.25], '1,000.5 · 500.25'],
  ['12.5, 10.5', [12.5, 10.5]], ['12.5,10.5', [12.5, 10.5]], ['1.125, 16.667, 33.333', [1.125, 16.667, 33.333]], ['12,45', [12, 45], '12 · 45'], ['12,5, 20', [12, 5, 20], '12 · 5 · 20'], ['1000,500', [1000, 500]], ['2.5K, 1K', [2500, 1000]],
  ['500,300,200', '"500,300,200" can be read in two ways'], ['500,300,200, 100', 'can be read in two ways'], ['1,000,500,250', 'can be read in two ways'], ['1,500', 'or write 1500'], ['12,45,100', 'two ways'], ['50, 300,200,100', 'two ways'], ['1,234,567; 800000', 'two ways'],
  ['1,000 000', '"000" is not a number'], ['50, x, 20', '"x" is not a number'], ['1 000', '"000" is not a number'], ['1st 50', '"1st"'], ['1.000,50; 500', 'decimals: 1,000.50'],
];
for (const [text, want, shown] of LISTS) {
  const r = T.readList(text);
  if (typeof want === 'string') { if (!r.why?.includes(want) || !r.values.some(Number.isNaN)) bad.push(`list ${JSON.stringify(text)}: ${JSON.stringify(r)}, want a refusal with "${want}"`); } else eq(`list ${JSON.stringify(text)}`, r, { values: want, ...(shown ? { shown } : {}) });
}
for (const [text, want] of [['33,125', [33, 125]], ['33, 75 125', [33, 75, 125]], ['50%,100%', [50, 100]], ['33;x', [33, NaN]], ['', []]]) eq(`sizes "${text}"`, T.sizesIn(text), want);
eq('parts of sizes', T.sizeParts('2.5bb, 3x all-in'), ['2.5bb', '3x', 'all-in']);
const refusal = (run) => { try { return run(); } catch (e) { return `${e.field}: ${e.message}`; } };
const says = (name, got, want) => { if (!String(got).includes(want)) bad.push(`${name}: got ${JSON.stringify(got)}, want "${want}" in it`); };
eq('prizes', T.prizesIn('$1,000 $500 $500'), [1000, 500, 500]);
says('prizes that rise', refusal(() => T.prizesIn('20, 30, 50')), 'equity.payouts: Payouts: place 2 pays 30, more than the 20 above it.');
says('a list names what it is about', refusal(() => T.listIn('10, y', 'Other tables', { field: 'equity.other_stacks' })), 'equity.other_stacks: Other tables: "y" is not a number.');
says('a stack of 0', refusal(() => T.listIn('10, 0', 'Other tables', { above: true })), '0 is not above 0');

// ---------- a lobby's payouts ----------
const L = (...rows) => rows.map(([first, last, prize, percent = false]) => ({ first, last, prize, percent }));
const LOBBIES = [
  ['1  $1,234,567\n2  $800,000\n3-4  $500,000', L([1, 1, 1234567], [2, 2, 8e5], [3, 4, 5e5])], ['Place\tPrize\n1\t$10,000\n2\t$6,000\n3\t$4,000', L([1, 1, 1e4], [2, 2, 6000], [3, 3, 4000])], ['1,1234567\n2,765432.10\n', L([1, 1, 1234567], [2, 2, 765432.1])],
  ['1st Place: $12,500.00\n2nd Place: $7,250.50\n3rd - 4th: $1,000', L([1, 1, 12500], [2, 2, 7250.5], [3, 4, 1000])], ['#1 | 1,282.00 USDT\n#2 | 921.28 USDT\n#3 to 4 | 662.03 USDT', L([1, 1, 1282], [2, 2, 921.28], [3, 4, 662.03])], ['1 CHF 600,000', L([1, 1, 6e5])],
  ['10-12  $40,000\n1  $100,000\n2 - 9  $50,000', L([10, 12, 4e4], [1, 1, 1e5], [2, 9, 5e4])], ['1 – 2\t£1,000.50\n3—3 £500', L([1, 2, 1000.5], [3, 3, 500])], ['1) 5000 (50%)\n2) 3000', L([1, 1, 5000], [2, 2, 3000])], ['1. 5000\n2. 3000', L([1, 1, 5000], [2, 2, 3000])],
  ['1\t1.125\n2\t0.567', L([1, 1, 1.125], [2, 2, 0.567])], ['1 50%\n2 30 %', L([1, 1, 50, true], [2, 2, 30, true])], ['1  $1.5M\n2  $800K', L([1, 1, 1.5e6], [2, 2, 8e5])], ['Entries 1,234\n1,234\n1 $100', L([1, 1, 100])], ['4th-6th\t$900', L([4, 6, 900])],
  ['1  €12.500,00', 'place 1: Use a point for decimals: 12,500.00.'], ['1. 1 234 567 ₽', 'place 1: Write 1,234,567.'], ["1 CHF 1'234'000", 'Write 1,234,000.'], ['1 12,50', 'decimals: 12.50.'], ['Prize pool $1,000\nno places here', 'No payouts are read'], ['', 'No payouts are read'],
];
for (const [text, want] of LOBBIES) { const got = refusal(() => T.readLobby(text)); if (typeof want === 'string') says(`lobby ${JSON.stringify(text)}`, got, want); else eq(`lobby ${JSON.stringify(text)}`, got, want); }

// ---------- blinds ----------
const B = (sb, bb, ante, payer) => ({ sb, bb, ante, payer });
const BLINDS = [
  ['100/200', B(100, 200, 0, 'none')], ['100/200(200)', B(100, 200, 200, 'bb')], ['100(25)/200(25)', B(100, 200, 25, 'all')], ['100/200(0)', B(100, 200, 0, 'none')], ['100/200/0', B(100, 200, 0, 'none')],
  ['1000/2000/2000', B(1000, 2000, 2000, 'bb')], ['250/500/500', B(250, 500, 500, 'bb')], ['1,000/2,000/2,000', B(1000, 2000, 2000, 'bb')], ['1,000-2,000-2,000', B(1000, 2000, 2000, 'bb')], ['100-200', B(100, 200, 0, 'none')],
  ['1k/2k/2k', B(1000, 2000, 2000, 'bb')], ['2M/4M(4M)', B(2e6, 4e6, 4e6, 'bb')], ['1000 / 2000 ante 2000', B(1000, 2000, 2000, 'bb')], ['1000/2000 BBA', B(1000, 2000, 2000, 'bb')], ['1000/2000 BB ante 1000', B(1000, 2000, 1000, 'bb')], ['1000/2000/2000 BB ante', B(1000, 2000, 2000, 'bb')],
  ['0.5(0.125)/1(0.125)', B(0.5, 1, 0.125, 'all')], ['$1/$3', B(1, 3, 0, 'none')], ['0/100', B(0, 100, 0, 'none')],
  ['100/200/100', 'Who posts the ante of 100 is not said. Write 100/200 BB ante 100 if the big blind posts it for the table, 100(100)/200(100) if every player does.'],
  ['100/200(100)', 'Who posts the ante of 100 is not said. Write 100/200 BB ante 100 if'], ['100/200 (25)', B(100, 200, 25, 'all')], ['100/200(25)', B(100, 200, 25, 'all')], ['100/200/25', B(100, 200, 25, 'all')], ['100/200, ante 25', B(100, 200, 25, 'all')], ['100/200 (ante 25)', B(100, 200, 25, 'all')], ['100/200 (BB ante 200)', B(100, 200, 200, 'bb')], ['1,000/2,000, BB ante 2,000', B(1000, 2000, 2000, 'bb')], ['100/200 (w/ ante 25)', B(100, 200, 25, 'all')],
  ['1,000/2,000 (300)', B(1000, 2000, 300, 'all')], ['100/200 BB ante 25', B(100, 200, 25, 'bb')], ['100/200 ante 25', B(100, 200, 25, 'all')], ['100/200 ante 150', 'Who posts'], ['0,5/1', 'decimals: 0.5'], ['100/200(?)', 'do not say the ante'], ['', 'missing'], ['100', 'not read as blinds'], ['100/', 'not read as blinds'], ['100/200/', 'not read as blinds'], ['100/200 ante', 'not read as blinds'], ['200/100', 'larger than the big blind'],
  ['1.000/2.000', B(1, 2, 0, 'none')], ['100(25)/200(50)', 'not the same size'], ['100/200(200)/25', 'not read as blinds'], ['100/0', 'above 0'], ['100/200/200/200', 'not read'],
];
for (const [text, want] of BLINDS) {

  const got = refusal(() => T.readBlinds(text));
  if (typeof want === 'string') says(`blinds "${text}"`, got, want); else eq(`blinds "${text}"`, got, want);
}

// The table the solver's side is held to as well (theta-play's blinds_in_the_compact_form).
for (const { text, ...b } of JSON.parse(fs.readFileSync(new URL('data/blinds.json', import.meta.url), 'utf8'))) {
  eq(`written ${text}`, T.blindsOf(b, T.withCommas), text);
  eq(`read ${text}`, T.readBlinds(text), b);
}
const sizes = (t, notation = T.POT_SIZES) => T.readSizes(t, notation);
for (const t of ['', '33,75', '33, 75%, a', '33;75', 'b50', '100 jam', '2.5']) eq(`sizes of the pot "${t}"`, sizes(t), {});
for (const [t, part] of [['abc', '"abc"'], ['33, 0', '"0"'], ['33 | a', '"|"'], ['2.5bb', '"2.5bb"'], ['-5', '"-5"']]) says(`no sizes of the pot "${t}"`, sizes(t).why, part);
eq('raises by level', sizes('33,55 | a', T.POT_RAISES), {});
eq('sizes of a raise', [sizes('3, 2.5bb, 3x, 75%, all-in', T.RAISE_SIZES), T.sizeAs('2.5BB', T.RAISE_SIZES)], [{}, { size: 2.5, unit: 'bb' }]);
eq('a comma that may be the decimal point is said', [sizes('2,5', T.RAISE_SIZES), sizes('33,5'), sizes('2,25'), sizes('2, 5')], [{ shown: '2 · 5' }, { shown: '33 · 5' }, { shown: '2 · 25' }, {}]);
eq('whyNoSizes', ['33, b66 a%', '33,75', '', '1,5', '33,0'].map((t) => !!T.whyNoSizes(t)), [true, false, false, false, true]);

if (bad.length) { console.log(bad.join('\n')); process.exit(1); }
console.log(`${AMOUNTS.length} amounts, ${LISTS.length} lists, ${LOBBIES.length} lobbies, ${BLINDS.length} blinds`);
