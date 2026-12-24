# Check timing: fewer exploitability checks, the same stopping check (2026-12-22, branch theta-check-timing)

The owner approved smarter timing of exploitability checks, so solves spend less time checking and reach the
same accuracy target sooner. The idea comes from GTOpen 1.64.1 (PR #283 "Smarter timing of accuracy checks", merge
c71a56142, `crates/solver/src/check_plan.rs`, Apache-2.0). We read their design for ideas only. Theta's code is its own
(`theta-postflop/src/check_timing.rs`); no code was copied.

## What changed

- **`theta_postflop::check_timing`** (`CheckPlan`, `CheckTiming`). theta-study's solve loop (`run_solver_loop`: every
  `postflop_solve`, CPU 16-bit, CPU f32, Metal/CubeCL GPU) still iterates in the plain spacing's chunks (a quarter of the
  iterations done, 10 to 50). After each check the plan fits a Theil–Sen line (convergence.rs's `theil_sen`)
  through the recent checks, in log exploitability against log iteration: the latest check plus those at ≥ 40 % of its
  iteration, at least 3. It anchors the line at the latest check and predicts the iteration t* where the target is
  met. The next check goes 55 % of the way to t*, capped at as many iterations again as done and at 6 chunks ahead.
  The check falls on the last chunk boundary at or before that point. With no clear downward trend (fewer than 3
  checks, slope flatter than −0.25, a rise) every chunk is a check, as before.
- **Accuracy is unchanged by construction.** Every check is a chunk boundary that the plain spacing also checks, and
  a solve stops only at a check that meets the target. So it never stops earlier than before. It stops at the same
  check, or a later one if the trend promised more time than the solve needed. In every A/B run and every replay below it
  stopped at **the same iteration, with the same final exploitability**.
- **Forced checks**: the iteration limit, the clock running out (time_limit), a cancel, and every check while the spike
  guard extends a solve. With the spike guard on (last-iterate modes: low_memory, compact), every chunk in the last
  quarter of the iteration or time limit is a check, so the guard has its dense reference checks at the limit. If a
  solve stops between checks (a cancel racing the chunk end), the answer's numbers are computed after the loop.
- **GPU**: a chunk that is not a check leaves the rows on the GPU. `Engine::gpu_iterate(.., sync)` skips
  `sync_strategy_sums` (the copy back for the CPU's f64 best response) and parking. `gpu_sync` copies at a check that
  the plan did not foresee (a cancel or the clock). The audit test `chunks_give_the_same_bits_as_one_run` gained a
  plan with skipped syncs: bit-identical on breadth-first and subtree, f32 / low_memory / compact / reduced. `both`
  (CPU+GPU split) still syncs every chunk.
- **Kept today's spacing**: a call's own `check_every`, the settled-root check (`settle`, whose window needs every
  check; so the app's Sims solves, `settle: "early"`, `postflop_report` and Play are unchanged), the new option
  `check_timing: "fixed"`, or `THETA_CHECK_TIMING=fixed` (A/B, goldens).
- Not changed: `Game::solve_with` (a fixed `every` given by its callers), the multiway loop (`multiway/run.rs`, a
  fixed `every`), `realize.rs` (leaf-net data, `CHECK_EVERY` 20; its labels' runs stay comparable). These are follow-ups.
- Parameters: REACH 0.55, STRETCH 1.0 and MOST_STEPS 6 were chosen by replaying the plan on the recorded checks of nine
  flop solves (`results/settled_root_2026-12-18/traces`, targets 0.5 / 0.22 / 0.1 / 0.05 %; 27 solve-target pairs
  inside the traces). With these values, 366 checks became 229 (−37 %), and all 27 stopped at the same iteration. A REACH of
  0.65 already stopped one solve 150 iterations later. GTOpen's own values (0.85, 0.5x, 4 steps) left out few checks on
  theta's grid (347 of 366).

## A/B

`crates/theta-api/examples/check_timing_ab.rs` (release, `--features gpu`), driven by `ab.sn`. Each case runs
`THETA_CHECK_TIMING=fixed` then `predict` (alternating which goes first), each a fresh process, `THETA_TUNE=off`,
`THETA_CACHE=off`, all cores, under `scripts/bench.sh lock`. **The machine was loaded** (other agents' builds; load
average 40-65 during 23:05-23:30), so the walls of the small cases are noisy. The checks, stopping iterations and
exploitability are exact and do not depend on load. Spots: `spots.sn` (the four flops of results/flop_target_2026-12-20 and
a turn and river on the SRP K72 line). **Ante structure**: GTO Wizard library structure, 0.125bb ante from every
player, from the stack (40.125bb stacks, 1bb dead); BTN opens 2.3bb, BB calls (SRP, pot 6.1, 37.7 behind) or 3-bets
9.2bb (3BP); ranges and sizes of the built-in pack mtt-40bb. Paths: `cpu16` (CPU, storage 16bit), `cpu32` (CPU,
f32), `gpu` (Metal). Raw lines: `ab.jsonl` (with every check). Table: `snake table.sn ab.jsonl` (`table.md`).

"ms per check" is the loop's time outside iterating divided by the fixed run's checks (mostly the CPU's f64
best-response walk). On the GPU it also includes the device start, and the copy back is inside the iterating time,
so the GPU's saving is larger than its "ms per check" × checks saved suggests.

| spot | target % | path | wall s fixed → predict | change | checks | stop iteration | final expl. % | ms per check (fixed) |
|---|---|---|---|---|---|---|---|---|
| srp_k72r_river | 0.5 | cpu16 | 0.09 → 0.08 | -8 % | 7 → 6 | 77 → 77 | 0.3611 → 0.3611 | 5 |
| srp_k72r_river | 0.5 | cpu32 | 0.11 → 0.12 | +14 % | 7 → 6 | 77 → 77 | 0.3159 → 0.3159 | 8 |
| srp_k72r_river | 0.5 | gpu | 0.44 → 0.12 (2+2 runs) | -72 % | 7 → 6 | 77 → 77 | 0.3159 → 0.3159 | 45 |
| srp_k72r_turn | 0.5 | cpu16 | 2.20 → 1.79 (2+2 runs) | -19 % | 9 → 7 | 120 → 120 | 0.3486 → 0.3486 | 37 |
| srp_k72r_turn | 0.5 | cpu32 | 1.94 → 1.89 (2+2 runs) | -2 % | 9 → 7 | 120 → 120 | 0.3540 → 0.3540 | 29 |
| srp_k72r_turn | 0.5 | gpu | 0.56 → 0.52 (3+3 runs) | -8 % | 9 → 7 | 120 → 120 | 0.3533 → 0.3533 | 26 |
| 3bp_a94r | 0.22 | gpu | 14.68 → 13.20 (2+2 runs) | -10 % | 7 → 6 | 77 → 77 | 0.1843 → 0.1843 | 634 |
| 3bp_a94r | 0.22 | cpu16 | 21.40 → 20.38 | -5 % | 7 → 6 | 77 → 77 | 0.1846 → 0.1846 | 433 |
| 3bp_a94r | 0.22 | cpu32 | 19.08 → 16.38 | -14 % | 7 → 6 | 77 → 77 | 0.1840 → 0.1840 | 525 |
| 3bp_a94r | 0.05 | gpu | 36.40 → 32.98 | -9 % | 10 → 7 | 150 → 150 | 0.0450 → 0.0450 | 953 |
| 3bp_a94r | 0.05 | cpu16 | 57.68 → 54.51 | -6 % | 10 → 7 | 150 → 150 | 0.0451 → 0.0451 | 726 |
| 3bp_a94r | 0.05 | cpu32 | 44.02 → 33.13 | -25 % | 10 → 7 | 150 → 150 | 0.0449 → 0.0449 | 529 |
| srp_k72r_turn | 0.05 | gpu | 1.47 → 1.58 (2+2 runs) | +7 % | 16 → 11 | 433 → 433 | 0.0444 → 0.0444 | 36 |
| srp_k72r_turn | 0.05 | cpu16 | 15.86 → 20.12 | +27 % | 16 → 11 | 433 → 433 | 0.0435 → 0.0435 | 92 |
| srp_k72r_turn | 0.05 | cpu32 | 13.84 → 17.39 | +26 % | 16 → 11 | 433 → 433 | 0.0444 → 0.0444 | 61 |
| srp_k72r_river | 0.05 | gpu | 0.28 → 0.28 | +3 % | 12 → 8 | 233 → 233 | 0.0470 → 0.0470 | 6 |
| srp_k72r_river | 0.05 | cpu16 | 0.27 → 0.18 | -35 % | 12 → 8 | 233 → 233 | 0.0489 → 0.0489 | 4 |
| srp_k72r_river | 0.05 | cpu32 | 0.17 → 0.16 | -2 % | 12 → 8 | 233 → 233 | 0.0470 → 0.0470 | 3 |
| srp_883r | 0.22 | gpu | 99.05 → 87.68 | -11 % | 12 → 9 | 233 → 233 | 0.1736 → 0.1736 | 954 |
| srp_t96tt | 0.22 | gpu | 114.83 → 100.19 | -13 % | 13 → 9 | 283 → 283 | 0.2013 → 0.2013 | 1857 |
| srp_k72r | 0.22 | gpu | 192.77 → 172.44 | -11 % | 14 → 11 | 333 → 333 | 0.2047 → 0.2047 | 1431 |

Reading:
- **Every run stopped at the same iteration with the same exploitability** (21 cases, 56 runs). Checks fell 14-33 %
  (7→6 on the shortest solves, 16→11 on the 433-iteration turn).
- **GPU flops: 10-13 % faster** (883 99→88 s, T96 115→100 s, K72 193→172 s, A94 0.22 % 14.7→13.2 s, 0.05 % 36→33 s). Each check
  there costs about 1-2 s (the copy back plus the CPU's best-response walk on a flop), and that cost goes away with each check left out.
- **CPU flops**: a check costs 0.4-0.7 s on the 3BP flop (16-bit, f32), against 0.1-0.4 s an iteration: −5 to −25 %
  measured on A94. The turn and river runs are seconds or less, so their walls are load noise (the turn 0.05 % CPU
  runs show +27 % while their check time fell 1.48→1.04 s and the iterations were the same). Their check counts
  fell as on the flops.
- The 0.05 % flop targets of SRP K72 / T96 / 883 (≈ 500-1300 iterations, several minutes each) were not timed
  tonight. On their recorded traces (the replay above) the plan leaves out about 40 % of the checks with the same stop.
  At 1-2 s a check on the GPU, that would be about 34 checks → about 21 on K72 (~1,330 iterations), roughly 15-25 s saved (an estimate, not measured).

## Tests

- `theta-postflop` `check_timing::tests`: power laws, a flattening and a steepening curve, three targets: the same
  stop, never earlier, every check on the grid, fewer checks. Env parsing, fixed timing, plateau, caps.
- `theta-postflop` `gpu::audit_tests::chunks_give_the_same_bits_as_one_run`: skipped syncs give the same bits.
- `theta-api` `tests/check_timing.rs`: predict vs fixed on a turn toy (f32, 16bit, Metal). Predicted checks are a subset
  of the fixed ones with equal exploitability, the stop is never earlier, own `check_every` and `fixed` check every chunk,
  the limit is a check, and a bad value is refused.
- `settled_root.rs` pins `check_timing: "fixed"` (it compares settle runs with plain runs check for check).
- Goldens: `postflop_raise_levels.json` lists 11 fewer checks over its solves (same stops, 233 and 96 iterations, the same answers), the ops schema gains `check_timing`
  (`ops_json.txt`, docs/operations.md regenerated).
