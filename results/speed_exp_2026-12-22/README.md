# Speed experiments without losing accuracy (2026-12-22, branch theta-speed-exp)

The top experiments of the deep-research report (docs/research/deep_research_2026-12-21/report.md, "Ranked
experiments": #8 near-equivalent rivers, #10 warm-start diagnostics) and the speed queue's last open item
(postflop simultaneous updates), measured first. Rule for keeping anything: lossless, or within the 0.05 %-of-pot
flop target (results/flop_target_2026-12-20), exploitability measured exactly at the same target, no early stop.
Nothing here changes a default; every switch is off.

DRAFT: being filled in as the runs finish (see the table's status column).

## Spots

The flop accuracy target's four spots (`results/flop_target_2026-12-20/spots.json`): GTO Wizard MTTGeneral 40.125
library structure, 8-max, **0.125bb ante from every player, taken from the stack** (40.125bb stacks, 1bb dead in the
pot), BTN opens 2.3bb, BB calls (SRP: pot 6.1bb, 37.7bb behind) or 3-bets to 9.2bb (3BP: pot 19.9bb, 30.8bb behind);
ranges of the built-in `mtt-40bb` pack. The tree is built directly by `examples/speed_exp.rs` from the spots' args:
1bb = 100 chips, each street's one size for both players (flop 33 %, turn 66 %, river 75 % on the SRPs; 25 / 50 % /
all-in on the 3BP), raises all-in only, an all-in always offered, cap 2, f32 storage, suit isomorphism on.

| id | board | texture |
|---|---|---|
| srp_k72r | Ks7d2c | rainbow, dry |
| srp_t96tt | Th9h6c | two-tone, connected |
| srp_883r | 8d8c3h | paired |
| 3bp_a94r | Ah9d4c | rainbow, 3-bet pot |

**Machine.** The Mac was shared with many agents all afternoon and night: load average 35-135, swap 3.5-10.7 GB,
several memory-guard holds. **Every timing here is noisy**; `scripts/bench.sh lock --quiet` was never free.
Iteration counts and exploitabilities are exact (the same bits on any thread count) and are what the verdicts use.
