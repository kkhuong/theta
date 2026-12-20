# theta vs Octopi and GTO Wizard: 8-max 20bb ChipEV (2026-12-14)

Kevin's check after the overnight merge: does theta reproduce the 20bb ChipEV results we know?

**Setup:** pie's run 1 from `poker-coach/reports/experiments/octopi_match_2026-12-13` repeated with the `theta` binary
(commit b2ae69e): Octopi's exact preflop tree as a tree script, 8 players at 20bb, SB 0.5 / BB 1, **ante 0.125bb from
every player, on top of the stack** (Octopi's structure), ChipEV, Monte Carlo 100M hands, abstraction 1024/256/256,
pie's "basic" postflop rules. Arguments: `octopi20_theta.args.json`. Compared with
`poker-coach/tools/experiments/octopi_match/compare.js` against Octopi's library (`compare_octopi.txt/.json`, 6,051 spots).

**Speed:** 193 s on 11 cores (pie on 12-13: 225 s).

| Spot (% of the time) | theta | pie (12-13) | Octopi | GTOW (own tree, regular ante) |
|---|---|---|---|---|
| UTG open | 16.4 | 16.5 | 17.3 | 17.2 |
| HJ open | 25.3 | 25.3 | 25.9 | 25.7 |
| CO open | 30.7 | 30.6 | 31.9 | 31.1 |
| BTN first in: jam / raise | 5.6 / 34.6 | 5.6 / 34.8 | 4.7 / 36.9 | 7.8 / 32.9 |
| SB first in: jam / raise / limp / fold | 12.7 / 19.2 / 52.8 / 15.3 | 13.2 / 19.1 / 52.7 / 15.1 | 11.0 / 20.3 / 53.0 / 15.7 | 17.0 / 4.5 / 68.6 / 9.9 |
| BB vs UTG open: call | 60.7 | 58.9 | 65.7 | 68.7 |
| BB vs HJ open: call | 66.6 | 67.1 | 68.6 | 74.5 |
| BB vs CO open: call | 66.4 | 66.3 | 68.6 | 74.8 |
| BB vs BTN open: call | 64.3 | 65.9 | 66.5 | 72.9 |

Mean gap to Octopi per action, weighted by how often a spot comes up: **1.54 points** (pie run 1 against the same
6,051-spot library: 1.41). Over the 66 spots reached in at least 1% of deals: mean 1.9, max 24.8 (pie: 2.0, 25.8).

**Reading:**
- theta reproduces pie's preflop solver within Monte Carlo noise (about 1–2 points per action at 100M hands), as it
  should: tonight's merge changed the postflop engines and the interfaces, not the preflop Monte Carlo.
- So the known gaps stay: opens agree with Octopi and GTOW within about 1 point; the blinds defend less than Octopi
  (and Octopi less than GTOW), because pie's postflop model (one bet size, card buckets) is harsher on the player
  out of position.
- Closing that gap is the next step: feed exact postflop values (theta-postflop and theta-multiway, both exact) into
  the preflop solver instead of the bucket abstraction (docs/MERGE.md, phase 5).

The GTOW-on-Octopi's-tree file uses `J` for calling an all-in where theta writes `C`, so `compare.js` stops at the menus;
its numbers above are from the 12-13 README (GTOW's own tree).

Files: `octopi20_theta.args.json`, `octopi20_theta.log`, `compare_octopi.txt/.json`. The full output
(`octopi20_theta.json`, 55 MB) and the solved hand (`octopi20_theta.hrcz`, 281 MB) stay local.
