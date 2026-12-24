# Independent review of the t^4 default on turns (2026-12-24)

By an agent that wrote none of it. Reviewed: `theta-averaging-default` cc5f886cc against main 4dbf27194 (the fast loop, the GPU hosts, saves, the app, the wide test, and
the commit that makes t^4 the default for 2-way solves that start on the turn). The fixes below are in the same branch, each in its own commit.

## Verdict

**READY is on hold** until the late-jump figures have been decided on (last section). By the rule fixed beforehand the default stands: turns pass the rule again on a separate set of spots, and one regression (1 below) is fixed.

## Found and fixed

1. **An edited turn lost its head start.** `warm::edit_refusal` took only the exact default kernel, so every re-solve of an edited turn, now t^4, was refused ("not the default DCFR kernel on both") and solved cold,
   1.5 to 2 times the iterations. `tests/head_start.rs` failed on the branch as handed over. Now any averaging weight will do on either side: only regrets are carried, and they are the same bits under every weight. Pruning and the other variants are still refused.
2. **A default turn's answer did not say it used t^4.** `run.cfr_variant` was written only when the call named a variant. It is now also there when the automatic choice is not t^2, and the app shows the weight beside the accuracy (t⁴) and says in the Averaging tooltip what Automatic does.
3. **Nothing tested the new default.** `crates/theta-api/tests/turn_default_weight.rs`: t^4 on a turn in f32 and 16-bit, t^2 on flops and rivers, dcfr+ without averages, a saved turn that goes on with its weight, and on any GPU build that a default
   turn runs wherever a t^2 one does (plain, the full tree, rake, ICM, exact bunching, 16-bit, low memory, compact, device both, after a nodelock), agrees with the CPU and keeps improving over 1,500 iterations.
4. Text that said t^2 is the default everywhere, or that t^4 never needs more iterations: README, USAGE, the two results files, the paper, code comments. "8 to 20 %" for 3-way turns was 7 to 20 %.

## Read and found right

- **Loop**: the weight is one factor on the strategy sums (scalar, AVX, NEON; f32 and 16-bit); the regrets never read it. `compact_avg` and the storages without sums run dcfr+ and are untouched.
- **GPU**: every start settles the game first, then takes its exponent: breadth-first and subtree Metal, CubeCL, both halves of the split (`game.averaging()` for the top, `wanted_averaging()` for the units: equal once settled), 3-way through `discounts`.
- **Mixing**: saves carry the exponent, a 3-way file under another weight is refused, a nodelock restarts the averages under the same weight, a `.cfr` starts its clock at 0 (its sums are dropped). A spot put aside to disk comes back through the same save.
- **Cache**: `auto` and no choice share a key; the key holds the build, so no answer from before the change is served.
- **`auto` with other settings**: low memory and compact give dcfr+, Pio's algorithms keep their own, pruning works with t^4 through the general kernel on the CPU, as it did with t^2.
- **Which path uses which weight**: README, "What was built". Left at t^2 on purpose or for lack of a measurement: Play's exact turn re-solves, 3-way solves, realization and the leaf-net data.
- **The time estimate** keeps t^2's 120 iterations for a turn: about 9 % long, inside its ±50 %.

## The numbers again

The table of the wide sweep comes out the same from the raw rows with code written for this review (551 turns: 8.9 / 8.8 % saved, 1.6 / 1.5 % over 10 % slower; 213 flops: 8.1 / 8.9 %, 6.1 / 3.3 %).

**On the solver's own checks.** The study checks every 5 iterations; a solve checks after 10, 20, 30, 40, 50, 62, 77, 96, 120, 150 ... iterations. The same rows moved up to that grid:

| Turns to | Time saved | Same check | Earlier | Over 10 % slower |
|---|---|---|---|---|
| 1 % | 8.9 % | 65 % | 32 % | 2.5 % |
| 0.5 % | 8.6 % | 60 % | 38 % | 1.6 % |
| 0.3 % | 7.8 % | 59 % | 40 % | 1.1 % |
| 0.1 % | 8.5 % | 51 % | 46 % | 1.6 % |
| 0.05 % | 7.5 % | 48 % | 48 % | 2.5 % |

So the total holds, but any one turn is as likely as not to take exactly as long as before. (Flops on that grid: 9.5 / 8.9 % saved and 3.8 / 3.8 % over 10 % slower, inside the rule. That was looked at afterwards, so it decides nothing; the fresh set should be read on both.)

**The review's own turns** (`averaging_bench review`, `raw/review_turn.tsv`): another generator (any four cards, ranges cut from a hand ranking plus random suited hands, 0.3 to 12 pots behind on a log scale, one to three random sizes, half with a raise, rake
on 30 %, a nodelock at random frequencies on 15 %, 16-bit storage on 20 %), t^2 against t^4. Seeds 0 to 299; trees over 3 million regrets left out before solving (22 of 300, `raw/review_turn_left_out.txt`). The rule is the same.

| 278 turns, to | Time saved | Over 10 % slower | Worst | On the solver's checks: saved | over 10 % slower |
|---|---|---|---|---|---|
| 1 % | 8.0 % | 2.9 % | 2.00x | 7.1 % | 1.8 % |
| 0.5 % | 9.4 % | 1.8 % | 1.50x | 10.6 % | 1.1 % |
| **0.3 %** | **9.6 %** | **0.7 %** | 1.33x | 8.3 % | 0.0 % |
| **0.1 %** | **6.6 %** | **0.4 %** | 1.11x | 6.5 % | 0.4 % |

Time is iterations times the spot's seconds an iteration under t^2. Each weight's own clock, on a machine busy with builds, gives 7.0 and 5.2 %. By kind of spot (saved at 0.3 / 0.1 %, spots over 10 % slower at 0.3 / 0.1 %):

| | Spots | Saved | Slower |
|---|---|---|---|
| Paired board | 100 | 8.9 / 6.8 % | 0 / 1 |
| Unpaired, two of a suit | 121 | 10.0 / 5.4 % | 1 / 0 |
| Three to a flush | 36 | 9.9 / 9.0 % | 1 / 0 |
| Four suits | 19 | 9.3 / 8.2 % | 0 / 0 |
| Four to a flush | 2 | 8.3 / 6.8 % | 0 / 0 |
| 0.3 to 1 pot behind | 98 | 7.6 / 9.4 % | 2 / 0 |
| 1 to 3 pots behind | 92 | 10.5 / 8.5 % | 0 / 0 |
| 3 to 12 pots behind | 88 | 9.3 / 5.8 % | 0 / 1 |
| Nodelock | 35 | 8.1 / 6.7 % | 1 / 0 |
| 16-bit storage | 61 | 9.3 / 7.2 % | 0 / 0 |
| Rake (no nodelock, f32) | 53 | 8.8 / 6.0 % | 0 / 0 |

Not in this sample: ICM, bounties and bunching (in the wide sweep), donk bets, stacks deeper than 12 pots. **The rule holds: turns pass again.**

## GPU

`turn_default_weight` passes on CubeCL over software Vulkan (lavapipe) and on CUDA (RTX 4000 Ada): the default turn runs on the GPU in every case where a t^2 one does. Exploitability is the CPU's measurement, in chips of a pot of 100:

| After 120 iterations | CPU | Vulkan | CUDA |
|---|---|---|---|
| Plain, full tree | 0.0550 | 0.0622 | 0.0556 |
| Rake | 0.0518 | 0.0505 | 0.0512 |
| ICM (payout units) | 0.0023 | 0.0024 | 0.0024 |
| Exact bunching | 0.0562 | 0.0557 | 0.0556 |
| 16-bit | 0.0592 | 0.0589 | 0.0622 |
| **Plain, after 1,500** | **0.00073** | **0.00075** | **0.00067** |

Low memory and compact keep only the last iterate, which swings between neighbouring iterations (3.6 to 15.0 on the CPU over iterations 118 to 122), so single checks are not compared there. "Both" runs on the CPU in these builds.

CUDA library tests: 29 pass, 1 fails, `gpu_cubecl_cuda_bunching_matches_the_cpu_kernel` (t^2 in the test), which `HANDOFF.md` lists as failing on main too. Among those that pass: `gpu_kernels_use_the_weight` (rows within 4e-5 of the CPU's) and the 3-way river under t^3 and t^4.

**Long solves on CUDA** (`averaging_bench gpu 3000`, `../gpu_cloud_averaging_default`): wide ranges, 2 pots behind, 33 / 75 % bets (full menu: four sizes, two raises). Each cell is t^2 / t^4; exploitability by the CPU's best response, % of the pot:

| Turn | Storage | To 0.3 %: CPU | GPU | To 0.1 %: CPU | GPU | After 3,000: CPU | GPU |
|---|---|---|---|---|---|---|---|
| Kh7d2c5s | f32 | 120 / 110 | 120 / 110 | 215 / 195 | 210 / 195 | 0.0009 / 0.0009 | 0.0009 / 0.0009 |
| Kh7d2c5s | 16-bit | 120 / 110 | 120 / 110 | 210 / 190 | 210 / 190 | 0.0011 / 0.0011 | 0.0012 / 0.0011 |
| QsJs7d8c | f32 | 90 / 80 | 90 / 80 | 160 / 150 | 160 / 145 | 0.0006 / 0.0007 | 0.0006 / 0.0007 |
| QsJs7d8c | 16-bit | 90 / 80 | 85 / 80 | 160 / 150 | 160 / 150 | 0.0008 / 0.0008 | 0.0008 / 0.0008 |
| 9s7s4s2s | f32 | 115 / 105 | 120 / 105 | 205 / 180 | 205 / 180 | 0.0037 / 0.0022 | 0.0043 / 0.0025 |
| 9s7s4s2s | 16-bit | 115 / 105 | 115 / 100 | 285 / 255 | 195 / 170 | 0.0016 / 0.0016 | 0.0127 / 0.0059 |
| KhKd7c7s | f32 | 105 / 95 | 105 / 95 | 190 / 185 | 190 / 180 | 0.0011 / 0.0013 | 0.0009 / 0.0009 |
| KhKd7c7s | 16-bit | 120 / 115 | 115 / 110 | 215 / 205 | 215 / 205 | 0.0014 / 0.0013 | 0.0012 / 0.0012 |
| Kh7d2c5s, full menu | f32 | 145 / 135 | 130 / 115 | 265 / 250 | 500 / 400 | 0.0017 / 0.0017 | 0.0023 / 0.0025 |
| Kh7d2c5s, full menu | 16-bit | 125 / 120 | 165 / 145 | 400 / 400 | 290 / 265 | 0.0027 / 0.0023 | 0.0023 / 0.0023 |

On the GPU t^4 never needed more iterations than t^2 here, and long solves end as low. The monotone turn in 16 bits ends higher on the GPU than on the CPU under both weights. The seconds in the file do not compare the weights: t^2 ran first and paid for compiling the kernel.
Covered: a dry, a two-tone, a monotone and a paired turn at one depth. Three pods, $0.20 in all (the first failed to build, the second had a slow network).

## Goldens

In a commit of their own. Every solve that moved starts on the turn; flops, rivers, 3-way solves and reports did not move.

| Golden | Solve | Before | After |
|---|---|---|---|
| `postflop_save_load`, `postflop_solve_node` | Ks7s2h5h, a fixed 80 iterations | 0.051 % of the pot | 0.031 % |
| `study_modes`, Fast | Ks9d5c2h, 40 iterations | 1.46 % | 1.23 % |
| `study_modes`, Default (target 0.5 %) | the same | 77 iterations | 62 iterations, 0.49 % |

Game values move by at most 0.06 % of the pot, strategies on the played lines by up to 1.4 points in the first solve and 9.4 in the second (a looser one). Changes of up to 45 points and large EVs are in decisions that are reached under 0.4 % of the time.
`ops_json` holds the new text of `cfr_variant`. `postflop_report`, recorded again, differs in key order only and its test passes as it is: left alone (`theta-cloud-fixes-1223` settles that order).

## Checks

- Clippy (CPU and CubeCL builds): no warning on a line this branch adds.
- check-arch, secret-scan, path-scan: clean.
- Full CPU workspace suite: 1,764 passed, 0 failed, 33 skipped; doctests pass.
- CubeCL library tests on software Vulkan (`gpu`, `averaging`, `each_device`): 70 passed, 1 failed, 1 ignored. The failure, `realize::tests::gpu_flop_solve_matches_the_cpu` (a flop, t^2), is the same alone on main 4dbf27194 with the same message ("The bytes were never written"): the driver cannot allocate one large buffer.
- check-docs passes and `operations.md` is what the release build prints.
- **On the merge with main 6b9cdc1f** (the merge train of 2026-12-24): full CPU suite 1,815 passed, 0 failed, 34 skipped; doctests; `turn_default_weight` on software Vulkan 3 of 3; averaging, CubeCL, nodelock and 3-way library tests on Vulkan 48 of 48; clippy (no warning on a line of this
  branch), check-arch, check-docs, both scans. Main brought a new CPU river walk (`river.rs`): it takes the weight as the old one does, and the turn goldens recorded before the merge pass unchanged. `ops_json` was recorded again for its text. CUDA was not run again on the merge.

## Not checked

- Metal: `MAC_CHECKS.md` item 11.
- Play's turn re-solves under t^4, 3-way flops, flops with full menus.

## Averages that get worse again (the late-jump study)

Raised by the coordinating session while this review was open; measured on branch `theta-late-jumps` (first report, 2026-12-24 08:55 UTC, not reviewed here). 128 turns, 32 boards of eight types, 12 to 97 bb behind, chip EV:

- **To a target, on the solver's own checks and with every jump counted**, t^4 needs 0.90 / 0.88 / 0.93 / 0.95 times t^2's iterations at 0.5 / 0.3 / 0.1 / 0.05 % (geometric means) and is over 10 % slower on 1 / 0 / 1 / 1 of 128. The rule this default was chosen by holds there too.
- **At the same iteration**, recomputed here from that study's raw traces (`same_iteration.py`), t^4 is the more accurate on most turns:

| Iterations | Turns where both still run | t^4 lower | Median, t^4 / t^2 | Worst |
|---|---|---|---|---|
| 100 | 128 | 128 | 0.82 | 0.97 |
| 200 | 128 | 126 | 0.84 | 1.13 |
| 300 | 127 | 122 | 0.87 | 1.52 |
| 400 | 113 | 100 | 0.90 | 1.51 |
| 600 | 86 | 75 | 0.92 | 1.12 |
| 1,000 | 41 | 28 | 0.95 | 1.44 |

  Traces end at 0.02 % of the pot. Of the 44,435 common stops from 100 on, t^4 is clearly worse (1.25x and 0.02 % of the pot) at 398, on 14 turns, and t^2 at 5,735, on 96 turns.
- **It has more late jumps**: on 13 of 96 new turns against 6 with t^2 (all 6 among the 13, p = 0.016); the largest rises from 0.10 to 0.96 % of the pot, against 0.11 to 0.63 %. A jump is measured against the solve's own best, which is lower with t^4: that is how both can hold.
- A solve that reaches its target stops at a measured strategy; the iteration cap, `time_limit` or a cancel can stop inside a jump under either weight, and the number reported is then the one there.

**Corrected 2026-12-24 10:30 UTC.** Commits a840c24cb to 8581b0392 said that t^2 is the better choice for a fixed number of iterations. That was read off the jump counts and is wrong; the second reader (session_01NocKKJxbhXN96JfuPmsdCs, reading 8581b0392) found it.

Our own 551 and 278 turns keep only the first check at or below each target, so they can neither show nor rule out such rises. "On the solver's own checks" above assumed none after the first crossing; the study's figures, which do count them, agree with it.
README, USAGE and the paper now say both. Whether the default goes in with this known is the decision READY waits for.
