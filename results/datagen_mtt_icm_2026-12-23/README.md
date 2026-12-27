# Tournament ICM in the training-data generator (2026-12-24)

**What changed.** The ICM draw (mix 6, `p2-icm-v3`, recipe `icm-v3.1-draft`) can solve every spot it draws. A spot of a large field
now draws the stacks of everyone left, not only the table's, and the flop solve values the whole field with tournament ICM
(`results/postflop_mtt_icm_2026-12-23`). Before, 83 % of the mix's spots were refused.

**What did not change.** No training data was made, no mix was opened (6, 7 and 8 stay `proposed`; workers refuse them without
`--allow-proposed`) and no default moved. The spots solved here have numbers from the reserved accuracy range and were not kept as records.

**Ante structure.** Live spots: a big-blind ante of 1 bb, posted first by the big blind from its stack. Online: every player antes 0.100 to 0.168 bb
by stage (placeholder values). The ante is stored; the flop pot is 10 bb of dead money whatever it is.

## What is in the branch

- The merge of `theta-postflop-mtt-icm` 53636fa46 into `theta-datagen-draw-v3` 2aaa1cbae. Conflicts: `ci.yml`, `theta-cli`, `leafnet_train`
  (both sides kept: LEAFNET_NET's refusals beside the new input checks), USAGE (section 20 stays the spot ledger, the data fleet is
  21) and `realize.rs`.
- `solve_flop_full`, which makes the records' labels, on the reviewed payoffs: every value is read less the payoff table's zero, so a player
  almost sure of a prize keeps the pot's digits; a pot worth practically nothing is refused before the tree is built; the solve stops when each
  player's gain is within the target as a share of that player's own swing (it was the mean); a gain that is not a number is an error.
- The unfinished work of 2026-12-23, from its patch. **The two copies compared:** the patch and the backup commit 4a495a16 hold the same
  generator changes, byte for byte. The backup also has the first version of the tournament payoffs (f8acee6c1), which 53636fa46 contains and
  corrects. Nothing was lost.
- Faults found and fixed on the way:
  - A record's inputs had to equal the redrawn spot exactly. In a large field `payoff.lose` and `payoff.swing` come from exponentials, whose last
    digit depends on the machine's maths library, so a record made on a Mac could have been refused on Linux. Those two now have a
    tolerance (1e-9 of the prize pool, 1e-6 of the swing); everything else is still exact. Not seen happening: found by reading, tested by
    changing the last digits.
  - `tree_bytes` was 0 in every record solved on the CPU (it counted f32 rows only). It now counts the 16-bit storage.
  - `gpu_sums` always said f32. It now says what the kernel ran.

## Labels against `postflop_solve`

Each spot was solved as a worker solves it, and again by `postflop_solve` with the field as `mtt_icm`, which gets its payoffs by another route (the
preflop engine's equity models) and solves in f32 storage. Both stop at the target given. Gaps are in % of what the pot is worth to the player;
"mean" is weighted by the range, "worst" is the worst hand with at least half its weight in the range, each for the worse of the two players.

| Stage (players left) | Flop | Behind, OOP / IP (bb) | Both solved to | Mean gap | Worst hand | OOP checks, record / direct |
|---|---|---|---|---|---|---|
| Early (1657) | Qd7c3s | 18.81 / 11.3 | 0.1 % | 0.012 % | 0.121 % | 99.9 / 99.9 % |
| Middle (789) | As7h5s | 9.8 / 19.98 | 0.1 % | 0.044 % | 0.096 % | 100.0 / 100.0 % |
| Approaching the money (176) | AhQh4h | 12 / 11.1 | 0.1 % | 0.002 % | 0.007 % | 27.4 / 27.4 % |
| Approaching the money (169) | 9s3s2s | 60.62 / 43.1 | 0.1 % | 0.075 % | 0.315 % | 76.4 / 79.0 % |
| Bubble (266) | 8c8d3d | 14 / 25.68 | 0.1 % | 0.104 % | 0.397 % | 53.9 / 53.7 % |
| Just in the money (82) | 8s6h5d | 18.19 / 13.5 | 0.1 % | 0.017 % | 0.084 % | 65.5 / 65.5 % |
| Just in the money (118) | As6s4s | 25 / 30.62 | 0.1 % | 0.015 % | 0.050 % | 65.2 / 65.2 % |
| Deep in the money (88) | Jd8c4c | 12.8 / 24.55 | 0.1 % | 0.007 % | 0.028 % | 74.7 / 74.7 % |
| 3 to 2 tables (14) | Js4s3s | 17.74 / 9.3 | 0.1 % | 0.012 % | 0.053 % | 69.1 / 69.2 % |
| 3 to 2 tables (22) | Jc6c4c | 46.7 / 40.7 | 0.1 % | 0.059 % | 0.193 % | 55.7 / 55.2 % |
| Final table (5) | Ad9s9c | 12.1 / 24.17 | 0.1 % | 0.079 % | 0.306 % | 84.0 / 83.7 % |
| Heads-up (2) | Qs7c5d | 13.24 / 12.7 | 0.1 % | 0.016 % | 0.052 % | 44.9 / 44.8 % |
| Early (1125) | KhQh2h | 93.7 / 175.34 | 0.25 % | 0.033 % | 0.126 % | 31.0 / 30.9 % |
| Just in the money (118) | As6s4s | 25 / 30.62 | 0.02 % | 0.005 % | 0.031 % | 65.6 / 65.7 % |
| Deep in the money (88) | Jd8c4c | 12.8 / 24.55 | 0.02 % | 0.001 % | 0.007 % | 74.4 / 74.4 % |
| 3 to 2 tables (14) | Js4s3s | 17.74 / 9.3 | 0.02 % | 0.003 % | 0.012 % | 69.0 / 69.0 % |

- Check-down values agree to 0.000005 % on every spot here (0.005 % for the 900 bb satellite below), and the pot's worth to 14 digits. Those do not depend on any solve, so they test the
  payoffs alone.
- Tightening both solves from 0.1 to 0.02 % shrinks the gaps with them: both go to the same answer.
- At the mix's own 0.5 % target, expect labels off by about 0.3 to 1 % of the pot on average (final table, 12 bb, at 0.40 %: 0.64 and 1.14 %).
- The tests also hold the record's solve to the reviewed label solve **to the bit**: chips, 4 left with either player covering, 180
  left, and satellites with either player almost safe.

Raw: [labels.jsonl](labels.jsonl).

## Near-safe satellites and big fields

The label at the mix's 0.5 % target against `postflop_solve` at 0.1 %, on Kd7d5s, pot 10 bb. "Worth" is what winning the pot adds, in seats (for the
steep ladder: share of the prize pool), out of position first.

| Tournament | Behind, OOP / IP (bb) | Worth of the pot | Mean gap, OOP / IP | Worst hand |
|---|---|---|---|---|
| 150 left, 100 seats | 300 / 12 | 3.2e-5 / 0.18 | 0.35 / 0.26 % | 0.83 % |
| 150 left, 100 seats | 12 / 300 | 0.18 / 3.2e-5 | 0.47 / 0.27 % | 0.85 % |
| 150 left, 100 seats | 900 / 12 | 5.4e-12 / 0.18 | 0.32 / 0.22 % | 0.73 % |
| 150 left, 100 seats | 12 / 1,100 | 0.18 / 5.2e-14 | refused: the pot is worth practically nothing in position | |
| 101 left, 100 seats | 25 / 12 | 0.0047 / 0.054 | 0.25 / 0.09 % | 0.38 % |
| 9 left, 7 seats | 700 / 12 | 2.2e-6 / 0.19 | 0.80 / 0.98 % | 2.14 % |
| 9 left, 7 seats | 12 / 700 | 0.19 / 2.2e-6 | 0.92 / 0.26 % | 1.72 % |
| 2,000 left, 1,200 seats | 60 / 12 | 0.049 / 0.17 | 0.43 / 0.34 % | 0.99 % |
| 2,000 left, 300 paid, steep | 12 / 90 | 1.3e-4 / 1.2e-4 | 0.08 / 0.13 % | 0.42 % |
| 2,000 left, 300 paid, steep | 5,000 / 12 | 4.0e-5 / 1.2e-4 | 0.07 / 0.09 % | 0.38 % |
| 50 left, everyone paid the same | 30 / 12 | 0 / 0 | refused: no pot is worth anything | |

| 150 left, 100 seats, both safe | 400 / 500 | 1.9e-6 / 1.3e-7 | **not solved: 203 % exploitable after 1,500 iterations**, labels off by up to 1,355 %, kept as `converged: false` | |

No crash. A refused spot is kept as a failed record with the reason. Raw: [near_safe.jsonl](near_safe.jsonl).

**The last row is a limit of the solver, not of the generator.** Both players are all but safe and can still lose everything in the hand, so the
stack costs hundreds of millions of times what the pot is worth. `postflop_solve` fails on it too (65 % after 3,000 iterations). The likely reason is that the
solver's f32 numbers cannot hold the two side by side; that was not proven. Where it starts, on invented spots solved at 0.5 % with the first cap of 400 iterations
([stake.jsonl](stake.jsonl)):

| Losing the stack costs (in pots, by what the pot is worth) | Exploitability | |
|---|---|---|
| 2.8 | 0.40 % after 80 | solved |
| 14 | 0.45 % after 260 | solved |
| 216 | 0.57 % after 400 | almost; the retry cap is 1,500 |
| 1,070 | 0.46 % after 340 | solved |
| 19,300 | 14.8 % after 400 | not solved |
| 162,000 | 196 % after 400 | not solved |

No label was wrong without saying so: the solve measures its own exploitability and the record says `converged: false`. But such records are kept, the trainer
only reports lines above their target and trains on them, and each runs to the retry cap.

**How often does the draw get there?** 20,000 draws of each mix ([sweep.jsonl](sweep.jsonl)), the pot's worth to the player it is worth less to, as a
share of its worth if chips were prize money, and what losing the stack costs in pots:

| Mix | Refused | Pot's worth: smallest | 1 in 100 below | Median | Stack in pots: median | Largest | Over 1,000 | Over 10,000 |
|---|---|---|---|---|---|---|---|---|
| 6, regular tournaments | 0 | 0.19 (final table) | 0.24 to 1 by stage | 0.60 to 1 by stage | 3 to 5 by stage | 54 | 0 | 0 |
| 8, invented spots | 0 | 2.7e-10 | 4e-5 | 0.82 | 5.5 | 1.5e8 | 2.7 % | 1.2 % |

**So mix 6 is clear of all of this**, and about 1 to 3 % of mix 8 is not.

## What a record stores

Tested over 400 spots, every stage with either player covering: stage, share of the field and players left, the payouts of the places left, every
stack left (the table's first, the two in the pot first of all), who covers, the ICM model (`malmuth-harville` when the table is the field, else
`mtt-icm`: exact up to 10 left, DE-ICM above), the recipe and its version, the ladder's name, source and placeholder flag. A record is solved again from
these alone. With 1,625 players left the stacks take 11 KB of JSON on top of about 23 KB of other inputs, before compression.

## Cost per spot

CPU seconds on one thread of a shared 4-core x86 cloud machine, four solves at once, target 0.5 %, release build. One spot per cell; the flops go
round four textures and the covering side alternates. All 36 converged without a retry and pass the validator. Some builds ran at low priority
meanwhile, so read these as good to about 10 to 20 %.

| Stage | 8-14 bb | 20-30 bb | 40-60 bb | 90-120 bb | Mean |
|---|---|---|---|---|---|
| Early | 134 r | 90 m | 513 r | 593 m | 332 |
| Middle | 90 t | 139 p | 371 t | 991 p | 398 |
| Approaching the money | 137 m | 369 r | 154 m | 854 r | 379 |
| Bubble | 180 p | 449 t | 585 p | 666 t | 470 |
| Just in the money | 92 r | 89 m | 523 r | 757 m | 365 |
| Deep in the money | 84 t | 298 p | 573 t | 1,156 p | 528 |
| 3 to 2 tables | 27 m | 215 r | 156 m | 1,222 r | 405 |
| Final table | 131 p | 188 t | 963 p | 1,414 t | 674 |
| Heads-up | 135 r | 90 m | 726 r | 830 m | 445 |
| **Mean** | **112** | **214** | **507** | **943** | **444** |

r rainbow, t two-tone, m monotone, p paired. Raw: [cost_grid.jsonl](cost_grid.jsonl).

- **Depth decides, not the stage.** The stage means differ mostly by which flops they drew. Valuing the pot takes under 0.3 ms even with 1,625
  players left ([worth.jsonl](worth.jsonl)).
- **Suit noise costs up to 3.4 times.** Half of the draw's spots get ranges that treat suits differently (`combo_noise_permille` 500), and then the solver
  cannot skip suit twins. Per iteration on monotone flops: 0.7 to 1.1 s without the noise (6 spots), 2.3 to 3.8 s with it (4 spots).
  On two-tone and paired flops it is about 1.6 times; rainbow flops have no twins to skip.
- **At the draft plan** (775,000 records at 0.5 %, SPR drawn log-uniform from 6 to 150 bb) this is about 7 CPU minutes a spot, or roughly 90,000
  core-hours. That is an estimate from 36 spots, not a quote.

## Checks

| Check | Result |
|---|---|
| Whole workspace, Linux, `fast-test`, nextest | 1,836 of 1,837; the one failure, `cli_golden`, wanted a help case for `theta datagen` (the draw branch adds the command, the other branch's test asks for one per command). Recorded in its own commit; only the new command's lines differ, and it passes |
| New tests | the record solve is the label solve to the bit; a record stores the whole tournament, every stage and both sides; the recorded pot worth is `postflop_solve`'s, one spot per stage; another machine's last digits pass and a changed swing, stack or prize does not |
| The draw | `draw_v3_fixture.txt` as the earlier attempt wrote it, redrawn byte for byte; mixes 1 to 5 unchanged |
| pre-ci (clippy on added lines, paths, secrets, architecture, operations), check-docs, check-arch | pass. `rustfmt` warns on the datagen files, as before this branch |
| CubeCL build (`gpu-cubecl`), type-check with tests | compiles; its only warnings are in `gpu_cubecl.rs` and its tests, not touched here |

## Not checked

- No GPU run: this branch changes how `solve_flop_full` reads a GPU solve (`gpu_sums`, the new stop rule), and that path has not run on NVIDIA or Metal.
  The gate still keeps data solves on the CPU.
- `postflop_solve` shares the CFR engine with the generator. The comparison tests payoffs, units, stop rule and record, not the engine
  (`theta-reference-solver` does that).
- One spot per cost cell. Public CI was not run.
- Merging with main d352e204f conflicts in one place, `scripts/gpu-cloud/runpod.sh`: keep main's `--rawfile patch` line and this branch's
  `--arg hfsecret ... usdhr` line. `solver.rs` is then 2,998 lines, two under the limit.

## Questions for the owner before any data is made

1. **Volume and accuracy.** About 90,000 core-hours for 775,000 records at 0.5 %. Fewer records, a looser target, or wait for GPU labels?
2. **Suit noise.** Half the spots have it and cost 1.6 to 3.4 times as much on any flop but rainbow. Keep half, or drop to 10 to 20 %?
3. **Late-stage stacks.** Six of nine stages fall back to made-up stacks with a median near 31 bb, while the owner's hands, thin as they are, show 16 to 25 bb
   there (`datagen/field_stacks/README.md`). Use the measured stacks there despite the thin sample?
4. **The two players in the pot** get 6 to 150 bb whatever the stage, so a final table can have two 100 bb stacks among 20 bb ones. Keep that for even
   coverage, or draw some of them from the stage?
5. **Payouts.** All four ladders are the fitted standard one. Which real ladders go in, and are 1,000 and 2,000 entries the right sizes to start?
6. **Near-safe satellites** in the invented mix. Suggested: refuse a spot where losing the stack costs more than 1,000 pots (2.7 % of mix 8, none of mix 6),
   because the solver cannot be trusted there. Agreed? And should the trainer leave out every record that did not converge?
7. **Approval** of the recipe `icm-v3.1-draft` for the pilot, once 1 to 6 are settled.
