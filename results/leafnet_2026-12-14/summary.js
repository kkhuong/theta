// Key spots of a compare.js result (--out json): opens, SB first in, BB vs opens, SB vs opens; weighted mean gap.
// node summary.js compare.json [label]
const o = require(require('path').resolve(process.argv[2]));
const by = Object.fromEntries(o.rows.map(r => [r.line, r]));
const f = (line, code) => { const r = by[line]; const a = r && r.acts.find(a => a.code === code); return a ? [a.lib, a.pie] : [NaN, NaN]; };
const out = [];
const seats = ['UTG', 'UTG+1', 'LJ', 'HJ', 'CO', 'BTN'];
for (let i = 0; i < 5; i++) out.push([`${seats[i]} open`, f(Array(i).fill('F').join('-'), 'R2')]);
const btn = Array(5).fill('F').join('-');
out.push(['BTN jam / raise', [f(btn, 'J'), f(btn, 'R2')]]);
const sb = Array(6).fill('F').join('-');
out.push(['SB jam / raise / limp / fold', [f(sb, 'J'), f(sb, 'R2.8'), f(sb, 'C'), f(sb, 'F')]]);
for (let i = 0; i < 6; i++) {
  const line = [...Array(i).fill('F'), 'R2', ...Array(6 - i).fill('F')].join('-');
  out.push([`BB vs ${seats[i]} open: call`, f(line, 'C')]);
}
for (let i = 0; i < 6; i++) {
  const line = [...Array(i).fill('F'), 'R2', ...Array(5 - i).fill('F')].join('-');
  out.push([`SB vs ${seats[i]} open: call`, f(line, 'C')]);
}
out.push(['BB vs SB limp: raise / jam', [f(sb + '-C', 'R2.8'), f(sb + '-C', 'J')]]);
let num = 0, den = 0, n1 = 0, s1 = 0, max1 = 0;
for (const r of o.rows) {
  const d = r.acts.reduce((s, a) => s + Math.abs(a.lib - a.pie), 0) / r.acts.length;
  num += r.p * d; den += r.p;
  if (r.p >= 0.01) { n1++; s1 += d; max1 = Math.max(max1, ...r.acts.map(a => Math.abs(a.lib - a.pie))); }
}
const fmt = x => Array.isArray(x[0]) ? x.map(y => y[1].toFixed(1)).join(' / ') + '   (lib ' + x.map(y => (+y[0]).toFixed(1)).join(' / ') + ')' : `${x[1].toFixed(1)}   (lib ${x[0].toFixed(1)})`;
console.log(`# ${process.argv[3] || o.pie}`);
for (const [k, v] of out) console.log(k.padEnd(36), fmt(v));
console.log(`weighted mean gap ${(num / den).toFixed(2)}; spots >=1%: ${n1}, mean ${(s1 / n1).toFixed(2)}, max ${max1.toFixed(1)}`);
