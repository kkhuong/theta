#!/bin/bash
# post.sh NAME: compare NAME.json with Octopi's library, summarise it and keep the realization part.
set -e
cd "$(dirname "$0")"
LIB=/Users/kkhuong/Code/poker-coach/reports/charts/octopi/octopi_cev_8max_20bb.json
CMP=/Users/kkhuong/Code/poker-coach/tools/experiments/octopi_match/compare.js
node "$CMP" "$1.json" "$LIB" --out "compare_$1.json" > "compare_$1.txt"
node summary.js "compare_$1.json" "$1"
node -e '
const o = JSON.parse(require("fs").readFileSync(process.argv[1] + ".json", "utf8"));
const r = o.realization || (o.result && o.result.realization);
require("fs").writeFileSync("realization_tables_" + process.argv[1] + ".json", JSON.stringify(r, null, 1));
for (const round of r.rounds) {
  console.log(`round ${round.round}: change ${round.change == null ? "-" : round.change.toFixed(4)}, freq moved ${round.frequency_moved == null ? "-" : (100 * round.frequency_moved).toFixed(1) + "%"}`);
  const multi = round.ends.filter(e => e.players.length > 2).reduce((s, e) => s + e.frequency, 0);
  const all = round.ends.reduce((s, e) => s + e.frequency, 0);
  console.log(`  multiway share of flop-seeing deals ${(100 * multi / all).toFixed(1)}%`);
  for (const e of round.ends.filter(e => e.source === "solved" || e.source === "cached"))
    console.log(`  ${e.path} freq ${e.frequency.toFixed(4)} R ${e.realization.map(x => x == null ? "-" : x.toFixed(3)).join("/")}`);
}' "$1"
