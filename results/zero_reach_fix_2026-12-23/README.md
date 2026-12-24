# One fix for decisions below lines the opponent no longer reaches (2026-12-23, branch theta-zero-reach-fix)

Two branches fixed the same root cause on the same night: a CFR walk that stops at a node no opponent hand reaches
also skipped the traverser's own decisions further down, so their strategy sums stayed uniform or stale, and the
best response exploited the stale average.

| branch | tip | scope | status |
|---|---|---|---|
| theta-b200-stall | 4144a9f | every walk (fast DCFR, variants, f64 reference, RNR, Metal level, Metal subtree, CubeCL, CPU+GPU split); full DCFR update (regret discount + sums) below the pruned point; every solve, not gated | tested (results/b200_stall_2026-12-23) |
| theta-nodelock-unreached | b79863b | strategy sums only; fast DCFR, variants, simultaneous, Metal subtree, CubeCL, Metal breadth-first; gated to nodelocked games | WIP, last commit never compiled (results/nodelock_unreached_2026-12-23) |

**theta-zero-reach-fix supersedes both.** It is theta-b200-stall plus nodelock-unreached's two regression tests
(`tests/nodelock_unreached.rs`, `src/gpu_unreached_tests.rs`), none of its code. theta-nodelock-unreached can be
deleted once this merges; nothing in it is needed.

## The nodelock tests pass on the b200 fix alone

The locked Ks7d2c4h turn spot (pot 4,400, 3,000 behind, no ante; OOP's turn range nodelocked to a mixed row at `r:0`,
so no IP hand calls the locked 2,904 bet), 400 iterations, exploitability in chips:

| walk | before either fix | theta-nodelock-unreached (its README) | this branch |
|---|---|---|---|
| CPU fast DCFR | 128.7 | 0.064 | 0.0649 |
| CPU DCFR+ (`iterate_with`) | 128.36 | 0.23 | 0.0643 |
| GPU kernels | 128.7 (subtree, CubeCL); 0.07 (breadth-first) | 0.065 | Metal breadth-first 0.0693, Metal subtree 0.0669 (CPU 0.0649 in the same test; EV gaps under 0.001 chips) |

OOP's first river decision behind the call is trained (its average is no longer the uniform start) on every walk
tested. Nothing nodelock-unreached handles is missing from the b200 fix: b200 updates the same decisions (the
traverser's, below a node with no opponent reach, while the traverser reaches it) and also discounts their regrets,
in every solve. One difference: b200 still skips a subtree that neither player reaches (nodelock-unreached gave its
hands the DCFR sum discount there); the regret discounts leave each regret match unchanged and the sum discount only
scales whole rows, so this only shifts how much later iterations weigh in those rows' averages (b200 README, "The fix").

## Tests run (Mac, fast-test profile, `nice -n 19` through gate.sh, 4 test threads; timings noisy)

- `cargo test -p theta-postflop --profile fast-test --lib --tests` (default features): lib 179 passed, 3 ignored;
  every integration test file passed (nodelock_unreached 2 of 2, zero_opponent_reach included), 0 failed.
- `THETA_GPU_TEST=1 cargo test -p theta-postflop --profile fast-test --features gpu --lib -- gpu_unreached`
  (Metal, M3 Pro): 1 passed (both Metal kernels; OOP's river row behind the call 0.5 from uniform, like the CPU).

- `THETA_GPU_TEST=1 cargo test -p theta-postflop --profile fast-test --features gpu --lib -- gpu rnr fast:: solver::
  variants` (Metal): 154 passed, 0 failed, 13 ignored (measurements), including
  `gpu::audit_tests::every_metal_kernel_matches_the_cpu_row_by_row` (the test that failed on nodelock-unreached's
  breadth-first change), gpu_lock_tests, gpu_subtree, gpu_split and gpu_unreached_tests.
- No new compiler warnings.

## Not done

Carried over from theta-b200-stall: the 3-way solver's walk (`multiway/solver.rs`, `gpu_multiway.metal`) has the
same class of bug; CubeCL tests not run (`--features gpu-cubecl`: not built tonight for disk space; the CubeCL case of
`gpu_unreached_tests` runs there once it is).
