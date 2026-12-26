// Writes the paper's tables and chart data from the pods' JSON: node tables.mjs (run in this folder).
import fs from 'fs'
const R = '../../'
const med = a => { const s = [...a].sort((x, y) => x - y), n = s.length; return n % 2 ? s[n >> 1] : (s[n / 2 - 1] + s[n / 2]) / 2 }
const read = d => fs.existsSync(d) ? fs.readdirSync(d).filter(f => f.endsWith('.json')).map(f => JSON.parse(fs.readFileSync(`${d}/${f}`))) : []
const loss = (j, game, s) => j.losses.find(l => l.game === game && l.strategy === s).loss_pct_pot
const ratio = (j, m) => med(j.solves[m].ms_per_iteration) / med(j.solves.none.ms_per_iteration)
const suit = { h: '\\he', d: '\\di', c: '\\cl', s: '\\spd' }
const board = b => b.match(/../g).map(c => c[0] + suit[c[1]]).join('\\,')
const kinds = { srp: 'BTN vs BB', '3bp': '3-bet pot', co: 'CO vs BB', u8: 'U8 vs BB', sb: 'SB vs BB', srp20: 'BTN vs BB, 20bb' }
const order = Object.keys(kinds)
const kind = j => j.spot.split('_')[0]
const f = (x, d = 3) => { const s = x.toFixed(d); return s.startsWith('-') ? `$-$${s.slice(1)}` : s }
const sortSpots = v => v.sort((a, b) => order.indexOf(kind(a)) - order.indexOf(kind(b)) || a.spot.localeCompare(b.spot))
const rows = v => v.map(j => [kinds[kind(j)], board(j.board), ...loss(j, 'separable', 'none').map(x => f(x)), ...loss(j, 'separable', 'marginal').map(x => f(x)),
  f(ratio(j, 'marginal'), 2), f(ratio(j, 'separable'), 2)].join(' & ') + ' \\\\').join('\n') + '\n'
const whole = j => m => { const T = s => s.iterate_s + s.check_s + s.prep_s; return T(j.solves[m]) / T(j.solves.none) }
const mean = a => a.reduce((x, y) => x + y, 0) / a.length
const stats = (v, p) => {
  const all = m => v.flatMap(j => loss(j, 'separable', m))
  const n = all('none'), m = all('marginal'), rm = v.map(j => ratio(j, 'marginal')), rs = v.map(j => ratio(j, 'separable'))
  const o = {
    Spots: v.length, Results: n.length, NoneMean: f(mean(n), 2), NoneMin: f(Math.min(...n), 2), NoneMax: f(Math.max(...n), 2),
    MargMean: f(mean(m)), MargMax: f(Math.max(...m)), MargMin: f(Math.min(...m)), Recovered: f(100 * (1 - mean(m) / mean(n)), 1),
    MargTime: f(med(rm), 2), MargTimeMin: f(Math.min(...rm), 2), MargTimeMax: f(Math.max(...rm), 2),
    SepTime: f(med(rs), 2), SepTimeMin: f(Math.min(...rs), 2), SepTimeMax: f(Math.max(...rs), 2),
    MargSolve: f(med(v.map(j => whole(j)('marginal'))), 2), SepSolve: f(med(v.map(j => whole(j)('separable'))), 2),
  }
  return Object.entries(o).map(([k, x]) => `\\newcommand{\\${p}${k}}{${x}}`).join('\n') + '\n'
}
const one = sortSpots(read(R + 'gpu_cloud_bunching_spots/spots'))
const three = sortSpots(read(R + 'gpu_cloud_bunching_boards/spots'))
fs.writeFileSync('gen_main.tex', rows(one))
let macros = stats(one, 'A')
if (three.length) {
  fs.writeFileSync('gen_boards.tex', rows(three))
  macros += stats(three, 'B') + stats([...one, ...three], 'C')
}
fs.writeFileSync('gen_macros.tex', macros)
const avg = (j, m) => mean(loss(j, 'separable', m))
const bars = [...one].sort((a, b) => avg(a, 'none') - avg(b, 'none'))
const coords = m => bars.map((j, i) => `(${avg(j, m).toFixed(4)},${i})`).join(' ')
fs.writeFileSync('gen_labels.tex', `\\pgfplotsset{spotlabels/.style={ytick={${bars.map((_, i) => i).join(',')}},yticklabels={${bars.map(j => `{${kinds[kind(j)]}\\quad ${board(j.board)}}`).join(',')}}}}\n`)
fs.writeFileSync('gen_bars.tex', `\\addplot[fill=blue!65!black,draw=none] coordinates {${coords('marginal')}};\n\\addlegendentry{Marginal method}\n`
  + `\\addplot[fill=orange!75!gray,draw=none] coordinates {${coords('none')}};\n\\addlegendentry{Bunching ignored}\n`)
const ex = read(R + 'gpu_cloud_bunching_spots2/exact')
fs.writeFileSync('gen_exact.tex', ex.map(j => ['none', 'marginal', 'separable'].map((m, i) =>
  [i ? '' : board(j.board), m, ...loss(j, 'exact', m).map(x => f(x))].join(' & ') + ' \\\\').join('\n')).join('\n\\midrule\n') + '\n')
console.log(macros, ex.map(j => `${j.spot} exact time ${ratio(j, 'exact').toFixed(2)}`).join('; '))
