// The README's tables from raw/ (averaging_bench's output): node tables.mjs [cases|quality|spots|wide flop|turn [texture|ranges|spr|menu|twist]|starts|times POD_RAW]
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const RAW = join(dirname(fileURLToPath(import.meta.url)), "raw");
const rows = (f) => (existsSync(f) ? readFileSync(f, "utf8").trim().split("\n").map((l) => l.split("\t")) : []);
const raw = (re) => readdirSync(RAW).filter((f) => re.test(f)).sort().flatMap((f) => rows(join(RAW, f)));
const median = (v) => { const s = [...v].sort((a, b) => a - b), n = s.length; return n ? (n % 2 ? s[n >> 1] : (s[n / 2 - 1] + s[n / 2]) / 2) : NaN; };
const W = ["dcfr", "dcfr-g3", "dcfr-g4"], T = ["1", "0.5", "0.3", "0.1", "0.05", "0.02", "0.01"];
const saved = (a, b) => 100 * (1 - b / a), sum = (v) => v.reduce((a, b) => a + b, 0);

/** Map "case|target" -> {weight: [iterations, exploitability, 6 errors]}, where all three weights reached it. */
function cases() {
  const d = new Map();
  for (const r of raw(/^cases_/)) {
    if (r[0] === "case" || r.length !== 11) continue;
    const k = `${r[0]}|${r[2]}`;
    if (!d.has(k)) d.set(k, {});
    d.get(k)[r[1]] = r.slice(3).map(Number);
  }
  return new Map([...d].filter(([, v]) => W.every((w) => v[w])));
}

function showCases() {
  console.log("| Case | " + T.map((t) => `${t} %`).join(" | ") + " |\n|---|" + T.map(() => "---|").join(""));
  const by = new Map();
  for (const [k, v] of cases()) {
    const [c, t] = k.split("|");
    if (!by.has(c)) by.set(c, {});
    by.get(c)[t] = W.map((w) => v[w][0]).join(" / ");
  }
  for (const [c, v] of by) console.log(`| ${c.replaceAll("_", " ")} | ${T.map((t) => v[t] ?? "").join(" | ")} |`);
}

function quality() {
  const d = cases();
  console.log("| Target | Cases | Value error: t^3 | t^4 | Hand EV error: t^3 | t^4 | Strategy distance: t^3 | t^4 |\n|---|---|---|---|---|---|---|---|");
  for (const t of T) {
    const v = [...d].filter(([k]) => k.endsWith(`|${t}`)).map(([, x]) => x);
    if (!v.length) continue;
    // Errors against both references (t^2's and t^4's): the worse of the two ratios.
    const m = (i, w) => median(v.map((x) => Math.max(...[i, i + 1].map((c) => x[w][c] / Math.max(x.dcfr[c], 1e-9))))).toFixed(2);
    console.log(`| ${t} % | ${v.length} | ${[2, 4, 6].flatMap((i) => W.slice(1).map((w) => m(i, w))).join(" | ")} |`);
  }
}

/** The rows of one set of random spots. */
function sweep(name, all) {
  const d = new Map();
  for (const r of all) {
    if (r[0] === "spot" || r.length !== 9) continue;
    if (!d.has(r[0])) d.set(r[0], {});
    d.get(r[0])[r[1]] = r.slice(2).map(Number);
  }
  const v = [...d].filter(([, x]) => W.every((w) => x[w]));
  T.forEach((t, i) => {
    const hit = v.filter(([, x]) => W.every((w) => x[w][i] > 0));
    if (!hit.length) return;
    const col = W.slice(1).map((w) => {
      const s = hit.map(([, x]) => saved(x.dcfr[i], x[w][i])), worse = s.filter((x) => x < 0);
      const most = Math.max(...hit.map(([, x]) => x[w][i] / x.dcfr[i]));
      const total = saved(sum(hit.map(([, x]) => x.dcfr[i])), sum(hit.map(([, x]) => x[w][i])));
      return `${median(s).toFixed(1)} % | ${total.toFixed(1)} % | ${worse.length} (${most.toFixed(2)}x)`;
    });
    console.log(`| ${name} | ${t} % | ${hit.length} | ${col.join(" | ")} |`);
  });
}

function spots() {
  console.log("| Spots | Target | n | t^3: median saved | total saved | worse (worst) | t^4: median saved | total saved | worse (worst) |\n|---|---|---|---|---|---|---|---|---|");
  const cards = (r) => (r[0].split(":")[1] ?? "").split(" ")[0].length / 2, f = raw(/^fuzz_/), g = raw(/^flops_/);
  sweep("random rivers", f.filter((r) => cards(r) === 5));
  sweep("random turns", f.filter((r) => cards(r) === 4));
  sweep("polar rivers", raw(/^polar/));
  for (const k of ["srp", "3bet", "4bet", "condensed", "polar"]) sweep(`flops, ${k}`, g.filter((r) => r[0].includes(` ${k} `)));
  sweep("all flops", g);
}

/** The wide sweep, one line per group and target. Time: iterations times the spot's own seconds an iteration (t^2's), so one clock for all three. */
function wide(street, by) {
  const d = new Map();
  for (const r of raw(new RegExp(`^wide_${street}`))) {
    if (r[0] === "spot" || r.length !== 14) continue;
    const k = r.slice(0, 6).join("|");
    if (!d.has(k)) d.set(k, { texture: r[1], ranges: r[2], spr: `${r[3]} pots`, menu: r[4], twist: r[5] });
    d.get(k)[r[6]] = { it: r.slice(7, 13).map(Number), secs: +r[13] };
  }
  const v = [...d.values()].filter((x) => W.every((w) => x[w]));
  const groups = { [`all ${street}s`]: v };
  if (by) for (const x of v) (groups[x[by]] ??= []).push(x);
  console.log(`\n| ${street}${by ? `, by ${by}` : ""} | Target | n | t^3: median saved | time saved | worse | over 10 % worse | worst | t^4: median saved | time saved | worse (one check step) | over 10 % worse | worst |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|`);
  for (const [name, g] of Object.entries(groups)) for (const i of by ? [2, 3] : [0, 1, 2, 3, 4, 5]) {
    const hit = g.filter((x) => W.every((w) => x[w].it[i] > 0));
    if (!hit.length) continue;
    const col = W.slice(1).map((w) => {
      const ratio = hit.map((x) => x[w].it[i] / x.dcfr.it[i]), worse = hit.filter((x) => x[w].it[i] > x.dcfr.it[i]);
      // One check step: 5 iterations up to 200, 2.5 % after.
      const step = worse.filter((x) => x[w].it[i] - x.dcfr.it[i] <= Math.max(5, Math.floor(x.dcfr.it[i] / 200) * 5)).length;
      const time = (u) => sum(hit.map((x) => x[u].it[i] * x.dcfr.secs)), bad = ratio.filter((q) => q > 1.1).length;
      return `${(100 * (1 - median(ratio))).toFixed(1)} % | ${saved(time("dcfr"), time(w)).toFixed(1)} % | ${worse.length} (${step}) | ${bad} (${((100 * bad) / hit.length).toFixed(1)} %) | ${Math.max(...ratio).toFixed(2)}x`;
    });
    console.log(`| ${name} | ${T[i]} % | ${hit.length} | ${col.join(" | ")} |`);
  }
}

function starts() {
  const all = raw(/^starts/).filter((r) => r[0] !== "spot");
  console.log("| Street | Start | Target | n | t^2, median iterations | t^3 | t^4 | t^3 worse than t^2 | t^4 worse than t^2 |\n|---|---|---|---|---|---|---|---|---|");
  for (const [street, len] of [["river", 10], ["turn", 8]]) for (const start of ["cold", "head"]) for (const i of [1, 2, 3, 4]) {
    const d = {};
    for (const r of all) if (r[0].length === len && r[2] === start && +r[4 + i] > 0) (d[`${r[0]} ${r[1]}`] ??= {})[r[3]] = +r[4 + i];
    const v = Object.values(d).filter((x) => W.every((w) => x[w]));
    if (v.length) console.log(`| ${street} | ${start} | ${T[i]} % | ${v.length} | ${W.map((w) => median(v.map((x) => x[w]))).join(" | ")} | ${W.slice(1).map((w) => v.filter((x) => x[w] > x.dcfr).length).join(" | ")} |`);
  }
}

function times(dir) {
  console.log("| Spot | Storage | Target | Repeats | t^2: iterations, s | t^3 | t^4 | Time saved, t^3 | t^4 (smallest to largest repeat) | s per iteration, t^4 / t^2 | general kernel / fast loop, t^2 |\n|---|---|---|---|---|---|---|---|---|---|---|");
  const kinds = new Map();
  for (const f of readdirSync(dir).filter((f) => f.endsWith(".tsv") && f !== "default.tsv").sort()) {
    const g = new Map();
    for (const [spot, st, w, rep, , target, it, s, c] of rows(join(dir, f)).slice(1)) {
      if (!c) continue;
      const k = [spot, st, target].join("|");
      if (!g.has(k)) g.set(k, {});
      (g.get(k)[w] ??= {})[rep] = [+it, +s];
    }
    for (const [k, v] of g) {
      if (!W.every((w) => v[w])) continue;
      const [spot, st, target] = k.split("|");
      const it = (w) => Object.values(v[w])[0][0], s = (w) => median(Object.values(v[w]).map((x) => x[1]));
      const pair = (w) => Object.keys(v[w]).filter((r) => v.dcfr[r]).map((r) => saved(v.dcfr[r][1], v[w][r][1]));
      const p = pair("dcfr-g4"), per = s("dcfr-g4") / it("dcfr-g4") / (s("dcfr") / it("dcfr")), gen = v["dcfr-general"] ? s("dcfr-general") / s("dcfr") : NaN;
      const kind = `${spot.split(":")[0]}|${target}`;
      if (!kinds.has(kind)) kinds.set(kind, []);
      kinds.get(kind).push([saved(it("dcfr"), it("dcfr-g3")), saved(it("dcfr"), it("dcfr-g4")), median(pair("dcfr-g3")), median(p), per, gen]);
      console.log(`| ${spot} | ${st} | ${target} % | ${p.length} | ${W.map((w) => `${it(w)}, ${s(w).toPrecision(3)}`).join(" | ")} | ${median(pair("dcfr-g3")).toFixed(1)} % | ${median(p).toFixed(1)} % (${Math.min(...p).toFixed(1)} to ${Math.max(...p).toFixed(1)}) | ${per.toFixed(3)} | ${gen.toFixed(3)} |`);
    }
  }
  console.log("\n| Kind | Target | Rows | Iterations saved: t^3 | t^4 | Time saved: t^3 | t^4 | s per iteration, t^4 / t^2 | general / fast |\n|---|---|---|---|---|---|---|---|---|");
  for (const [k, v] of kinds) {
    const m = (i, d, u) => median(v.map((x) => x[i])).toFixed(d) + u;
    console.log(`| ${k.split("|")[0]} | ${k.split("|")[1]} % | ${v.length} | ${[0, 1, 2, 3].map((i) => m(i, 1, " %")).join(" | ")} | ${m(4, 3, "")} | ${m(5, 3, "")} |`);
  }
  const d = {};
  for (const r of rows(join(dir, "default.tsv"))) ((d[r[2]] ??= {})[r[0]] ??= []).push([+r[6], +r[7]]);
  console.log("\n| The default to 0.3 % | Runs each | Iterations before / after | s before | s after | after / before |\n|---|---|---|---|---|---|");
  for (const [spot, { old, new: now }] of Object.entries(d)) {
    const [a, b] = [old, now].map((x) => median(x.map((y) => y[1])));
    console.log(`| ${spot} | ${old.length} | ${old[0][0]} / ${now[0][0]} | ${a.toPrecision(4)} | ${b.toPrecision(4)} | ${(b / a).toFixed(3)} |`);
  }
}

const [what = "spots", dir, by] = process.argv.slice(2);
({ cases: showCases, quality, spots, wide: () => wide(dir, by), starts, times: () => times(dir) })[what]();
