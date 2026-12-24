# Bunching on by default (2026-12-24, branch theta-bunching-default)

The cheap method (`marginal`) is on wherever a two-player postflop solve knows who folded before the flop and with what
ranges. `none`, `separable` and `exact` stay. The method and its accuracy: `results/bunching_more_spots_2026-12-23` (35 flops:
ignoring bunching loses 0.4-4.4 % of the pot against a perfect opponent, `marginal` 0.02 % on average and 0.07 % at worst).

**Settings of every run here:** BTN / CO / U8 against BB pots, the folds of Theta's 8-max charts (GTO Wizard ChipEV, equal
stacks, BB ante 1bb), no ante after the flop (dead money in the pot), one bet size a street (33 / 66 / 75 %), raises all-in, cap
3, DCFR in f32. Targets: river 0.1 %, turn 0.2 %, flop 0.3 % of the pot. Exact spots: `crates/theta-api/examples/bunching_default_check.rs`.

## Who knows the line

| Entry point | Without a setting |
|---|---|
| `postflop_solve` (API, CLI, MCP), both ranges from one saved GTO Wizard file at the line that closes the betting | on |
| `postflop_solve`, typed ranges | off, the answer gives the reason |
| `postflop_solve` with `bunching` and no `method` | on (`marginal`) |
| `postflop_report`, `postflop_patterns`, auto sizes | as `postflop_solve`, from their spot's arguments; the report names what was used |
| WHY, nodelocks, ladders, turn cards, playing as a model, a loaded save | the setting of the solve they read |
| App: Postflop opened from Preflop or Sims | on, the line's folds |
| App: a typed spot | off until the folded players are chosen (8-max charts by position and depth) |
| My Hands | on, 8-max charts by seats and depth; off with the reason for limped pots, a fold after putting chips in, a dead small blind, heads-up |
| Fast pack `mtt-40bb` | on, written in the pack |
| CLI `theta postflop solve` | `--in-pot BTN,BB --depth-bb 20`, `--bunching none, marginal, separable, exact` or JSON |
| `postflop_solve_multiway` | off, the answer says so; `bunching` turns it on (always `marginal`) |
| Pio's algorithms, `theta-upi`, HRC mode | off: they promise another program's numbers |
| `scripts/compare_gtow.js` | asks for `none`: GTO Wizard's postflop ignores bunching |

Saves name their method; one from before without a name was solved with `separable` and keeps it. The solve cache keys on
the method, the folded ranges and the counting. A `.cfr` save with bunching used to load without its weights: fixed.

## Cost: 14 spots, without and with

`raw/cpu_*.json`: a 4-core x86 cloud machine, partly shared with other jobs. `../gpu_cloud_bunching_marginal`: an RTX 3090 (CUDA)
and its host's CPU (i7-11700F, 6.8 cores), nothing else running; the table is from there.

| | CPU: time per iteration | CPU: whole solves | GPU: time per iteration | GPU: whole solves | EV sum less the pot, % of the pot |
|---|---|---|---|---|---|
| 5 rivers | 0.85-1.61x (0.1 ms and under) | 0.07 -> 0.07 s | 0.82-1.01x | 2.8 -> 2.8 s | 0 |
| 5 turns | 0.98-1.17x | 1.26 -> 1.54 s | 0.96-1.03x | 6.2 -> 6.4 s | -0.003 to -0.016 |
| 4 flops | 0.95-1.23x | 98 -> 131 s | 0.96-1.07x | 63 -> 64 s | -0.012 to -0.022 |

- **Iterations**: the same on 9 of 14 spots on the CPU, more on 4 (62 -> 77, 187 -> 233 twice, 120 -> 150), fewer on one (96 ->
  77). Exploitability is checked at steps about 25 % apart, so a solve that just misses the target at one check pays the whole next step.
- **Worst class: flops on the CPU**, 1.34x the time in all: 1.1x per iteration and one check more on two of the four.
  On the GPU flops cost the same.
- **Counting the folded cards**: once per flop and set of folds, 0.1-0.25 s for three to six folded players on that machine,
  next to nothing for one. For a single small river, which solves in about 15 ms, that is most of the wait; the next spots on the flop have it for free.
- **Memory**: at most 0.18 MB of weights on a turn and 4.7 MB on a flop; 60-240 MB for a moment while counting.
- **EVs**: per-hand and range EVs stay in chips of the same pot. The two EVs sum to the pot within 0.022 % (the weights of the streets are
  approximate); exploitability is measured against that sum. EQR moves by at most 0.002 (ICM: 0.010).
- **WHY** at a flop's root: 10.2 -> 13.4 s on the biggest tree on the CPU; the same walk, one more table. Its parts still add up.
- **ICM and nodelocks**: the ICM turn and river and a nodelocked river solve as without.

## Fewer deals: 500,000 instead of 4 million

With more than three folded players the cards are counted by dealing them. `raw/samples.csv` (`bunching_samples.rs`, six folded, two
rivers and two turns): a strategy solved with 500,000 deals loses at most 0.005 % of the pot more than its own gap in the 16-million-deal game,
and counting takes an eighth of the time (1.4 -> 0.2 s on 4 cores). `marginal` uses 500,000; `separable`, 3-way solves and older saves 4 million.

## An edited spot keeps its head start

`raw/head_start` (`resolve_bench --bunching`: 8 turns, BTN vs BB 40bb, 0.05 % of the pot; stacks +10 %, -10 %, a bet size): 0.60x
the cold iterations (median of 24; 0.43-1.03x), the same answers within 0.011 % of the pot. Without bunching it was 0.58x (0.88x at worst).
Allowed when both spots have the same marginal weights; before, any bunching refused it, so the default would have lost it.

## Agreement with the CPU

- **CUDA (RTX 3090), Vulkan (Mesa's software device):** rivers, turns, a paired and a monotone flop, an ICM turn, a nodelocked river, in f32,
  low memory, compact and 16-bit: regrets after one iteration 4e-7 to 2.4e-6 apart (0.06-2.5 without bunching).
- **Suit-reduced trees**: a set of dead cards and its suit twin now weigh the same to the bit. Before, sampled counts broke the
  reduction on monotone and paired flops (exploitability 0.629 on the reduced tree, 0.639 on the full one).
- **3 players**: every terminal of a river, a turn and an isomorphic turn within 6e-7 on Vulkan (single-precision sums).
  On CUDA (double-float sums, `../gpu_cloud_bunching_marginal_3way`) 2.5e-7, and after two iterations the solves are 0.000002 % of the pot
  apart (0.7-1.6 % without bunching).
  Over 100 iterations 3-way solves drift apart by themselves: the CPU's own run moves by up to 0.044 % of the pot when its starting weights
  change by 1e-6 (`raw/3way_divergence.txt`), as in earlier 3-way work.
- **Metal**: type-checked, not run (`MAC_CHECKS.md`, item 10).

## Tests

theta-api, theta-study, theta-cards and theta-server in full; theta-preflop's library and push/fold bunching tests; theta-postflop's
library with CubeCL. All pass but one: `realize::tests::gpu_flop_solve_matches_the_cpu` fails on Mesa's software device (the device
loses its buffers), on the branch point (a2ad8c57) with the same message. Goldens re-recorded in their own commits, each with the reason.
Cost of the NVIDIA sessions: about $0.23.

## Not done

- Not run on a Mac, nor on an NVIDIA card through Vulkan.
- `auto`'s device choice treats `marginal` as no bunching (the time per iteration is within 10 %); `theta tune` does not time it apart.
- Reports against other solvers' bunching: none here; the check against postflop-solver is in `results/bunching_2026-12-14.md`.

## Independent review

(open)
