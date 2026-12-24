# Study patterns, SRP BTN vs BB at 40bb (2026-12-22)

Requests for `postflop_patterns` (docs/USAGE.md, "Study patterns") on one MTT spot:

- Spot: the mtt-40bb pack's single-raised pot, BTN opens, BB calls; pot 6.1bb, stacks 37.7bb behind, GTO Wizard
  ranges. Ante: 0.125bb from each player (1bb dead in all), not a BB ante; taken from the stack
  (40.125bb starting stacks).
- Flops: the `quick` set; `standard_sizes: true`; accuracy 2 (% of the pot).
- `req-flop.json`: flop level (c-bet frequency and size by texture).
- `req-turn.json`: turn level on A-high flops (default line: BB checks, BTN bets its most used size, BB calls).
- `req-river.json`: river level on A-high flops after blank turn cards (2 flops, 4 turn cards each).

Run: `theta --json call postflop_patterns @req-flop.json` (then turn, then river; the solve cache reuses the trees).

Outputs are not here yet: the sweep (13 flops on the CPU, fast-test build) was stopped at about 75 minutes to free
a build slot before a merge, with no output written. It is to be run again after the merge and its `.json` / `.txt`
saved beside the requests.
