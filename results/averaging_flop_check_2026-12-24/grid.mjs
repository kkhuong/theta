// Description only, not the rule: the same spots read on the solver's own checks (its plain grid: every quarter of the
// iterations done, 10 to 50). Each stop moves up to the next grid point; a rise in between is not seen. node grid.mjs
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const rows = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "raw/spots.tsv"), "utf8").trim().split("\n").map((l) => l.split("\t"));
const stop = (n) => { let d = 0; while (d < n) d += Math.min(50, Math.max(10, Math.floor(d / 4))); return d; };
const spots = new Map();
for (const r of rows) {
  if (!spots.has(+r[0])) spots.set(+r[0], { i: +r[0], spr: +r[4], secs: +r[11] });
  spots.get(+r[0])[r[7]] = r.slice(8, 11).map((x) => stop(+x));
}
const all = [...spots.values()].filter((s) => s.i < 192);
console.log("| Spots | Weight | Target | Time saved | Same stop | Later | Over 10 % |\n|---|---|---|---|---|---|---|");
for (const [name, v] of [["one pot or more behind", all.filter((s) => s.spr >= 1)], ["half a pot behind", all.filter((s) => s.spr < 1)], ["all depths", all]])
  for (const [w, label] of [["dcfr-g3", "t^3"], ["dcfr-g4", "t^4"]]) for (const [k, t] of [[1, "0.3"], [2, "0.1"]]) {
    const time = (u) => v.reduce((a, s) => a + s[u][k] * s.secs, 0), n = (f) => v.filter((s) => f(s[w][k], s.dcfr[k])).length;
    console.log(`| ${name} (${v.length}) | ${label} | ${t} % | ${(100 * (1 - time(w) / time("dcfr"))).toFixed(1)} % | ${n((a, b) => a === b)} | ${n((a, b) => a > b)} | ${n((a, b) => 10 * a > 11 * b)} |`);
  }
