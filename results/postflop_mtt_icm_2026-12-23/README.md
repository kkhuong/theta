# Tournament ICM in the flop solver's own payoffs (2026-12-23, corrected 2026-12-24)

**What changed.** `Game::set_icm` (theta-postflop) and the training-data labels (`realize::FlopIcm`) now take the whole field
left, at any table, in place of one table of at most a few players. `postflop_solve` already valued `mtt_icm`; the path the
leaf net's training data uses did not.

- Up to 10 players left: Malmuth-Harville by subsets, bit for bit the numbers from before.
- Above 10: DE-ICM (`theta_payout::mtt_de`), the same model computed by quadrature. All end states of a tree are valued in one
  call. A busted player takes the prize of the places below everyone left (shared with anyone else already busted). A player
  in the pot with under a billionth of the largest stack (or of the most chips the two hold together) counts as busted.
- The kernels (CPU, Metal, CubeCL) do not change: all read the same payoff table.

**Ante structure:** none. The tests are postflop spots; the dead money is in the pot.

## A pot worth little to a player (2026-12-24)

An independent review of the first version (f8acee6c1) confirmed the ICM values and found the labels wrong where the pot is a
tiny share of what a player holds anyway, such as a big stack in a satellite. The solver computes in f32 (about 7 digits) and the
payoff table held whole equities, so 0.9999999 of a seat left no digits for the pot. The older path (10 players or fewer) had the
same fault, and so had a study solve of such a spot.

Now:

- **The table counts from losing the pot.** Where losing the pot leaves a player more than 100 times what the pot is worth to
  them (`payoff::FAR`), the table stores that player's values less the value of losing it. Every reader of EVs and best-response
  values adds it back; gains, strategies and WHY only use differences. It is done where the table is made, so the CPU, Metal and CubeCL
  kernels all get it, for ICM, value curves and `postflop_solve`'s models. Below 100 the table is what it was, and so is every
  answer, to the last bit (with rake and more than 10 players left, to the last digits: see Cost): f32 is then right to about
  0.001 % of the pot.
- **The difference is exact before it is stored.** For a player almost sure of a prize, ICM is computed with that prize taken off
  every place (`mtt_de::equities_less`): a satellite pays 0 for a seat and -1 for none, and the value is minus the chance of missing,
  to all its digits.
- **A pot worth practically nothing is refused**, with an error that says so, for ICM and for a value curve
  (`realize::MIN_POT_WORTH`).

### How the limit was chosen

A flop label is refused when winning the pot is worth less than **a trillionth (1e-12)** of what is at stake to one of the two
players: under ICM the largest difference between two places' prizes, on a curve the player's own value.

- Under ICM this is a choice of meaning, not a limit of the arithmetic. Against the subset recursion (satellites of 11, 12 and 14
  players), what the pot is worth came out right to 3e-12 of itself down to 3e-33 of a seat. A trillionth of a $1,000,000 seat is a
  ten-thousandth of a cent.
- On a curve it is the arithmetic. A curve holds whole equities in f64, which were off by up to 7e-16 of a seat in the same test;
  at a trillionth that is about 0.1 % of the pot, a tenth of a 1 % target.
- In practice: 150 left, 100 seats, everyone else with 10 to 69 bb, a 6 bb pot. With 800 and 900 bb behind the pot is worth 3.8e-11
  and 3.3e-12 of a seat and is solved. With 1,000 and 1,100 bb it is worth 3e-13 and 3e-14 and is refused. With 9 left for 7 seats
  the limit is at about 6,000 bb.

A field where every place left pays the same is refused too. `Game::set_icm` itself refuses nothing: it pays what ICM says.

## Checks

| Check | Result |
|---|---|
| theta-payout: 2 to 10 players the subset recursion bit for bit, 11 to 15 within 1e-11 of the prize pool of it, busted players included; 62 players against HRC's integral within 1e-6 | passes |
| theta-payout: the worth of a pot to a player almost sure of a seat, 9 to 14 players, against the recursion | passes |
| Labels of near-safe satellites (150 for 100 seats at 800 / 900 bb, 9 for 7 at 600 / 700 bb) against the same tournament with each prize one seat lower | EVs within 1 % of the pot, check-downs within 0.1 %, at the target; with whole equities in the table (the old way) 200 / 300 bb stops at the cap at 24 % of the pot |
| Every reader of values (EV, best response, per hand, per node, WHY, trust) on such a spot against that game | within 1 % of the pot |
| theta-postflop `realize::tests` and `payoff::tests` (CPU), with a field of 180, 27 paid: far from the money and on the bubble | 17 passed, 1 ignored (a measurement), counted without the GPU test below (the first version of this note said 19, a count this filter does not give: 4 of the 17 are new) |
| Golden answers with ICM (`icm_eval`, `my_hands_icm`, `nash_leafnet_icm`, `nash_pushfold_3way_icm`) and `postflop_solve_node` | unchanged |
| CubeCL against the CPU (lavapipe), `utility_tables_against_the_cpu`: ICM, a field of 120 with 18 paid, a near-safe satellite, a river of split pots where busting pays, a bounty ([cubecl_lavapipe.txt](cubecl_lavapipe.txt)) | passes: each player's EV within 0.032 % and exploitability within 0.004 % of what the pot is worth to them, frequencies within 0.45 points |
| NVIDIA A40 (2026-12-24, driver 595.112.13, [nvidia_a40/](nvidia_a40/summary.txt)), the same cases and whole equities just under `FAR` | passes: EVs within 0.028 % on CUDA and 0.096 % on Vulkan (the near-safe satellite on the river, close to the 0.1 % bar: Vulkan has f32 sums), frequencies within 0.13 and 0.70 points |
| The whole flop solve on a GPU (`gpu_flop_solve_matches_the_cpu`: chips and ICM, a paired and a two-tone flop) | passes on the A40, CUDA and Vulkan. Lavapipe fails on the first flop tree, a chip one, with a CubeCL memory error; so it does on main |
| Answers solved with suits reduced, written out on the full tree (below) | true gain = reported gain on the CPU, CUDA, Vulkan and lavapipe |
| Metal | not run; the same tests cover it |

**The GPU test's bar** was 0.2 prize units, more than a whole pot in the tournament spot, so it could not fail on EVs. It is now 0.1 %
of what the pot is worth to each player, for the EV and for the best-response gain. With errors planted in the payoffs of the
tournament spot: losing a showdown, folding or random errors are caught from 1 to 3 % of a pot, split pots from 10 %, chips in place
of ICM from a 30 % share. On the split-pot river every kind is caught from 3 %. `the_payoff_bar_catches_a_wrong_terminal` keeps that
true. Smaller errors pass: they change the strategies too little to cost anyone 0.1 % of a pot.

**Cost.** All ends of a tree now share one field. With 2,000 players left, rake and the two players holding the most chips, 24
different totals took 33 s (the review's measurement) and take 0.8 s. A near-safe player costs more, because the places
that pay nothing then count: 3.7 s for 2,000 left and 1,200 seats, on a busy 4-core machine.

## Left

- (Done 2026-12-24, `results/datagen_mtt_icm_2026-12-23`.) The spot generator for training data (branch `theta-datagen-draw-v3`) still refuses `mtt-icm`: its records keep the table's
  stacks only, and the rest of the field has to be drawn and recorded first. No data was collected.
- `leafnet::icm_features` and `tournament_features_icm` take any field size (they asked for 2^180 states with 180 players). Up
  to 10 players they are unchanged, so for a near-safe player there they still come from whole equities, right to about 1e-16
  of a seat.
- `postflop_solve` and `Game::set_icm` do not refuse a pot worth nothing: they solve it, and any strategy is then as good as another.
  That is right for a solver (there is no wrong answer, and a label is the only thing that divides by the pot's worth), but
  `postflop_solve` does not tell the player so.

## Second review (2026-12-24, of 5cc1b9c02)

By a session that did not write the work. No fault in the ICM values, the payoff table or its readers. One fault next to them, fixed here.

- **Fixed: `postflop_solve` counted a pot worth under 1e-9 payout units as worth 1e-9.** With prizes of 1 a seat, a 700 bb stack's pot
  (150 left, 100 seats) is worth 2.4e-10 of a seat, so the exploitability shown was a quarter of the real one, and with stacks of 2
  million bb the solve stopped as converged after 10 iterations. The floor is now a trillionth of what the players hold, so the answer
  no longer depends on the prizes' unit (`crates/theta-api/tests/postflop_payout_units.rs`).
- **ICM values** (`crates/theta-payout/tests/tournament_icm_independent.rs`): 400 fields of 2 to 14 players with ties, busts, satellites and stacks
  over seven orders of magnitude, within 1.2e-13 of first prize of a separately written recursion; 180, 420, 600 and 2,000 left (the last two
  with `ICM_2000=1`) with flat, top-heavy and, up to 600, one-off-the-bubble prizes, even and very uneven stacks, against a dense Simpson
  integral, within 1e-9 of first prize plus the integral's own error (at most 2e-7); 300 left
  within 1.3 and 1.8 standard errors of 60,000 drawn finishing orders; the pot's worth to a safe stack in a field of 150 within 1e-5 of itself.
- **Whole equities and reduced suits.** 3-way tournament solves with suits reduced are wrong because f32 sets suit twins apart
  (`results/3way_icm_gpu_2026-12-24`). 2-way postflop is not affected. The same ICM game was paid with a constant added, so that
  losing the pot leaves 0 to 1,000 times what the pot is worth, solved reduced, and measured on the full tree
  (`crates/theta-postflop/tests/icm_reduced_true_gain.rs`, `sweep`; [reduced_suits_cpu.txt](reduced_suits_cpu.txt)): turns and flops, two-tone, monotone,
  paired and rainbow, f32 and 16-bit, 150 to 300 iterations: reported and true gain within 0.0003 % of the pot. The largest gap is 0.007 %
  (16-bit, 99 times, 3,000 iterations). Why: the CPU sums a terminal in f64 and rounds once; CubeCL solves the full tree; the
  Metal kernels tie suit twins at every decision (`subtree_plan::orbit_table`).
- **The threshold (`FAR`) is a sound design here**: both sides give the same answers, and ordinary spots keep their bits. The 3-way kernels need
  more: the equity always taken off, and twins tied as the 2-way Metal kernels do (branch `theta-3way-icm-baseline`).
- **The GPU bar**, with the reviewer's own errors on four spots: winning, losing, random, one player's and all-in-only payoffs. Random errors and
  a wrong win are caught from 1 % of a pot, the others from 1 to 10 % (all-in-only losses on the satellite from 30 %). It cannot see
  payoffs all scaled alike or a constant added, which change no strategy: EVs are always read on the CPU.
- **Goldens**: `golden_api` passes as a whole (6 of 6). `models_postflop` and `postflop_exploit_trust_why` fail when run alone because their recorded answers name
  models and a handle that earlier cases of the shard leave behind; theta-api is the same on main.
- **Suites** (Linux, `fast-test`): the whole workspace 1,763 of 1,763 before the `postflop_solve` fix; after it theta-study, theta-payout, `golden_cli`,
  `golden_api` and the postflop, ICM and report tests of theta-api. Merged with `theta-cpu-speed-1223`, `theta-gpu-speed-1224`,
  `theta-autosize-complete`, `theta-reference-solver` and `theta-gpu-twins-1223`, the payoff and GPU tests above pass (CPU, lavapipe).
- **Metal checks owed**, from `theta/` (the last one covers answers solved reduced, which only Metal keeps reduced on the GPU):

      THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- utility_tables_against_the_cpu gpu_flop_solve_matches_the_cpu a_reduced_tournament_answer --nocapture --test-threads 1
