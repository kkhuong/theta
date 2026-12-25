// node show.mjs raw/small_bet/FILE.jsonl ... : EV, flop betting frequencies and the split by flush-suit cards held.
import fs from "fs";
for (const f of process.argv.slice(2)) for (const l of fs.readFileSync(f, "utf8").split("\n").filter(Boolean)) {
  const r = JSON.parse(l), p = o => Object.entries(o).map(([k, v]) => { const m = k.match(/^b(\d+)$/); return `${m ? (m[1] / 10) + "bb" : k} ${(v * 100).toFixed(1)}`; }).join("  ");
  console.log(`\n${r.spot} ${r.tree}  ${r.iterations} it, ${r.exploitability_pct.toFixed(3)}% pot${r.reached_target ? "" : " (missed target)"}, ${r.solve_s.toFixed(0)} s; EV % pot OOP ${r.ev_pct_pot[0].toFixed(2)} IP ${r.ev_pct_pot[1].toFixed(2)}`);
  console.log(`  OOP first: ${p(r.oop_root)}\n  IP after check: ${p(r.ip_after_check)}`);
  for (const [k, v] of Object.entries(r.by_suit || {})) {
    if (v.all) console.log(`  ${k}: ${p(v.all)}`);
    const s = v.by_suit || v;
    for (const n in s) console.log(`    ${n} suit cards (${(s[n].range_share * 100).toFixed(0)}% of range): ${p(s[n].actions)}`);
  }
}
