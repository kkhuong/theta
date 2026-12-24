# An independent, deliberately slow reference solver (2026-12-23, branch theta-reference-solver)

The zero-reach bug (CFR walks skipped the traverser's own decisions below nodes the opponent no longer reached) lived in
every walk, including the f64 "reference" walk, because they all shared one shortcut. This branch adds a reference that
shares none of the engine's walking code, and checks every fast walk and GPU twin against it.

Branch `theta-reference-solver`, from `origin/theta-multiway-zero-reach` (both zero-reach fixes), `origin/main` merged in
(2026-12-23). Code: `crates/theta-postflop/src/reference/`, example `examples/reference_check.rs`, GPU pod script
`scripts/gpu-cloud/reference_cubecl.sh`. No ante anywhere in these spots: every spot is postflop, the starting pot is dead money,
chip EV (stated per the project rule); rake only where a spot says so.

## Design: what is shared and what is not

Shared with the engine (the GAME DEFINITION, copied once by `RefGame::from_game` / `RefGame3::from_game`): the board, both (all
three) ranges' hand lists and weights, the betting tree as the engine built it (its decisions, actions, chance deals, and each
terminal's pot, investments and folds), rake, and the nodelocks. Nothing else crosses over. In particular a bug in the tree
builder (a wrong bet size, a missing action) is NOT caught: the reference plays the tree it is given. The strategies the checks
judge are read through the engine's public readers (`Game::strategy_at`, the 3-way `average_strategy`).

Written from scratch (no code copied from the fast walks, `vendor/GTOpen`, `../pie-rs`, `../hiros-rs`):

| piece | file | how |
|---|---|---|
| showdown | `naive_showdown.rs` | rank a 7-card hand by trying all 21 five-card subsets, each classified by counting ranks and suits; no tables |
| tree walk | `solve.rs`, `multi_solve.rs` | recursion over explicit nodes in a `Vec`; every compatible deal (one hand per player, no shared card) walks the WHOLE tree on every pass |
| storage | same | plain `Vec<f64>` per decision (`actions x hands`, action-major) for regrets and strategy sums |
| card removal | same | deals are enumerated with disjoint hands; a dealt turn/river card kills every deal that holds it; chance probability is `1 / (52 - board - 2 * players)` |
| CFR | same | alternating updates (player 0's pass, then 1's, each reading the other's updated strategy); variants `Vanilla` (plain CFR), `PlusLinear` (CFR+ with linear averaging), `Dcfr` (alpha 1.5, beta 0, gamma 2, the engine's default schedule written out again) |
| best response, EV, exploitability | same | exact best response: per hand of the responder, a recursion over the opponent's reach vector (the responder's information set is his hand and the node), max at his decisions (except nodelocked hands, which keep their row; `honour_locks=false` for the 3-way engine's convention, finding F1); exploitability `(BR0 + BR1 - EV0 - EV1) / 2` (2 players), per-player gains `BR - EV` (3 players) |
| payoff, 2 players | `game.rs` | fold: loser `-invested`, winner `pot + invested_of_loser - rake`; showdown: win `pot - rake + invested`, lose `-invested`, tie `(pot - rake) / 2` |
| payoff, 3 players | `multi.rs` | uncalled part of the biggest investment back; the pot cut in layers at the distinct investment levels (starting pot in the first), each layer to the best hand among the players who did not fold and paid it, ties split, odd units to the tied player who paid least; rake per layer |

Not used anywhere in the reference: pruning or skipping of any node for any reach (zero reach included), SIMD, `unsafe`,
isomorphism, dead-river merging, chance sampling. It is f64 throughout. Compiled only for tests (`cfg(test)`) and under the
cargo feature `reference` (the example); not in any release binary.

Cost: the reference is O(deals x nodes) per pass. The spots are small on purpose (rivers with 4-12 hands per player, turns with 4-9,
3-way rivers with 3-6): one pass of a 3-way river is milliseconds, a narrow turn a second.

## The checks

All in `reference/tests.rs` (CI-sized; plain `cargo test -p theta-postflop --lib reference::`, about 27 s on 4 threads after the build,
19 tests, 1 ignored) and `reference/gpu_tests.rs` (GPU kernels). Heavier sweeps: `examples/reference_check.rs`.

**a. Exploitability agreement.** For random small spots (seeded: river or turn, random board, 4-12 random combos per player with weights 1,
0.5, 0.25, random bet menus, raise sizes, cap, stacks from 0.6 to 2.5 pots, all-in on or off, rake in a quarter of them) each walk solves
until the engine's own exploitability is under the target (or its iteration cap), then the reference computes the exploitability of the
strategy it produced.

- It must equal the engine's own f64 exploitability (`Game::exploitability`) and EVs: bar `2e-6 x pot` (they read the same f32 strategy;
  measured worst over 534 runs: 1.6e-4 chips on pots of 60-140, i.e. 1.6e-6 of the pot).
- It must equal the engine's f32 `exploitability_fast`: the documented f32 bar `1e-3 x pot` (measured worst 1.8e-4 chips).
- It must reach the target: 0.2 % of the pot on rivers, 0.5 % on turns (0.1 % on the nodelock repro), else the strategy is wrong however
  the engine's own reader reads it (this is the check that fails when the engine's walk and its reader agree on a stale strategy).
- Walks: `fast::walk` (default DCFR), the f64 reference walk `iterate_reference` (it ignores per-hand strategy locks, F2, so the repro, narrow and heavy-sweep
  families run it on unlocked spots only),
  the fast DCFR on the isomorphic build, `walk_k` with the variants Linear, DCFR+, PCFR+ (heavy sweep: PDCFR+ too).
- Spot families that make a line one player's whole range has left (zero reach): a nodelock that folds every hand of one player at a
  decision facing a bet (at the start or after 10 iterations); the first decision locked to a mixed row that bets big (before or after 10
  iterations); the exact repro of `tests/nodelock_unreached.rs` (Ks7d2c4h, pot 4,400, 3,000 behind, cap 2, b66 and all-in, locked row
  at `r:0`); and narrow low-SPR turns with a locked first decision (the repro's family, random boards and ranges).
- 3 players (`checks3.rs`): the 3-way solver's algorithms Dcfr, CFR+, Linear, Vanilla, DCFR+, PCFR+ (and DCFR/Linear/CFR+/Vanilla on both
  showdown kinds Fast and General), rivers and turns, with locked big bets; the zero-reach river of `results/multiway_zero_reach_2026-12-23`
  (free and with the first decision locked to check after one iteration). Bar `2e-4 x pot` (the 3-way engine is f32 end to end; measured
  worst: below the 1e-3 of the printed digits), target 1 % of the pot (2 % turns and locked spots).

**b. Value agreement.** The game values at the engine's solved strategy and at the reference's own converged solve (CFR+ with linear averaging,
f64) agree within the sum of the two exploitabilities (each player's value is within one exploitability of the game value):
`checks::value_agreement`, 3 spots in the CI test, 10 in the sweep (e.g. values 49.524 / 7.476 against 49.529 / 7.471 with
exploitabilities 0.037 + 0.029).

**c. Step agreement.** Where a fast path can run the same algorithm: 2 players, the engine's DCFR (`fast::walk` and the f64 walk) against the
reference's `Dcfr`; 3 players, the engine's `Algorithm::Vanilla` (plain CFR) and `Dcfr` against the reference's `Vanilla` and `Dcfr`.
Iteration by iteration: before every iteration the reference takes over the engine's regrets and strategy sums, both run the iteration, the new
regrets and sums are compared. Why from the engine's state and not from the start: an exact tie (a regret that is 0 in f64 and a rounding error in
f32, e.g. `4e-14` against `-1.2e-4`) is broken the other way by f32 regret matching, and a free-running comparison then diverges for a reason that
is not a bug (measured on 3-way seed 2: a 0.5 / 0.5 strategy against a pure one at one hand). Measured over 30 / 25 iterations on 6 / 4 spots:
regrets within `1e-4` (relative to 1 + |regret|; the 3-way floor is 1 + 1 % of the pot because f32 adds values of the size of the pot) and strategy sums
within `1e-7`; bars `3e-4` and `1e-5`. Compared only where the reference's pass touched the entry: the engine skips a subtree that NEITHER player reaches
(documented in `fast::zero_opponent`) and so does not discount its rows, the reference discounts them (this changes only how much later iterations weigh in
those rows, not any regret match). Not comparable step by step: the other CFR variants of the engine (PCFR+ and the predictive family have no plain
counterpart here), Metal and CubeCL (f32 sums in a different order; judged by a and b instead).

**d. Mutation checks.** `mutations/*.patch` reintroduce a bug locally (never committed to the engine); `mutations/run.sh` applies each one, runs the
CI-sized tests, and restores the tree. Result of `mutations/last_run.txt`, all 7 CAUGHT:

| mutation | what | caught by |
|---|---|---|
| m1 | the zero-reach shortcut is back in `fast::walk` (`zero_opponent` returns at once) | step agreement; the nodelock repro (2.92 % of the pot, the 128.7 chips of the fix's README, read independently as 128.68); narrow low-SPR locked turns (seeds 8 and 11 of `narrow_low_spr_turns_with_a_locked_first_decision`: 2.5 and 2.6 % of the pot after 1500 iterations, 3.6 % on seed 12) |
| m2 | the same in `walk_k` (the variants) | the nodelock repro; narrow low-SPR locked turns |
| m3 | the same in the f64 walk (`solver::cfr`) | step agreement (the f64 walk is not run on the nodelock repro or the narrow turns) |
| m4 | a wrong card-removal term: `fold_into` drops the "same combo of the opponent" add-back | step agreement; the nodelock repro; narrow turns |
| m5 | the zero-reach shortcut is back in the 3-way solver (`multiway/solver.rs` `cfr`) | random 3-way rivers; step agreement; the zero-reach river; 3-way turns |
| m6 | a wrong chance weight in the 3-way solver (`1 / (cards left + 1)`) | 3-way turns |
| m7 | the uncalled part of the biggest bet is not returned in the 3-way payoff | five of the 3-way tests |

The old walk's 3-way stall (0.66 % of the pot at 400 iterations, `results/multiway_zero_reach_2026-12-23`) is reproduced by m5 on
`the_multiway_zero_reach_river_converges` (target 0.15 % of the pot per player).

## Results per path

CPU (heavy sweep, `examples/reference_check.rs`, `--fast-test` build, 4 vCPU):

| sweep | runs | failures | time | worst reference-vs-engine difference |
|---|---|---|---|---|
| 2 players, seeds 1-12, families river / turn / narrow / repro / values, 7 walks | 534 spot-walks + 10 value checks | 0 | 63 s | 1.6e-4 chips (f64), 1.8e-4 (f32); worst exploitability reached 0.20 % of the pot |
| 3 players, seeds 1-8, rivers, locked rivers, turns, 6 algorithms x 2 showdown kinds | 288 | 0 | 119 s | below 1e-3 chips of 10-30 chip pots (digits printed) |

Raw logs: `heavy_sweep_seeds_1-12.txt`, `heavy_sweep_3way_seeds_1-8.txt`.
To reproduce: `cargo run -p theta-postflop --profile fast-test --features reference --example reference_check -- --family all --from 1 --to 12`
(`--family river|turn|narrow|repro|three|values|all`, `--target 0.002`).

| path | status |
|---|---|
| `fast::walk` DCFR, f64 walk, isomorphic build, `walk_k` Linear / DCFR+ / PCFR+ / PDCFR+ | agrees, reaches target (all families, locked and emptied lines included) |
| 3-way CPU solver (Dcfr, CFR+, Linear, Vanilla, DCFR+, PCFR+; Fast and General showdown) | agrees, reaches target; finding F1 (locks) |
| CubeCL on lavapipe (software Vulkan, this session: Mesa 25.2.8 llvmpipe), 2 players | 7 spots x 300 iterations: the reference's exploitability of the GPU's strategy equals the engine's to 1e-4 chips (e.g. 0.11022 against 0.11029 on the nodelock repro, 0.0025 % of the pot) and every spot is within 0.014 % of the pot; the zero-reach spots included (log: `gpu_lavapipe.txt`) |
| CubeCL on lavapipe, 3 players | SKIPPED by the engine: the 3-way solver's double-float probe refuses the wgpu device's compiler ("the device's compiler breaks double-float sums"), so no 3-way solve runs there (the router never sends one); the 3-way CubeCL is checked on CUDA below |
| CubeCL on NVIDIA L4 (Runpod, secure cloud, driver 595.112.07, commit = mirror 459aee498f36 + this branch's patch; `results/reference_solver_cloud_2026-12-23_nvidia_l4`), 2 players | CUDA runtime and wgpu-over-Vulkan runtime, 7 spots x 300 iterations each: reference exploitability = engine's f64 reading = engine's f32 reading to 1e-4 chips on every spot (CUDA: 0.11601 / 0.11607 / 0.11605 on the nodelock repro, 0.15304 / 0.15311 / 0.15317 on the narrow low-SPR turn; Vulkan 0.11703 / 0.11708 / 0.11709), every spot within 0.014 % of the pot, the zero-reach spots included. 9.4 s (CUDA) and 10.3 s (Vulkan) for the 7 spots |
| CubeCL CUDA on NVIDIA L4, 3 players | 3 spots x 400 iterations (Dcfr, Fast evaluator): the reference's per-player gains equal the engine's to the printed 3 digits (e.g. river 1 pot 30: `[0.019, 0.210, 0.293]` both; zero-reach river pot 10: `[0.188, 0.071, 0.115]` both), all under 0.03 % of the pot. The 4th spot (first decision locked to check) is REFUSED by the GPU solver ("node locks run on the CPU: the 3-way GPU kernel has no locks yet"), so the GPU twin of F1 cannot be checked. The wgpu/Vulkan runtime is refused by the 3-way solver's double-float probe on the L4 too |
| Metal (2 players: breadth-first and subtree; 3 players) | PENDING on the Mac: Metal is not in the cloud. Command below |

### The command for the Mac (Metal, and CubeCL on Metal)

```
cd ~/Code/theta
THETA_GPU_TEST=1 cargo test -p theta-postflop --profile fast-test --features gpu,reference --lib reference::gpu_tests -- --nocapture --test-threads 1
# CubeCL's native Metal runtime as well:
THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=metal cargo test -p theta-postflop --profile fast-test --features gpu-cubecl,gpu-cubecl-metal,reference --lib reference::gpu_tests -- --nocapture --test-threads 1
```

`every_gpu_kernel_against_the_reference` runs the metal breadth-first and subtree kernels (2 players); `every_3way_gpu_kernel_against_the_reference` the
3-way Metal solver. Each prints, per spot and kernel, the reference's exploitability, the engine's two readings and the percentage of the pot. It must say
`ok`: the three numbers within `2e-6` / `1e-3` of the pot and the reference exploitability within the printed target.

## Findings (bugs and oddities in the engine, not fixed here)

**F1. The 3-way best response ignores nodelocks (inconsistent with the heads-up engine; ignored failing test).** `multiway/solver.rs` `values` in
`Mode::Best` takes the max over every action at a locked hand's decision, so a locked player's gain counts the deviation from his own lock (the
heads-up engine's best response honours locks since 2026-12-22, `solver::values`). Repro: the zero-reach river of `results/multiway_zero_reach_2026-12-23` (Ks7d2c9h4s, pot 10, 40 behind each, one 75 % bet or all-in, cap 1)
with player 0's first decision locked to check after one iteration, DCFR for 400 iterations: engine gain for player 0 = 240.5 units (24 % of the pot);
the reference, which lets locked hands keep their row, reads 0.005. Consequences: `Game::exploitability` and the run loop's `max_gain` never fall
under that number on a locked 3-way game (a plan with `stop_at_target` runs to its cap), and Metal / CubeCL twins copy the convention. Test:
`reference::tests::three::the_3way_best_response_honours_nodelocks` (`#[ignore]`, fails today with that message; run with `-- --ignored`). Not fixed:
the fix touches the CPU walk and both GPU twins and changes numbers recorded in the zero-reach results, which is not small. The reference
supports both conventions (`honour_locks`), and the agreement checks accept either until the fix is in.

**F2. `Game::iterate_reference` (the f64 walk) ignores per-hand strategy locks.** Its regret match is the unlocked one; the lock only sets the strategy sums. On
a locked spot it plays something else than the lock and its exploitability reads negative (e.g. -6.74 chips on a river with a locked mixed row) because the
best response cannot deviate where the readers think it is locked. Not a regression and probably by design ("kept as the reference the fast kernel is checked
against" for unlocked games); listed because the nodelock checks above therefore skip it. No test.

**Not bugs, measured:** (i) f32 tie-breaking (above). (ii) The step comparison excludes decisions nobody reaches (documented in `fast::zero_opponent`).
(iii) The 3-way engine pays the odd unit of a split layer by its own rule; the reference's rule (the tied player who paid least, then the highest seat)
agreed on every end state and every weak order of the 24 terminals of the test tree (`PayoffModel::table` against `RefGame3::values_with`, checked once
by hand, 0 differences; not kept as a test).

## What is NOT checked

Compressed (16-bit) and compact storage, fp8 rivers, the last-iterate variants (IRO / IREG), RNR (`set_trust`), bunching, ICM and other non-chip payoffs, 3-way MCCFR, 4
players, flops (only a tiny turn tree runs in seconds), per-runout bet menus, live-game caps. The tree builders are shared, not checked (see Design). The reference's
3-way side-pot rule assumes rake in layer order (it equals the engine's unless a cap binds across several layers).

## Files

- `crates/theta-postflop/src/reference/`: `naive_showdown.rs`, `game.rs`, `solve.rs`, `multi.rs`, `multi_solve.rs`, `checks.rs`, `checks3.rs`, `tests.rs`, `gpu_tests.rs`.
- `crates/theta-postflop/examples/reference_check.rs`; feature `reference` in `Cargo.toml`.
- `scripts/gpu-cloud/reference_cubecl.sh` (the pod's script); `.github/workflows/gpu.yml` runs `reference::gpu_tests` on lavapipe.
- `scripts/gpu-cloud/runpod.sh`: `THETA_CODE_MIRROR_PAIR` (a cloud session cannot read api.github.com through its proxy: give `<checkout commit>:<mirror commit>`),
  `THETA_CODE_EXCLUDE` (paths left out of the patch), and the request body / patch passed as a file (a 140 KB argument is over the kernel's per-argument limit; the
  Runpod API refuses a body over 100 KB).

## Pods and cost (Runpod, owner-authorized 2026-12-23, budget $5)

Stated before launching: NVIDIA L4 secure cloud, $0.69/h, 30-45 minutes planned, worst case $0.80-0.86 per pod (hard stops at minutes + 30), expected about $0.15. Both
pods started `scripts/gpu-cloud/reference_cubecl.sh` through `runpod.sh launch --code` (a mirror commit plus a 73 KB patch of this branch, results and the
goldens left out) and were terminated by `runpod.sh terminate` as soon as their results block was read (the script's own `run` waits on a log reader that is
broken in this shell: `logs_raw` puts a process substitution in an array, so curl gets a closed descriptor; I read the log with curl directly and terminated by hand).

| pod | what | minutes | cost (rate x minutes, the ledger's estimate) |
|---|---|---|---|
| `ugj9wn1h74uqly` | first run: CUDA, 2 players; 3-way refused (Fast evaluator not used: fixed) | 14 | $0.161 |
| `a2nwkru87orpd5` | second run: CUDA and wgpu/Vulkan, 2 and 3 players | 13 | $0.149 |

Total **$0.31**. Both are terminated (`runpod.sh status` at the end lists only a pod of another session, `theta-bench-20261223-164542`, which this task did not start and did not touch).
`results/gpu_cloud/ledger.tsv` has the two rows. The key was written to `~/.runpod/key` with umask 077 for the session only (removed at the end), never printed,
never in argv, never sent to a pod. Raw: `results/reference_solver_cloud_2026-12-23_nvidia_l4` (second run) and `..._l4_run1`.

## Independent review (2026-12-23)

Reviewed at 872116ef1 (only what it adds to `theta-multiway-zero-reach`) by a session that did not write it. The evaluator, card removal,
chance weights, side pots, CFR and best responses were read line by line: **no error found in the reference.** Fixed:

1. **Checks that could pass without checking.** A nodelock that was refused left an unlocked spot, which passed; a 3-way run that failed
   to start was printed as "skipped" and passed; a GPU kernel that refused an unlocked spot passed. All of them fail now (2 players on the
   GPU: with `THETA_GPU_TEST=1`). Nothing had been hiding: every lock is applied and no run is refused.
2. **A clash with F1's fix.** The 3-way checks demanded the old best response (a locked hand may deviate), so they would have failed as soon
   as `theta-3way-nodelocks` merged. They accept either convention now, a whole gain vector at a time. `theta-3way-nodelocks-ref` (67e582888) is
   the follow-up: one convention, F1's test no longer ignored. Merging it after this branch conflicts in `gpu_tests.rs` and `runpod.sh`,
   and `checks3.rs` merges into code that does not compile. Resolution (tried in a throwaway merge): `runpod.sh`, keep
   the side already merged once `theta-gpu-twins-1223` is in (it has both of the follow-up's fixes); `checks3.rs` and `gpu_tests.rs`, take
   the follow-up's file and put back only the "lock was not applied" checks (`run3_game`; both tests of `gpu_tests.rs`).
3. **`mutations/run.sh` ran `git checkout -- crates`**, which throws away any uncommitted work in `crates/`. It reverses its patch now.
4. `runpod.sh fetch` refused this work's own results folder; `gpu.yml` had the 3-way step's comment above the wrong step; one clippy warning
   in the Metal part.

Results (Linux, `fast-test`):

| check | result |
|---|---|
| `reference::` tests | 19 pass, 1 ignored (F1); with `theta-3way-nodelocks` merged, all 20 pass, F1's included |
| sweep, 2 players, seeds 1-12 | 534 spot-walks and 10 value checks, 0 failures |
| sweep, 3 players, seeds 1-8 | 288 runs, 0 failures |
| mutations | all 7 caught, the tree clean afterwards |
| CubeCL on lavapipe, `reference::gpu_tests` | 2 players: 7 of 7 spots, the reference equals the engine to 1e-4 chips, worst 0.014 % of the pot; 3 players: refused by the double-float probe, as before |
| type check for `aarch64-apple-darwin`, `gpu,gpu-cubecl,reference` | no error |

`check-arch.sh --strict` 0 violations, secret and path scans clean, merges cleanly with main, `theta-zero-reach-cubecl-fix`,
`theta-3way-nodelocks` and `theta-gpu-twins-1223` (`runpod.sh` and the ledger included).

**Owed on the Mac:** the two commands under "The command for the Mac" (no Metal kernel has been judged by the reference yet).
