// Writes the tables, figure data and numbers of heavier_average.tex from the raw results. Run in this folder: node tables.mjs
import fs from 'node:fs'
const D = '../../gpu_cloud_averaging_boards/raw/', FIRST = '../../gpu_cloud_averaging_weight/raw/'
const read = (dir, f) => {
  const r = fs.readFileSync(dir + f, 'utf8').trim().split('\n').slice(1).map((l) => l.split('\t'))
  const o = { kind: f.split('_')[0], board: f.split('_')[1], half: f.includes('_c1') }
  r.forEach((x, i) => { const g = i + 2; if (x[1] !== ['dcfr', 'dcfr-g3', 'dcfr-g4'][i]) throw Error(f); o['a' + g] = +x[2]; o['b' + g] = +x[4]; o['s' + g] = +x[5] })
  return o
}
const all = fs.readdirSync(D).filter((f) => f.endsWith('.tsv')).map((f) => read(D, f))
if (all.length !== 108) throw Error('108 runs expected')
const med = (a) => { a = [...a].sort((x, y) => x - y); const n = a.length; return n % 2 ? a[n >> 1] : (a[n / 2 - 1] + a[n / 2]) / 2 }
const pct = (x) => Math.round(100 * x + 1e-9)
const sav = (v, t, g) => v.map((o) => 1 - o[t + g] / o[t + 2])
const cell = (v, t, g) => { const s = sav(v, t, g); return `${pct(med(s))} (${pct(Math.min(...s))}--${pct(Math.max(...s))})` }
const G = [['Flop, 3.5 pots behind', 'flop', false], ['Flop, 3.5 pots behind', 'flop', true], ['Flop, 1 pot behind', 'short', false], ['Turn, 2 pots behind', 'turn', false], ['Turn, 2 pots behind', 'turn', true], ['River, 2 pots behind', 'river', false], ['River, 2 pots behind', 'river', true]]
const pick = (k, h) => all.filter((o) => o.kind === k && o.half === h)
let s = ''
for (const [n, k, h] of G) { const v = pick(k, h); s += `${n} & ${h ? '16' : '32'}-bit & ${v.length} & ${cell(v, 'a', 3)} & ${cell(v, 'a', 4)} & ${cell(v, 'b', 3)} & ${cell(v, 'b', 4)}\\\\\n` }
s += `\\midrule\nAll & & ${all.length} & ${cell(all, 'a', 3)} & ${cell(all, 'a', 4)} & ${cell(all, 'b', 3)} & ${cell(all, 'b', 4)}\\\\`
fs.writeFileSync('gen_summary.tex', s)

const suit = { s: '\\spd', c: '\\cl', h: '\\he', d: '\\di' }
const cards = (b) => b.match(/../g).map((c) => (c[0]) + suit[c[1]] + '{}').join('')
const type = (b) => { const r = b.match(/../g).slice(0, 3), n = new Set(r.map((c) => c[0])).size, m = new Set(r.map((c) => c[1])).size; return n < 3 ? 'Paired or three of a kind' : m === 1 ? 'Monotone' : m === 2 ? 'Two-tone' : 'Rainbow' }
let y = ''
for (const t of ['Rainbow', 'Two-tone', 'Monotone', 'Paired or three of a kind']) {
  const f = pick('flop', false).filter((o) => type(o.board) === t), h = pick('short', false).filter((o) => type(o.board) === t)
  y += `${t} & ${f.length} & ${cell(f, 'b', 3)} & ${cell(f, 'b', 4)} & ${cell(h, 'b', 3)} & ${cell(h, 'b', 4)}\\\\\n`
}
fs.writeFileSync('gen_types.tex', y.trimEnd())

const rank = (b) => b.match(/../g).map((c) => 'AKQJT98765432'.indexOf(c[0]).toString(16)).join('')
const order = (v) => [...v].sort((x, z) => (rank(x.board) < rank(z.board) ? -1 : 1))
fs.writeFileSync('gen_flops.tex', order(pick('flop', false)).map((o) => { const h = pick('short', false).find((q) => q.board === o.board); return `${cards(o.board)} & ${o.b2} & ${o.b3} & ${o.b4} & ${h.b2} & ${h.b3} & ${h.b4}\\\\` }).join('\n'))
fs.writeFileSync('gen_later.tex', ['turn', 'river'].map((k) => order(pick(k, false)).map((o) => { const h = pick(k, true).find((q) => q.board === o.board); return `${cards(o.board)} & ${o.b2} & ${o.b3} & ${o.b4} & ${h.b2} & ${h.b3} & ${h.b4}\\\\` }).join('\n')).join('\n\\midrule\n'))

const plot = (k, style, n) => `\\addplot[only marks,${style}] coordinates {${all.filter((o) => k.includes(o.kind)).map((o) => `(${o.b2},${o.b4})`).join(' ')}};\\addlegendentry{${n}}`
fs.writeFileSync('gen_scatter.tex', [plot(['flop', 'short'], 'mark=*,mark size=1.4pt,orange!85!black', 'Flops'), plot(['turn'], 'mark=square*,mark size=1.4pt,blue!60!black', 'Turns'), plot(['river'], 'mark=triangle*,mark size=1.8pt,green!45!black', 'Rivers')].join('\n'))

const f32 = (k) => pick(k, false), tr = (v, g) => med(v.map((o) => o['s' + g] / o['s2']))
const per = (v, g) => med(v.map((o) => o['s' + g] / o['b' + g] / (o.s2 / o.b2)))
const m = {
  Runs: all.length, SavFourA: pct(med(sav(all, 'a', 4))), SavFourB: pct(med(sav(all, 'b', 4))), SavThreeA: pct(med(sav(all, 'a', 3))), SavThreeB: pct(med(sav(all, 'b', 3))),
  WorseFour: all.filter((o) => o.a4 > o.a2 || o.b4 > o.b2).length, WorseThree: all.filter((o) => o.a3 > o.a2 || o.b3 > o.b2).length,
  EqualFourB: all.filter((o) => o.b4 === o.b2).length, EqualFourA: all.filter((o) => o.a4 === o.a2).length, FourOverThree: all.filter((o) => o.b4 > o.b3).length, FourUnderThree: all.filter((o) => o.b4 < o.b3).length, FourTiesThree: all.filter((o) => o.b4 === o.b3).length,
  FlopFourB: pct(med(sav(f32('flop'), 'b', 4))), ShortFourB: pct(med(sav(f32('short'), 'b', 4))), TurnFourB: pct(med(sav(f32('turn'), 'b', 4))), RiverFourB: pct(med(sav(f32('river'), 'b', 4))),
  TimeFlop: pct(1 - tr(f32('flop'), 4)), TimeShort: pct(1 - tr(f32('short'), 4)), TimeTurn: pct(1 - tr(f32('turn'), 4)), TimeRiver: pct(tr(f32('river'), 4) - 1),
  PerMin: pct(Math.min(...G.map(([, k, h]) => per(pick(k, h), 4))) - 1), PerMax: pct(Math.max(...G.map(([, k, h]) => per(pick(k, h), 4))) - 1),
}
const two = [read(FIRST, 'flop_srp20_c0.tsv'), read(FIRST, 'flop_srp20_c1.tsv')]
m.TwoSlow = pct(two[0].s4 / two[0].s2 - 1); m.TwoFast = pct(1 - two[1].s4 / two[1].s2)
m.TwoA = pct(1 - two[0].b4 / two[0].b2); m.TwoB = pct(1 - two[1].b4 / two[1].b2)
m.TwoLooseA = pct(1 - two[0].a4 / two[0].a2); m.TwoLooseB = pct(1 - two[1].a4 / two[1].a2)
const tex = Object.entries(m).map(([k, v]) => `\\newcommand{\\${k}}{${v}}`).join('\n')
fs.writeFileSync('gen_macros.tex', tex + '\n'); console.log(tex)
