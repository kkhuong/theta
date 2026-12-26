# Landing the zero-reach fix (2026-12-23)

Branch `theta-cloud-zero-reach-land-1223`, from origin/main (0cc292bc). Settings: fast-test profile, Linux x86-64, 4
cores; ante structure of each case as the golden cases define it (no solver setting changed).

## What merged

- `theta-zero-reach-fix` (2-player CFR walks update the traverser's own decisions below nodes the opponent no longer
  reaches; results/b200_stall_2026-12-23, results/zero_reach_fix_2026-12-23).
- `theta-multiway-zero-reach` (the same fix for the 3-way solver on CPU, Metal and CubeCL, including its two approved
  test changes: `multiway_correctness::isomorphism_same_values` at 12 iterations, and the low-memory `check_twins`
  bar against the CPU's own spread; its `postflop_multiway` golden re-record, commit 62c095d, kept as it is).
  results/multiway_zero_reach_2026-12-23.
- `theta-quality-zero-reach` (the quality-suite A/B and the new b200 stall spot). results/quality_zero_reach_2026-12-23.
- No merge conflicts. No other test relaxed.

## Goldens traced (13 `golden_api` cases)

Method: the merged tree fails exactly these 13 cases (plus `postflop_multiway`, already re-recorded by the 3-way
branch). The same tree with only `crates/theta-postflop/src` checked out at origin/main matches **all 13 old goldens
again** (only `postflop_multiway` differs, as the 3-way re-record predicts). So each difference comes from the fix.
Each was re-recorded in its own commit (f472fa0a). One line each:

- `my_hands`: C-bet flop solve frequency 37.0 % to 37.9 %; reason texts move by up to 0.26 bb (the hero's spot is solved by the 2-player solver).
- `my_hands_icm`: the same spot with ICM; the hero hand's bet mix 27.4 % to 21.3 % and the EVs of its actions move most (largest: a low-frequency action's EV, -93 to -206 chips of ICM value): a single-hand mixed spot that the frozen strategy sums had left unsettled; a `who` breakdown key appears or disappears with the new mix.
- `play_session`: Theta's own postflop decisions re-solved; action frequencies move by under one point (fold 95.9 % to 95.1 %), movement figures by up to 2 pp, grid hashes change.
- `play_tournament`: the river median exploitability figure 5.98 % to 5.52 % (lower, as the fix predicts).
- `postflop_auto_sizing`: EVs move by up to 2.4e-5 chips (grid action EVs only).
- `postflop_patterns`: pattern percentages move by about a point; two pattern lines swap order (equal-ranked scores 0.72 and 0.19 trade places) so their text fields differ.
- `postflop_raise_levels`: numbers move by up to 6e-7.
- `postflop_report`: root movement figures move by up to 1.8 pp and the in-short lines' percentages by one point.
- `postflop_report_settle_off`: one EV moves by 1e-8.
- `postflop_save_load`: game values move by 2e-4 chips; saved file sizes change (180,630 to 174,380 bytes), because the compact save stores sums that are no longer frozen at zero; grid EVs at low-reach nodes move by up to 2.8.
- `postflop_solve_node`: root game value 82.9125 to 82.9126; per-hand EVs at deeper nodes move by up to 1.3 chips.
- `postflop_turn_cards`: OOP EV 8.896 to 8.902; per-turn-card EVs move by up to 0.45.
- `study_modes`: exploitability figures move by up to 0.007 % of the pot; EVs by 5e-4.

The largest single moves are EVs of low-frequency actions or of hands at nodes the opponent rarely reaches, which is
where the old frozen sums were wrong. No case changed in structure beyond the keys and orderings noted above.

## Accuracy

No default solve missed its exploitability target within its cap because of the fix: the quality suite (Mac A/B,
results/quality_zero_reach_2026-12-23) reaches every spot's target (the stall spot 6.71 % to 0.20 %), and the CPU suites
pass. **No iteration cap was raised**; no target or tolerance changed; no test iterations cut.

## Quality baseline

`results/quality_suite/baseline-macos-aarch64.json` re-recorded (own commit) from the fix build's Mac A/B run (48 spots
plus the new `3bp_co_btn_Ts8c4d_b80_b200`). The 4 preflop flags on base come from earlier preflop merges, not the fix
(results/quality_zero_reach_2026-12-23). `3way_turn_Kh7d2c5s` and `3way_river_Kh7d2c5s9h` keep their 2026-12-22 entries
(unfixed 3-way solver): they need a Mac re-run with the 3-way fix.

## Tests

- `cargo test --profile fast-test -p theta-postflop -p theta-api -p theta-preflop --no-fail-fast`: all pass except
  `golden_api` shard 0 (`models_vault`: the `sqlite3` program was missing in the container); after installing it,
  `golden_api` passes 6 of 6.
- `scripts/pre-ci.sh`: see below.
- Not run here: Metal (no Mac); the Metal checks stay owed. CubeCL on NVIDIA not run in this task.

## Independent review (owner's rule, 2026-12-23)

A separate review agent that did not write the code read the whole source diff (origin/main to this branch's merge of
the three branches) at commit 8aa27245. Findings: no confirmed bug. It checked that the CPU walks (fast, reference,
variants, rnr_walk, gpu_split, multiway) apply one rule (a subtree is skipped only when neither player has reach; the
traverser's regret discount and strategy-sum update run once per node), that nodelocked rows still learn, and that the
Metal and CubeCL kernels match the CPU rule (by reading: Metal cannot be built here and the CubeCL feature could not
be fetched offline; those checks stay owed, Metal on the Mac). `cargo check -p theta-postflop --tests --examples`
gave no errors or warnings; the new zero-reach tests pass. Observations, none a bug: the two approved test
relaxations (above) are looser than before; the walks do more work per iteration (they descend into opponent-dead
subtrees when the traverser still has reach); `zero_opponent_reach.rs` `step()` has two match arms with the same body;
one long comment in `gpu_multiway_check.rs`. rustfmt reports diffs in the touched postflop files, as it already
did on origin/main for the same files (pre-ci: warning only).

## NOT LANDED: public CI on ci/zr-72669e40 (split of 8aa27245's successor, run 51415997342)

Phase 2 found real failures, so nothing was pushed to either main. Base (mirror main 459aee49) had passed the same
`gpu cubecl` jobs twice (runs 51324799647, 51365190541).

1. `gpu / gpu cubecl linux-lavapipe`: `gpu_cubecl_wgsl_bunching_matches_the_cpu_kernel` fails: board Ks 7d 2c 5h, dead-card
   rivers on ("li true"): CubeCL exploitability 0.771 % against the CPU's 0.412 % of the pot (EV 47.354 vs 47.363). The
   CubeCL kernel with the zero-reach change (`gpu_cubecl.rs` `visit` and `walk`: a second `any_reach(rt)` when the
   opponent has no reach) converges worse than the CPU on the bunching tree.
2. `gpu / gpu cubecl windows-warp`: the same bunching test ("units 6 gave other bits") and
   `gpu_cubecl_wgsl_chunked_copies_keep_every_bit` ("river li: chunk Some(148) changed the bits"): the answers now depend on
   how the walk is cut into units or chunks, which they must not. These two are bit-equality tests, not tolerances.
3. `test linux-aarch64 3/3`: `theta-cli` `golden_cli` case `postflop_solve_json` differs (line 6). A golden the local
   run did not cover (only theta-postflop, theta-api, theta-preflop were run). Probably the fix's expected numeric
   change like the 13 golden_api cases, but not yet traced with the revert method.
4. macOS arm64 test shards cancelled (runner shortage, not failures). Other jobs: see the run page.

Not fixed here: items 1 and 2 are in GPU kernel code that cannot be run in this session (no GPU, no lavapipe), and the
review by reading did not find them. Next steps: reproduce item 1 on a pod or with lavapipe, check the second
`any_reach` call in the CubeCL `visit` / `walk` (flag rotation, barrier placement) and the unit / chunk cut handling
for subtrees now walked without opponent reach; trace and re-record `golden_cli postflop_solve_json` (and run
`cargo test -p theta-cli` for any other CLI golden); then repeat phase 2.

## After the failed run: what the failures were (branch theta-zero-reach-cubecl-fix)

Run on Linux with lavapipe (Mesa's software Vulkan), where item 1 reproduces to the last digit.

1. **The bunching test on lavapipe was the test, not the kernel.** The line above reads the numbers the wrong way round: the
   test prints the CPU first, so the CPU ended at 0.771 and CubeCL at 0.412. The spot (Ks 7d 2c 5h, last iterate, no strategy
   sums) is decided by rounding from about iteration 20. Exploitability in chips of a 100-chip pot, no ante:

   | iteration | CubeCL | CPU | CPU, pot moved by +1e-6, -1e-6, +3e-6, +1e-5 of itself |
   |---|---|---|---|
   | 5 | 28.3087 | 28.3088 | 28.3088, 28.3089, 28.3087, 28.3084 |
   | 10 | 9.2594 | 9.2598 | 9.2597, 9.2599, 9.2596, 9.2589 |
   | 20 | 4.243 | 4.258 | 4.258, 4.258, 4.246, 4.299 |
   | 40 | 1.467 | 1.104 | 1.154, 1.111, 1.316, 2.032 |
   | 60 | 1.094 | 7.003 | 0.492, 7.424, 0.628, 0.794 |
   | 80 | 0.412 | 0.771 | 0.256, 0.807, 0.250, 0.333 |
   | 100 | 0.256 | 0.333 | 0.184, 0.296, 0.170, 0.218 |

   The test now compares this one case at iteration 10 with a bar of 0.01 (it was 80 iterations and 0.2 plus a tenth of the
   exploitability). The other three cases keep their 80 iterations and bars.
2. **The bit differences on Windows WARP are not explained yet.** They do not reproduce on lavapipe. The fix had put a second
   `any_reach` (a workgroup barrier) inside a condition; it is one check of both players' reach now, with the barriers in
   the places they had before the fix and the same answers. Whether that was the cause only a WARP run can tell.
3. `golden_cli postflop_solve_json` re-recorded in its own commit. The old file held the stall itself: 200 iterations,
   6.01 % of the pot, not converged. Now 20 iterations, 0.075 %, converged.

## Second independent review (branch theta-zero-reach-cubecl-fix at edc89c70f)

Verdict: ready for public CI, no high or medium findings. What it added:

- **The WARP chunk failure cannot come from what the fix computes.** The "river li" spot of the chunk test has no node that the
  opponent stops reaching while the traverser goes on (counted on the CPU over 20 iterations: 0 inner nodes, 0 terminals), so the
  second `any_reach` never ran there. What was left of the fix on that spot is a larger kernel. The likeliest cause is that WARP
  compiles that kernel wrongly (inferred: the generated HLSL was not read).
- The bunching river does have such nodes (3 inner, 20 terminals). With the old rule put back in the unit's cut loop only, lavapipe
  gives WARP's message ("units 6 gave other bits") with units 1 and 48 still equal.
- The iteration-10 comparison catches the old rule: 9.2930 against 9.2598 (bar 0.01; the healthy gap is 0.0004). At 80 iterations
  the old rule's gap and the healthy kernel's are about the same size.
- The failure on WARP comes and goes, so two green runs are wanted before trusting it.

Its four low findings are fixed: the bit tests say how many words differ and by how much; the early case has a tight bar per hand;
two descriptions of the old rule are corrected; this section.

## Landed (2026-12-23, about 23:50 UTC)

Public CI run 51447348854 on the split 61deea219 is green on every platform (two macOS arm64 jobs were re-run because GitHub
never gave them a machine), and so is the separate GPU run 51444902635: two green runs on Windows WARP, as the second review
asked. Both mains were fast-forwarded: the monorepo to 2359bb3fa, the public mirror to 61deea219. Still owed: the Metal checks
on a Mac.
