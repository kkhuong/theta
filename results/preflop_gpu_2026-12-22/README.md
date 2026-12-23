# Preflop on the GPU: class `preflop.nash` on Metal (2026-12-22)

Branch `theta-preflop-gpu`. Design and what is still to do: the handoff note `preflop-gpu.md` (2026-12-22).

The enumerated push/fold and raise-tree engine (`nash`, engine `enumerated`) spends about 91 % of a 6-max solve in
each iteration's three-way updates: the three-way showdown tables and the card-removal weights of three players who
all put chips in. Those tasks now run on the GPU in one Metal launch per iteration. Everything else stays on the
CPU, unchanged: the tree walks, fictitious play and CFR+, nodelocks and the checks. The CPU stays the referee:
`device: "cpu"` gives the same bits as before.

## Precision and agreement

The kernel is double-float (pairs of f32, about 48 bits of mantissa), not f32. The engine checks every weight stays
within 1e-12 of [0, 1], and f32 would break that check under CFR+.

| check | spots | result | bar |
|---|---|---|---|
| double-float twin vs the engine's f64 tasks, every task of 3 iterations | 4 spots below | worst 1.3e-13 of the terms' magnitude | `AGREEMENT` 1e-12 |
| Metal vs the twin (Rust, op for op) | chip3, icm4 dead SB | bit for bit | exact |
| whole solves, GPU vs CPU: EV and exploitability, relative to the largest EV | 4 spots × FP and CFR+ | worst EV 4.1e-15, exploitability 5.5e-16; strategies within 5.2e-11 (CFR+), 0 (FP) | `SOLVE_EV_TOLERANCE` 1e-6 |

Measured gaps per spot (`whole_solves_match_the_cpu`, 200 iterations, 60 for 6-handed):

| spot | algorithm | strategy | EV | exploitability |
|---|---|---|---|---|
| chip3_bbante | FP | 0 | 2.2e-16 | 0 |
| chip3_bbante | CFR+ | 0 | 1.7e-15 | 2.2e-16 |
| icm4_ante | FP | 0 | 0 | 0 |
| icm4_ante | CFR+ | 7.2e-12 | 4.1e-15 | 2.2e-16 |
| icm4_dead_sb | FP | 0 | 1.0e-16 | 0 |
| icm4_dead_sb | CFR+ | 5.5e-12 | 4.2e-16 | 1.0e-16 |
| chip6_bbante | FP | 0 | 3.7e-16 | 5.5e-16 |
| chip6_bbante | CFR+ | 5.2e-11 | 5.5e-16 | 1.8e-16 |

Spots (blinds 10k/5k unless said; chips):
- `chip3_bbante`: 3 × 100k, chip EV, BB ante 10k (1bb) posted first, from the stack;
- `icm4_ante`: 150k / 90k / 60k / 120k, ICM 50/30/20, a regular ante of 1,250 each (0.125bb), from the stack;
- `icm4_dead_sb`: 120k / 60k / 30k / 90k, ICM 50/30/20, no small blind (dead SB), regular ante 1,250 each;
- `chip6_bbante`: 6 × 120k, chip EV, BB ante 1bb posted first, from the stack.

## Failures

A failed GPU batch (error, missing results, a late error after the launch) is never used. With `device: "gpu"` the
CPU computes that flush and the rest of the solve, and the answer records `run.gpu_failure`. With `device: "gpu_only"`
the solve stops with `device refused: gpu: the GPU failed at iteration N: ...`. Tested by fault injection
(`a_gpu_failure_falls_back_or_fails_loudly`): a fallback from the first batch is bit-identical to the CPU.

## Speed

SPEED_TABLE_PENDING

## Commands

```
cargo test --profile fast-test -p theta-preflop --features gpu --lib -- nash_gpu --nocapture
cargo test --profile fast-test -p theta-api --features gpu --test preflop_gpu
cargo run --release -p theta-preflop --features gpu --example nash_gpu_bench -- 3
```
