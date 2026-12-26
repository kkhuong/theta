// The rule for numbers in grid cells (web/app/js/gridnumber.js): run by tests/grid_numbers.rs with the js folder as argument.
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';
const G = await import(pathToFileURL(resolve(process.argv[2], 'gridnumber.js')));
const checks = [];
const eq = (name, got, want) => checks.push({ name, got, want, ok: JSON.stringify(got) === JSON.stringify(want) });
// A type of 6 px a character.
const width = (t) => [...t].length * 6;
const at = (x, chars, opts) => { const r = G.fitNumber(x, chars * 6, width, opts); return r.scale === 1 ? r.text : `${r.text}@${r.scale.toFixed(2)}`; };

eq('room: two decimals', at(1000.02, 7), '1000.02');
eq('one decimal less', at(1000.02, 6), '1000.0');
eq('1000.02 as 1000', at(1000.02, 5), '1000');
eq('1291.28 as 1291', at(1291.28, 4), '1291');
eq('1382.69 rounds', at(1382.69, 5), '1383');
eq('smaller type before thousands', at(12345.6, 4), '12346@0.80');
eq('thousands when nothing else fits', at(12345.6, 3.95), '12k');
eq('12345.6 as 12.3k', G.short(12345.6), ['12.3k', '12k']);
eq('6 digits', at(123456.7, 4.5), '123k');
eq('7 digits', at(1234567.89, 4), '1.2M');
eq('7 digits with room', at(1234567.89, 10), '1234567.89');
eq('negative keeps its minus', at(-1000.02, 5), '−1000');
eq('negative 7 digits', at(-1234567.89, 5), '−1.2M');
eq('a small number keeps a decimal or is left out', [at(0.43, 3), at(0.43, 2)], ['0.4', '']);
eq('no minus zero', at(-0.004, 6), '0.00');
eq('sign', at(1000.02, 5, { sign: true }), '+1000');
eq('999,960 is 1M', G.short(999960), ['1M', '1M']);
eq('nothing short below 1000', G.short(812), []);
eq('empty before wrong', at(-1234567, 2), '');
eq('no number', [at(null, 9), at(NaN, 9), at(Infinity, 9)], ['', '', '']);

// Whatever the number and the room: it fits, its value is the number rounded to what is shown, and it has the sign.
const value = (t) => { const m = /^([−+]?)([\d.]+)([kMBT]?)$/.exec(t); return m && (m[1] === '−' ? -1 : 1) * Number(m[2]) * { '': 1, k: 1e3, M: 1e6, B: 1e9, T: 1e12 }[m[3]]; };
const wrong = [];
let shown = 0;
for (let e = -2; e < 11; e += 0.13) for (const s of [1, -1]) for (let room = 6; room <= 90; room += 1) {
  const x = s * 10 ** e;
  const { text, scale } = G.fitNumber(x, room, width);
  if (!text) { if (room >= 36) wrong.push([x, room, 'empty']); continue; }
  shown++;
  const v = value(text);
  const step = /[kMBT]$/.test(text) ? Math.abs(v) * 0.5 : 0.5;
  if (v == null || Math.abs(v - x) > step + 1e-6 || width(text) * scale > room + 1e-9 || scale < G.SMALLEST) wrong.push([x, room, text, scale]);
}
eq('every size of number in every room', wrong.slice(0, 5), []);
eq('the sweep showed numbers', shown > 5000, true);
console.log(JSON.stringify({ checks }));
