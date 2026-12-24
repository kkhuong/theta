// node analyse2.mjs: 3-bet pots (first round's rows plus this round's D and C33), what a 2 % stop does to the EV, solve cost, nodelock EV loss.
import fs from "fs";
const here = new URL("./", import.meta.url).pathname, old = here + "../tree_menu_check_2026-12-23/raw/";
const name = t => ({ "x:33/75/33+75": "D", "x:33/75/33": "C33", "x:33/75/33/0": "C33 without the flop raise" })[t] ?? t, all = [];
const load = (dir, from) => { if (fs.existsSync(dir)) for (const f of fs.readdirSync(dir).filter(f => /^flop_.*\.jsonl$/.test(f))) for (const l of fs.readFileSync(dir + f, "utf8").split("\n").filter(Boolean)) { const r = JSON.parse(l); r.tree = name(r.tree); r.from = from; all.push(r); } };
load(old, "first"); for (const d of ["raw", "raw/pod1", "raw/pod2", "raw/16bit", "raw/small", "raw/gen"]) load(here + d + "/", d);
const flopRows = all.filter(r => !r.nodelock && r.tree !== "SELF"), sum = a => a.reduce((x, y) => x + y, 0), mean = a => sum(a) / a.length;
const med = a => { const s = [...a].sort((x, y) => x - y), n = s.length; return n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2; };
const f2 = x => (x >= 0 ? "+" : "") + x.toFixed(2), ev = r => r.ev_pct_pot[0], order = ["A0", "A", "C", "C33", "D", "B"];
const best = (spot, tree) => flopRows.filter(r => r.spot === spot && r.tree === tree).sort((a, b) => a.exploitability_pct - b.exploitability_pct)[0];

for (const d of ["tbp60", "tbp100"]) {
  const spots = [...new Set(flopRows.filter(r => r.spot.startsWith(d + "_") && r.tree === "RICH").map(r => r.spot))].sort();
  const trees = order.filter(t => spots.some(s => best(s, t)));
  console.log(`\n### 3-bet pots ${d.slice(3)}bb: BB's EV minus RICH, % of the pot (plain average over flops, not weighted)\n\n| flop | ${trees.join(" | ")} |\n|---|${"---|".repeat(trees.length)}`);
  const g = {}; for (const s of spots) console.log(`| ${s.split("_").slice(1).join("_")} | ${trees.map(t => { const x = best(s, t); if (!x) return "-"; const v = ev(x) - ev(best(s, "RICH")); (g[t] ??= []).push(v); return f2(v); }).join(" | ")} |`);
  const line = (n, f) => console.log(`| ${n} | ${trees.map(t => f(g[t])).join(" | ")} |`);
  line("**flops**", v => v.length); line("**mean gap**", v => f2(mean(v))); line("**mean abs gap**", v => mean(v.map(Math.abs)).toFixed(2)); line("**max abs gap**", v => Math.max(...v.map(Math.abs)).toFixed(2)); line("**within 0.5 %**", v => v.filter(x => Math.abs(x) <= 0.5).length);
}

console.log("\n### BB's EV at the first check at or under 2 % exploitability (or at iteration 60, whichever comes first) minus the same solve's final EV, % of the pot\n\n| depth | tree | flops | mean | mean abs | lowest | highest | median iterations | reached 2 % by iteration 60 |\n|---|---|---|---|---|---|---|---|---|");
for (const d of ["srp12", "srp25", "srp40", "srp100", "tbp60", "tbp100"]) for (const t of ["A0", "A", "C", "C33", "D", "RICH"]) {
  const seen = new Set(), v = []; for (const r of flopRows.filter(r => r.spot.startsWith(d + "_") && r.tree === t && r.trace?.length)) { if (seen.has(r.spot)) continue; seen.add(r.spot);
    const c = r.trace.find(x => x[1] <= 2 || x[0] >= 60); if (c) v.push([c[2] - ev(r), c[0], c[1] <= 2]); }
  if (!v.length) continue; const x = v.map(a => a[0]);
  console.log(`| ${d} | ${t} | ${v.length} | ${f2(mean(x))} | ${mean(x.map(Math.abs)).toFixed(2)} | ${f2(Math.min(...x))} | ${f2(Math.max(...x))} | ${med(v.map(a => a[1]))} | ${v.filter(a => a[2]).length} |`); }

// The label a solve would give if stopped at a given accuracy (checked every 20 iterations), against the converged RICH EV: menu error and early stop together.
const cls = fs.readFileSync(here + "flops.tsv", "utf8").split("\n").filter(l => l && l[0] !== "#").map(l => l.split("\t")), weight = s => +(cls.find(c => s.endsWith("_" + c[0]))?.[3] ?? 572);
const stops = [["2 % or 60 iterations", 2, 60], ["2 %", 2, 1e9], ["1 %", 1, 1e9], ["0.5 %", 0.5, 1e9], ["0.3 %", 0.3, 1e9], ["final (0.1 %)", 0, 1e9]];
console.log("\n### Label error in all: BB's EV when the solve is stopped there, minus the converged RICH EV (weighted mean / weighted mean abs, % of the pot; median iterations)\n\n| depth | tree | flops | " + stops.map(s => s[0]).join(" | ") + " |\n|---|---|---|" + "---|".repeat(stops.length));
for (const d of ["srp12", "srp25", "srp40", "srp100"]) for (const t of ["A0", "A", "C", "C33", "D"]) {
  const spots = [...new Set(flopRows.filter(r => r.spot.startsWith(d + "_") && r.tree === t && r.trace?.length && best(r.spot, "RICH")).map(r => r.spot))]; if (!spots.length) continue;
  console.log("| " + [d, t, spots.length, ...stops.map(([, acc, cap]) => { const v = spots.map(s => { const r = flopRows.find(r => r.spot === s && r.tree === t && r.trace?.length), c = r.trace.find(x => x[1] <= acc || x[0] >= cap); return [weight(s), (c ? c[2] : ev(r)) - ev(best(s, "RICH")), c ? c[0] : r.iterations]; }), W = sum(v.map(x => x[0]));
    return f2(sum(v.map(x => x[0] * x[1])) / W) + " / " + (sum(v.map(x => x[0] * Math.abs(x[1]))) / W).toFixed(2) + " (" + med(v.map(x => x[2])) + ")"; })].join(" | ") + " |"); }

console.log("\n### Cost against A: same flop, same machine and threads, f32, both to the same target (median ratio). C33 and D are in the next table: these rows ran while other solves shared the CPU\n\n| depth | tree | flops | time per iteration / A | solve time / A | memory / A | A: median s |\n|---|---|---|---|---|---|---|");
for (const d of ["srp12", "srp25", "srp40", "srp100", "tbp60", "tbp100"]) for (const t of ["C", "B"]) {
  const v = []; for (const r of flopRows.filter(r => r.spot.startsWith(d + "_") && r.tree === t && !r.compressed_16bit)) { const a = flopRows.find(a => a.spot === r.spot && a.tree === "A" && a.from === r.from && a.threads === r.threads && a.target_pct === r.target_pct && !a.compressed_16bit);
    if (a) v.push([r.solve_s / r.iterations / (a.solve_s / a.iterations), r.solve_s / a.solve_s, r.memory_bytes / a.memory_bytes, a.solve_s]); }
  if (v.length) console.log(`| ${d} | ${t} | ${v.length} | ${med(v.map(x => x[0])).toFixed(2)} | ${med(v.map(x => x[1])).toFixed(2)} | ${med(v.map(x => x[2])).toFixed(2)} | ${med(v.map(x => x[3])).toFixed(0)} |`); }

const read = d => fs.existsSync(here + d) ? fs.readdirSync(here + d).filter(f => /jsonl$/.test(f)).flatMap(f => fs.readFileSync(here + d + f, "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l))) : [];
const T = read("raw/timing/").concat(read("raw/timing2/")).sort((a, b) => (a.spot < b.spot ? -1 : a.spot > b.spot ? 1 : 0)), at = (r, acc, cap = 1e9) => (r.trace.find(x => x[1] <= acc || x[0] >= cap) ?? [r.iterations])[0];
console.log("\n### Clean timing (nothing else running, 4 threads, f32): seconds to a stop, and against the training tree A0 at today's stop (2 % or 60 iterations)\n\n| spot | tree | s per iteration | today's stop | 1 % | 0.5 % | memory GB |\n|---|---|---|---|---|---|---|");
for (const r of T) { const a = T.find(a => a.spot === r.spot && a.tree === "A0"), s = r.solve_s / r.iterations, base = a.solve_s / a.iterations * at(a, 2, 60), c = n => (s * n).toFixed(0) + " s (" + (s * n / base).toFixed(1) + "x)";
  console.log(`| ${r.spot} | ${name(r.tree)} | ${s.toFixed(2)} | ${c(at(r, 2, 60))} | ${c(at(r, 1))} | ${c(at(r, 0.5))} | ${(r.memory_bytes / 1e9).toFixed(2)} |`); }

const L = read("raw/loss/").filter(r => r.nodelock); if (L.length) console.log("\n### What a small tree's strategy loses when it is nodelocked into RICH (% of the pot, BB / BTN; the opponent best-responds)\n\n| spot | tree | flop decisions only (RICH solved on for 100 iterations) | the same minus SELF | every street |\n|---|---|---|---|---|");
for (const r of L) { const s = L.find(x => x.spot === r.spot && x.tree === "SELF")?.nodelock.flop_only?.ev_loss_pct_pot, q = r.nodelock.flop_only?.ev_loss_pct_pot, p = v => v ? v.map(f2).join(" / ") : "-"; console.log(`| ${r.spot} | ${name(r.tree)} | ${p(q)} | ${p(q && s && q.map((x, i) => x - s[i]))} | ${p(r.nodelock.ev_loss_pct_pot)} |`); }
