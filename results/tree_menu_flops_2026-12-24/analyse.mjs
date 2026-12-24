// node analyse.mjs: the tables of README.md, from raw/flop_*.jsonl, flops.tsv and the first round's two monotone flops per depth.
import fs from "fs";
const here = new URL("./", import.meta.url).pathname, old = here + "../tree_menu_check_2026-12-23/raw/";
const by = {}; // spot -> tree -> row (f32 wins over 16-bit, else the more accurate)
const all = [];
const load = (dir, from, keep) => { for (const f of fs.readdirSync(dir).filter(f => /^flop_.*\.jsonl$/.test(f) && keep(f))) for (const l of fs.readFileSync(dir + f, "utf8").split("\n").filter(Boolean)) {
  const r = JSON.parse(l); r.from = from; r.tree = { "x:33/75/33+75": "D", "x:33/75/33": "C33", "x:33/75/33/0": "C33 without the flop raise" }[r.tree] ?? r.tree; all.push(r); const t = (by[r.spot] ??= {}), o = t[r.tree];
  if (!o || (o.compressed_16bit && !r.compressed_16bit) || (o.compressed_16bit === r.compressed_16bit && r.exploitability_pct < o.exploitability_pct)) t[r.tree] = r; } };
for (const d of ["raw/", "raw/pod1/", "raw/pod2/", "raw/16bit/", "raw/small/", "raw/gen/"]) if (fs.existsSync(here + d)) load(here + d, d, () => true);
load(old, "first", f => /srp(25|40)_(7h6h5h|Kh7h2h|Ah8h3h|Qh8h5h)/.test(f));
const flops = fs.readFileSync(here + "flops.tsv", "utf8").split("\n").filter(l => l && l[0] !== "#").map(l => { const [board, cls, suits, n, order] = l.split("\t"); return { board, cls, suits, n: +n, order: +order }; });
const mono = { srp25: ["7h6h5h", "Kh7h2h"], srp40: ["Ah8h3h", "Qh8h5h"] };
for (const b of new Set(Object.values(mono).flat())) flops.push({ board: b, cls: "monotone (first round)", suits: "monotone", n: 572, order: 99 });
const f2 = x => (x >= 0 ? "+" : "") + x.toFixed(2), ev = r => r.ev_pct_pot[0], g = r => r.gap_bb.map(x => x / r.pot_bb * 100);
const bracket = (x, R) => { const d = ev(x) - ev(R), [a, b] = [g(x), g(R)]; return [d - a[1] - b[0], d + a[0] + b[1]]; };
const sum = a => a.reduce((x, y) => x + y, 0);
const wide = process.argv.includes("--bracket");
for (const depth of ["srp12", "srp25", "srp40", "srp100"]) {
  const rows = flops.filter(f => by[`${depth}_${f.board}`]?.RICH);
  if (!rows.length) continue;
  const trees = [...new Set(rows.flatMap(f => Object.keys(by[`${depth}_${f.board}`])))].filter(t => t !== "RICH" && t !== "SELF").sort((a, b) => a.length - b.length || (a < b ? -1 : 1));
  console.log(`\n### ${depth.replace("srp", "")}bb single-raised pots: BB's EV minus RICH, % of the pot\n`);
  console.log(`| flop | class | suits | weight % | ${trees.join(" | ")} | RICH: BB EV % pot | RICH accuracy |\n|---|---|---|---|${"---|".repeat(trees.length + 2)}`);
  const W = sum(rows.map(f => f.n));
  for (const f of rows) { const s = by[`${depth}_${f.board}`], R = s.RICH;
    console.log(`| ${f.board} | ${f.cls} | ${f.suits} | ${(f.n / 221).toFixed(1)} | ${trees.map(t => { const x = s[t]; if (!x) return "-"; const b = bracket(x, R); return f2(ev(x) - ev(R)) + (wide ? ` [${f2(b[0])}, ${f2(b[1])}]` : ""); }).join(" | ")} | ${ev(R).toFixed(2)} | ${R.exploitability_pct.toFixed(3)}${R.reached_target ? "" : " (cap)"}${R.compressed_16bit ? ", 16-bit" : ""} |`); }
  console.log(`\nWeighted by class size (${rows.length} flops, ${(W / 221).toFixed(0)} % of all flops):\n\n| tree | flops | mean gap | mean abs gap | worst | weight within 0.5 % | pass |\n|---|---|---|---|---|---|---|`);
  for (const t of trees) { const v = rows.filter(f => by[`${depth}_${f.board}`][t]).map(f => ({ n: f.n, d: ev(by[`${depth}_${f.board}`][t]) - ev(by[`${depth}_${f.board}`].RICH) })); if (!v.length) continue;
    const w = sum(v.map(x => x.n)), m = sum(v.map(x => x.n * x.d)) / w, a = sum(v.map(x => x.n * Math.abs(x.d))) / w, in5 = sum(v.filter(x => Math.abs(x.d) <= 0.5).map(x => x.n)) / w;
    const worst = v.reduce((p, x) => Math.abs(x.d) > Math.abs(p) ? x.d : p, 0);
    console.log(`| ${t} | ${v.length} | ${f2(m)} | ${a.toFixed(2)} | ${f2(worst)} | ${(in5 * 100).toFixed(0)} % | ${v.length < rows.length ? "not on every flop" : a <= 0.3 && Math.abs(m) <= 0.25 && in5 >= 0.8 ? "yes" : "no"} |`); }
  console.log(`\nBy suit pattern (weighted mean gap / mean abs gap):\n\n| suits | flops | ${trees.join(" | ")} |\n|---|---|${"---|".repeat(trees.length)}`);
  for (const s of [...new Set(rows.map(f => f.suits))]) { const rs = rows.filter(f => f.suits === s);
    console.log(`| ${s} | ${rs.length} | ${trees.map(t => { const v = rs.filter(f => by[`${depth}_${f.board}`][t]).map(f => [f.n, ev(by[`${depth}_${f.board}`][t]) - ev(by[`${depth}_${f.board}`].RICH)]); if (v.length < rs.length) return "-"; const w = sum(v.map(x => x[0])); return `${f2(sum(v.map(x => x[0] * x[1])) / w)} / ${(sum(v.map(x => x[0] * Math.abs(x[1]))) / w).toFixed(2)}`; }).join(" | ")} |`); }
}
// f32 against 16-bit storage: every (spot, tree) solved both ways
console.log("\n### f32 against 16-bit\n\n| flop | tree | BB EV f32 | BB EV 16-bit | 16-bit minus f32, % pot | accuracy f32 / 16-bit | iterations |\n|---|---|---|---|---|---|---|");
for (const s in by) for (const t in by[s]) { const c = all.filter(r => r.spot === s && r.tree === t), x = c.find(r => !r.compressed_16bit), y = c.find(r => r.compressed_16bit);
  if (x && y) console.log(`| ${s} | ${t} | ${ev(x).toFixed(3)} | ${ev(y).toFixed(3)} | ${(ev(y) - ev(x) >= 0 ? "+" : "") + (ev(y) - ev(x)).toFixed(3)} | ${x.exploitability_pct.toFixed(3)} / ${y.exploitability_pct.toFixed(3)} | ${x.iterations} / ${y.iterations} |`); }
