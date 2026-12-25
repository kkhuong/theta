// node compare.mjs [depth]: OOP EV minus RICH (% of the pot) for A, B, C per flop, with suit pattern.
import fs from "fs";
const by = {};
for (const f of fs.readdirSync("raw").filter(f => f.startsWith("flop_"))) for (const l of fs.readFileSync("raw/" + f, "utf8").split("\n").filter(Boolean)) { const r = JSON.parse(l); (by[r.spot] ??= {})[r.tree] = r; }
for (const s of Object.keys(by).sort()) {
  const b = by[s], R = b.RICH, any = Object.values(b)[0]; if (process.argv[2] && !s.startsWith(process.argv[2])) continue;
  const n = new Set([1, 3, 5].map(i => any.board[i])).size, tone = ["", "monotone", "two-tone", "rainbow"][n];
  const d = t => b[t] && R ? (b[t].ev_pct_pot[0] - R.ev_pct_pot[0]).toFixed(2) : b[t] ? "(" + b[t].ev_pct_pot[0].toFixed(2) + ")" : "-";
  console.log([s, tone, "A " + d("A"), "B " + d("B"), "C " + d("C"), R ? `RICH ${R.ev_pct_pot[0].toFixed(2)} @${R.exploitability_pct.toFixed(3)}%${R.reached_target ? "" : " MISSED"} ${R.solve_s.toFixed(0)}s` : "no RICH"].join("  "));
}
