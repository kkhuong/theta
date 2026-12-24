# 3-player postflop solves on the GPU: native Metal (2026-12-21)

`postflop_solve_multiway` with `"device": "gpu"` solves 3-player chip-EV spots on a Metal kernel of its own. The CPU
stays the default when `device` is left out. Branch `theta-gpu-3way`; design note:
`docs/design/gpu_multiway_2026-12-21.md`. The CubeCL backend (branch `theta-gpu-3way-cubecl`) uses the same host plan,
solve loop, router and test comparisons.

**Ante structure**: none. Every spot starts postflop with the pot as dead money.

**Summary.** On Metal, every 3-player test of the branch passes against the CPU: terminals, whole solves, low-memory
steps, failures (a failed command buffer re-runs the solve on the CPU, or errors under `gpu_only`), and suit twins.
Busy-Mac timings put the GPU 2-6x ahead of 11 CPU threads, but the CPU side was contended, so routing must not use
those ratios yet (Timings).

## What runs, and where

- 3 players, chip EV with rake, side pots and unequal stacks, any betting menu, f32 or 16-bit games (16-bit is decoded
  onto the GPU and encoded again at the end), averages or the last iterate (`low_memory`), the non-predictive schedules.
- Everything else solves on the CPU with the reason in `run.device_note`: nodelocking, bunching, tournament payoffs,
  predictive schedules and MCCFR, 2 or 4 players, spots over half the GPU's recommended working set, timed unlocks,
  builds without the kernel. `gpu_only` is an error instead.
- The device note and the spike guard's `accuracy_warning` are separate fields; a test has both in one answer.
- Nothing in the app calls the 3-way solve yet, so the app is unchanged: the note reaches the CLI, HTTP and MCP.

## Design

- **Host plan** (`gpu_multiway_plan`, no GPU code): the tree breadth-first in flat tables. A node stores a reach row only
  for the player whose range changed there; value rows of depths two apart share memory. `Dispatch` holds the pass
  order once for every backend, `Solver3` the solve loop.
- **A pass** (one per traverser): regret matching of the player updated last, that player's reach rows down, then per
  depth from the deepest: terminals, then decisions and chance cards.
- **Terminals with three hands live**: inclusion-exclusion over the cards the opponents share, from prefix sums of each
  card's hands in strength order; a sum over 52 cards per hand.
- **Terminals with at most two hands live**: the folded opponent only removes cards, so the card sum shrinks to that
  range's hands sharing a card with the traverser's.
- **Precision**: the terminal sums run in double-float (`gpu_df.metal`, two f32 a value, fast math off).

## Agreement with the CPU

| check | spots | result |
|---|---|---|
| every terminal and traverser against the CPU's f64 sums, random ranges with 30 % zeros; worst error as a share of the terminal's largest value | river (267), stress river (177), turn (22,338), river with growing ranges | 1.6e-11, 4.1e-8, 4.3e-12, 2.0e-8 |
| one iteration from the same state, six points along a low-memory solve | wide river | regrets within 2.3e-7 of the decision's largest, no sign changes |
| whole solves against the CPU, 0.2 % of the pot | turn, isomorphic turn, small flop label tree, stress river, low-memory turn | largest differences: EV 0.03 %, gain 0.09 %, root frequencies 0.65 points (all on the stress river; the others EV 0.01 %, gain 0.04 %, 0.18 points) |
| whole solve, principle 8's contract (a 10x reference and perturbed CPU runs) | wide river | EV 0.46 % of the pot from the reference (CPU runs up to 0.41 %, bar 0.52 %), largest gain 1.74 % (1.47 %, bar 1.85 %) |
| 16-bit games, exploitability, two runs give the same bits | river, turn | pass |
| double-float sums and products | | exact sum; products within 7e-15 |

Two things the checks caught:

- **Swapped opponents.** Splitting the terminal kernel for speed exchanged the two opponents without transposing their
  payoffs when three hands were live and the second opponent had the larger range. It passed on every spot whose ranges
  shrink in seat order. Fixed before it was committed; `gpu3_terminals_match_the_cpu_second_opponent_wider` fails on
  that version, and the bench has `river_growing`.
- **A test that could not tell.** The whole low-memory solve of the wide river missed its bar, which came from three CPU
  runs. With the starting weights moved by one part in a million, 29 of 96 CPU runs miss that bar too (16 of 96 on the
  GPU), so that spot is now compared one iteration at a time.

### What to expect from `low_memory` in 3-way solves

`low_memory` keeps only the last iterate, and a 3-way last iterate moves around. On the wide river at 60 iterations,
over 96 runs per engine that differ by one part in a million in the starting weights (% of the pot):

| | min | p10 | p25 | median | p75 | p90 | max |
|---|---|---|---|---|---|---|---|
| largest gain, CPU | 1.37 | 2.75 | 4.76 | 7.94 | 11.9 | 14.8 | 21.2 |
| largest gain, GPU | 1.36 | 2.42 | 4.05 | 6.81 | 10.2 | 13.1 | 25.7 |
| EV distance to a 600-iteration solve, CPU | 0.07 | 0.16 | 0.25 | 0.49 | 0.97 | 1.46 | 2.86 |
| EV distance to a 600-iteration solve, GPU | 0.06 | 0.16 | 0.21 | 0.33 | 0.63 | 1.15 | 3.42 |

## Timings (2026-12-22, provisional)

`gpu3_bench CLASS` (release, M3 Pro). Seconds per iteration, 10 GPU iterations, double-float sums on, one run each.
The Mac's load average was 49-77 from other agents' builds: the CPU numbers are slow by an unknown factor and the
ratios are upper bounds. raw/timings_busy_2026-12-22.txt.

| class | GPU | CPU, 11 threads | ratio (upper bound) |
|---|---|---|---|
| river | 0.0111 | 0.0258 | 2.3x |
| turn | 0.0728 | 0.415 | 5.7x |
| label (leaf-net label tree, ~1,000 hands) | 2.32 | 7.00 | 3.0x |

Rerun on a quiet Mac (`scripts/bench.sh lock --quiet`) before `auto` routes on them.

## Suit twins (2026-12-22)

`gpu3_suit_twins_keep_one_strategy` (Metal and CubeCL): on a reduced tree, hands that are suit twins must keep one
strategy (within 1e-4 in probability, and no further apart than the CPU's own reduced solve plus 1e-4), and the reduced
solve must match the backend's and the CPU's full-tree solves within 0.2 % of the pot. `gpu3_suit_twins_over_time`
(ignored, an experiment) runs the check to 400 iterations on the turn and a flop. Raw: `raw/twins_2026-12-22.txt`.

No drift case was found. The largest strategy difference between twins (Metal, the probability of one action):

| spot | 40 | 150 | 400 | CPU at 400 |
|---|---|---|---|---|
| turn, sums | 7.2e-7 | 1.6e-6 | 3.5e-5 | 2.1e-6 |
| turn, last iterate | 7.2e-7 | 2.9e-6 | 4.9e-5 | 4.3e-6 |
| flop, sums | 4.4e-5 | 4.0e-5 | 4.0e-5 | 4.3e-5 |
| flop, last iterate | 6.1e-5 | 4.0e-5 | 4.0e-5 | 2.0e-4 |

On the turn the GPU's twin gap grows with the iterations (f32 sums), but it is about 1,000 times smaller than a
visible change. Reduced and full trees agree on the EVs within 0.4 % of the pot in every run. Before convergence the
gains differ by up to 2.4 % of the pot (the flop's last iterate at 40 iterations). The CPU's own gap between its
reduced and full solves was not measured, so that figure has no baseline yet.

## After this (estimates)

| item | estimate |
|---|---|
| CubeCL backend (Linux, Windows) | in progress on its own branch |
| `theta tune` classes for 3-way `auto` | 0.5 day |
| 16-bit rows on the GPU (the label tree's buffers are 3.0 GB) | 0.5-1 day |
| nodelocking | 0.5 day |
| ICM, bounties, FGS terminals | 1-2 days |
| bunching, the predictive schedules | 0.5 day |
| a subtree-style walk for memory | 1 day or more |
| three hands live: the card sum once per strength group, corrected per hand | 0.5 day |
| EV and best response in one walk (two now) | 0.25 day |
| payoff classes from the CPU engine's `ctx.routes` once theta-3way-speed merges | 0.1 day |

`leafnet3_device.md` has the change for the leaf-net label generator.
