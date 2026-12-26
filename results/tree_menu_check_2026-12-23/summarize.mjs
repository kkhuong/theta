// node summarize.mjs  -> prints the markdown tables of README.md from raw/*.jsonl (no python; node only)
import fs from "fs";
const dir = new URL("./raw/", import.meta.url).pathname;
const rows = [];
for (const f of fs.readdirSync(dir).filter(f => f.endsWith(".jsonl")))
  for (const l of fs.readFileSync(dir + f, "utf8").trim().split("\n")) if (l) rows.push(JSON.parse(l));
const f2 = x => x.toFixed(2), f3 = x => x.toFixed(3);
const flop = rows.filter(r => r.kind === "flop");
const spots = [...new Set(flop.map(r => r.spot))];
const out = [];
const med = a => { const s = [...a].sort((x, y) => x - y); const n = s.length; return n ? (n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2) : NaN; };
const byTree = (s, t) => flop.filter(r => r.spot === s && r.tree === t).slice(-1)[0];
const shown = ["RICH", "x:25+33+50+75+125/75/75", "x:33/75/33+75+125", "x:33/33+75+125/33+75+125", "B", "C", "A", "A0"];
const label = t => ({ RICH: "RICH", A: "A", A0: "A0 (mixes.json exact)", B: "B", C: "C",
  "x:25+33+50+75+125/75/75": "X1 rich flop, turn b75, river b75", "x:33/75/33+75+125": "X3 flop b33, turn b75, river rich",
  "x:33/33+75+125/33+75+125": "X2 flop b33, turn rich, river rich" }[t] || t);
out.push("| spot | tree | OOP EV bb | OOP % pot | IP EV bb | IP % pot | OOP diff vs RICH, % pot | OOP diff vs A, % pot | its | exploit % pot | solve s | tree GB | peak RSS GB |");
out.push("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
for (const s of spots) {
  const rich = byTree(s, "RICH"), a = byTree(s, "A");
  for (const t of shown) {
    const r = byTree(s, t); if (!r) continue;
    const d = x => x ? f2(r.ev_pct_pot[0] - x.ev_pct_pot[0]) : "-";
    out.push(`| ${s} ${r.board} ${r.pot_bb}bb pot, ${r.stack_bb}bb behind | ${label(t)} | ${f3(r.ev_bb[0])} | ${f2(r.ev_pct_pot[0])} | ${f3(r.ev_bb[1])} | ${f2(r.ev_pct_pot[1])} | ${d(rich)} | ${d(a)} | ${r.iterations}${r.reached_target ? "" : " (target missed)"} | ${f3(r.exploitability_pct)} | ${r.solve_s.toFixed(0)} | ${f2(r.memory_bytes / 1e9)} | ${f2(r.peak_rss_bytes / 1e9)} |`);
  }
}
out.push("");
// summary: menu x depth, |OOP EV diff| in % of pot vs RICH, and vs A
const depthOf = r => `${r.about.split(" ")[0]} ${r.about.split(" ")[1]}`;
for (const ref of ["RICH", "A"]) {
  out.push(`Summary vs ${ref}: |EV diff| in % of the pot (max / median / n spots)`);
  out.push("");
  out.push("| depth | " + ["A", "A0", "B", "C"].filter(t => t !== ref).join(" | ") + " |");
  out.push("|---|" + "---|".repeat(["A", "A0", "B", "C"].filter(t => t !== ref).length));
  const depths = [...new Set(spots.map(s => depthOf(byTree(s, "A") || flop.find(r => r.spot === s))))];
  for (const d of depths) {
    const ss = spots.filter(s => depthOf(flop.find(r => r.spot === s)) === d && byTree(s, ref));
    if (!ss.length) continue;
    const cells = ["A", "A0", "B", "C"].filter(t => t !== ref).map(t => {
      const v = ss.map(s => { const r = byTree(s, t); return r ? Math.abs(r.ev_pct_pot[0] - byTree(s, ref).ev_pct_pot[0]) : null; }).filter(x => x !== null);
      return v.length ? `${f2(Math.max(...v))} / ${f2(med(v))} / ${v.length}` : "-";
    });
    out.push(`| ${d} | ${cells.join(" | ")} |`);
  }
  out.push("");
}
// subgames
const sub = rows.filter(r => r.kind === "sub");
if (sub.length) {
  out.push("| spot | root | runout | board | pot bb | behind bb | OOP EV bb: RICH | one-size (b75+AI) | all-in only | one-size minus RICH, % pot | all-in minus RICH, % pot | its RICH/one/AI | solve s RICH/one/AI |");
  out.push("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
  const keys = [...new Set(sub.map(r => [r.spot, r.root, r.runout, r.board].join("|")))];
  const diffs = { one: { turn: [], river: [] }, ai: { turn: [], river: [] } };
  for (const k of keys) {
    const [sp, root, ro, bd] = k.split("|");
    const g = t => sub.filter(r => r.spot === sp && r.root === root && r.runout === ro && r.board === bd && r.tree === t).slice(-1)[0];
    const R = g("S_RICH"), O = g("S_ONE"), A = g("S_AI"); if (!R || !O || !A) continue;
    const d1 = O.ev_pct_pot[0] - R.ev_pct_pot[0], d2 = A.ev_pct_pot[0] - R.ev_pct_pot[0];
    diffs.one[root].push(Math.abs(d1)); diffs.ai[root].push(Math.abs(d2));
    out.push(`| ${sp} | ${root} | ${ro} | ${bd} | ${f2(R.pot_bb)} | ${f2(R.stack_bb)} | ${f3(R.ev_bb[0])} | ${f3(O.ev_bb[0])} | ${f3(A.ev_bb[0])} | ${f2(d1)} | ${f2(d2)} | ${R.iterations}${R.reached_target ? "" : "*"}/${O.iterations}${O.reached_target ? "" : "*"}/${A.iterations}${A.reached_target ? "" : "*"} | ${R.solve_s.toFixed(1)}/${O.solve_s.toFixed(1)}/${A.solve_s.toFixed(1)} |`);
  }
  out.push("");
  for (const root of ["turn", "river"]) for (const m of ["one", "ai"])
    if (diffs[m][root].length) out.push(`- ${root}-rooted, ${m === "one" ? "one-size" : "all-in-only"} vs RICH: max |diff| ${f2(Math.max(...diffs[m][root]))} % pot, median ${f2(med(diffs[m][root]))}, n=${diffs[m][root].length}`);
}
console.log(out.join("\n"));
