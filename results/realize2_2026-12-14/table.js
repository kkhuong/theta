// Markdown table of the key spots for several compare.js outputs: node table.js label=file.json ...
const runs = process.argv.slice(2).map(a => { const [l, f] = a.split('='); return [l, require(require('path').resolve(f))]; });
const get = (o, line, code) => { const r = o.rows.find(r => r.line === line); const a = r && r.acts.find(a => a.code === code); return a ? [a.lib, a.pie] : [NaN, NaN]; };
const seats = ['UTG', 'UTG+1', 'LJ', 'HJ', 'CO', 'BTN'];
const rows = [];
for (let i = 0; i < 5; i++) rows.push([`${seats[i]} open`, [[Array(i).fill('F').join('-'), 'R2']]]);
const btn = Array(5).fill('F').join('-'), sb = Array(6).fill('F').join('-');
rows.push(['BTN first in: jam / raise', [[btn, 'J'], [btn, 'R2']]]);
rows.push(['SB first in: jam / raise / limp / fold', [[sb, 'J'], [sb, 'R2.8'], [sb, 'C'], [sb, 'F']]]);
for (let i = 0; i < 6; i++) rows.push([`BB vs ${seats[i]} open: call`, [[[...Array(i).fill('F'), 'R2', ...Array(6 - i).fill('F')].join('-'), 'C']]]);
for (const i of [0, 4, 5]) rows.push([`SB vs ${seats[i]} open: call`, [[[...Array(i).fill('F'), 'R2', ...Array(5 - i).fill('F')].join('-'), 'C']]]);
rows.push(['BB vs SB limp: raise / jam', [[sb + '-C', 'R2.8'], [sb + '-C', 'J']]]);
const gap = o => { let n = 0, d = 0; for (const r of o.rows) { n += r.p * r.acts.reduce((s, a) => s + Math.abs(a.lib - a.pie), 0) / r.acts.length; d += r.p; } return n / d; };
console.log(`| Spot | ${runs.map(r => r[0]).join(' | ')} | Octopi |`);
console.log(`|---|${runs.map(() => '---|').join('')}---|`);
for (const [name, cells] of rows) {
  const v = runs.map(([, o]) => cells.map(([l, c]) => get(o, l, c)[1].toFixed(1)).join(' / '));
  const lib = cells.map(([l, c]) => get(runs[0][1], l, c)[0].toFixed(1)).join(' / ');
  console.log(`| ${name} | ${v.join(' | ')} | ${lib} |`);
}
console.log(`| Weighted mean gap to Octopi (points per action) | ${runs.map(([, o]) => gap(o).toFixed(2)).join(' | ')} | |`);
