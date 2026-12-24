// The rule of README.md applied to raw/spots.tsv (averaging_check's `run` lines): node verdict.mjs
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const here = dirname(fileURLToPath(import.meta.url)), read = (f) => readFileSync(join(here, "raw", f), "utf8").trim().split("\n").map((l) => l.split("\t"));
const W = ["dcfr", "dcfr-g3", "dcfr-g4"], T = ["0.5", "0.3", "0.1"];
const all = new Map();
for (const r of read("spots.tsv")) {
  if (r.length !== 12) continue;
  const [i, group, board, ranges, spr, menu, game, w, a, b, c, secs] = r;
  if (!all.has(i)) all.set(i, { i: +i, group, board, ranges, spr: +spr, menu, game, secs: +secs });
  all.get(i)[w] = [a, b, c].map(Number);
}
const spots = [...all.values()].filter((s) => W.every((w) => s[w])).sort((a, b) => a.i - b.i);
const list = read("sizes.tsv").slice(1).map((r) => ({ i: +r[0], spr: +r[4] }));
const median = (v) => { const s = [...v].sort((a, b) => a - b), n = s.length; return n % 2 ? s[n >> 1] : (s[n / 2 - 1] + s[n / 2]) / 2; };
// t^2 reached the target and this weight did not: infinitely slower.
const ratio = (s, w, k) => (s[w][k] ? s[w][k] / s.dcfr[k] : Infinity);

function group(v, w, k) {
  const hit = v.filter((s) => s.dcfr[k] > 0), q = hit.map((s) => ratio(s, w, k)), both = hit.filter((s) => s[w][k] > 0);
  const time = (u) => both.reduce((a, s) => a + s[u][k] * s.secs, 0);
  return { n: hit.length, median: 100 * (1 - median(q)), time: 100 * (1 - time(w) / time("dcfr")), slower: q.filter((x) => x > 1).length, bad: hit.filter((s) => ratio(s, w, k) > 1.1), worst: Math.max(...q) };
}

function judge(name, w, want, most) {
  const wanted = list.filter(want), v = spots.filter(want), missing = wanted.filter((s) => !all.has(String(s.i)));
  const g = [1, 2].map((k) => group(v, w, k)), pass = g.every((x) => x.time > 0 && x.bad.length <= most);
  const verdict = missing.length > 8 ? "INCONCLUSIVE" : pass ? "CONFIRMED" : "REJECTED";
  console.log(`- ${name}: **${verdict}** (${v.length} of ${wanted.length} run; ${g.map((x, k) => `${T[k + 1]} %: time ${x.time.toFixed(1)} % lower, ${x.bad.length} over 10 % slower, at most ${most}`).join("; ")})`);
  if (missing.length) console.log(`  not run: ${missing.map((s) => s.i).join(", ")}`);
}

function table(title, groups) {
  console.log(`\n| ${title} | Target | n | t^3: median saved | time saved | slower | over 10 % | worst | t^4: median saved | time saved | slower | over 10 % | worst |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|`);
  for (const [name, v] of groups) for (const k of [1, 2]) {
    if (!v.some((s) => s.dcfr[k] > 0)) continue;
    const c = W.slice(1).map((w) => { const x = group(v, w, k); return `${x.median.toFixed(1)} % | ${x.time.toFixed(1)} % | ${x.slower} | ${x.bad.length} (${((100 * x.bad.length) / x.n).toFixed(1)} %) | ${x.worst.toFixed(2)}x`; });
    console.log(`| ${name} | ${T[k]} % | ${group(v, W[1], k).n} | ${c.join(" | ")} |`);
  }
}

const extra = (s) => s.i >= 192;
const deep = (s) => s.spr >= 1 && !extra(s), by = (v, key) => [...new Set(v.map((s) => s[key]))].sort((a, b) => (a > b ? 1 : -1)).map((x) => [String(x), v.filter((s) => s[key] === x)]);
judge("t^4, one pot or more behind", "dcfr-g4", deep, 7);
judge("t^3, one pot or more behind", "dcfr-g3", deep, 7);
judge("t^3, all depths", "dcfr-g3", (s) => !extra(s), 9);
const v = spots.filter(deep);
table("Group", [["one pot or more behind", v], ["bunching", v.filter((s) => s.game === "bunching")], ["GTO Wizard-size menus", v.filter((s) => s.group === "wizard menu")], ["half a pot behind", spots.filter((s) => s.spr < 1)], ["all depths", spots.filter((s) => !extra(s))], ["24 extra monotone flops", spots.filter(extra)]]);
for (const s of spots) {
  const c = s.board.match(/../g), r = c.map((x) => "23456789TJQKA".indexOf(x[0])).sort((a, b) => b - a), ranks = new Set(r).size;
  s.suits = ranks === 1 ? "trips" : ranks === 2 ? "paired" : ["", "monotone", "two-tone", "rainbow"][new Set(c.map((x) => x[1])).size];
  s.high = r[0] >= 10 ? "high card Q to A" : r[0] >= 7 ? "high card 9 to J" : "high card 8 or lower";
  s.shape = ranks < 3 ? "paired or trips" : r[0] - r[2] <= 4 ? "connected (within 5 ranks)" : "not connected";
}
for (const [title, key] of [["Flop", "suits"], ["High card", "high"], ["Shape", "shape"], ["Pots behind", "spr"], ["Ranges", "ranges"], ["Menu", "menu"], ["Game", "game"]]) table(`${title} (one pot or more)`, by(v, key));
console.log("\nOver 10 % slower than t^2 with t^3 or t^4 (iterations t^2 / t^3 / t^4):\n");
for (const s of spots) for (const k of [1, 2]) if (s.dcfr[k] && W.slice(1).some((w) => ratio(s, w, k) > 1.1)) console.log(`- ${s.i}: ${s.board}, ${s.ranges}, ${s.spr} behind, ${s.menu}, ${s.game}, ${T[k]} %: ${W.map((w) => s[w][k] || "not reached").join(" / ")}`);
for (const s of spots) for (const k of [1, 2]) if (!s.dcfr[k]) console.log(`- not solved to ${T[k]} % by t^2: ${s.i} (${s.board}, ${s.ranges}, ${s.spr} behind, ${s.game}); t^3 ${s["dcfr-g3"][k]}, t^4 ${s["dcfr-g4"][k]}`);
