# theta-realize

Equity realization for theta's Monte Carlo preflop solver, from exact postflop solves (docs/MERGE.md, phase 5).

theta's Monte Carlo solver can play after the flop with a card abstraction (1024/256/256 buckets) and simple bet
rules. That model is harsh on the player out of position: on 8-max 20bb ChipEV the blinds defend less than Octopi and
GTO Wizard (results/octopi20_2026-12-14). This crate values the flop with exact heads-up solving instead, the way
equity-realization ("EQR") preflop models work:

1. The preflop tree is built without betting after the flop (`PostflopRules::Off`): a pot that sees a flop is a
   showdown on the dealt board ("check-down").
2. `spots(solver)` lists the ends where two or more players see a flop with chips behind, with the ranges that reach
   them (per hand class, the product of each player's average action probabilities on the way) and how often.
3. `solve_heads_up(spot, flops, settings)` solves a heads-up end exactly with theta-postflop's DCFR on a weighted set
   of flops (`flops(n)`: n draws, in proportion to their weight, from the 44 flop classes of theta's referee set,
   22,100 flops in all) with a small bet tree (`Bets`, default: flop 33 %, turn 75 %, river check or all-in, all-in
   as the only raise, two bets per street), 16-bit storage and suit-isomorphic turn / river cards (theta-postflop `BuildOptions`, about 0.7 GB per 20bb flop at
   full ranges), two flops at a time, each on every core. Per hand class
   it returns `delta` = (postflop EV - check-down EV) / pot, both from the same solve setup (the check-down EV is the
   same game without bets), and the range means. The realization factor of a class is `R = postflop / check-down`.
4. `compute(solver, settings, round, cache, progress)` builds theta-core's `mc::realization::Realization` for the whole
   tree: solved ends get their tables; ends reached less often than `min_frequency`, and pots of three or more
   players, get the frequency-weighted mean table of the solved heads-up ends of the same kind (out of position or
   last to act, stack-to-pot class < 1.5 / < 4 / more). The solver adds, per deal, to each player's showdown value

       pot * (mean[i] + dev[i][class_i] - 1/(k-1) * sum_{j != i} dev[j][class_j]),   dev = delta - mean

   which is zero-sum on every deal and, averaged over the opponents' hands, gives a class `pot * delta`.
   Tables of zeros (R = 1 everywhere) reproduce the check-down model to the bit (theta-core test
   `zero_tables_reproduce_the_check_down`).
5. theta-api runs it as `nash` with `postflop: {"type": "realization"}`: sample `round_iterations` deals, compute the
   tables from the ranges reached, restart the strategy averages (regrets carry on), `rounds` times, then the final
   `iterations` deals. `max_spots` (16) bounds the solved ends per round (most frequent first); `damping` averages each
   end's table with the previous round's; `average` instead keeps the average of all rounds' tables (round r
   weighted r: fictitious play over the tables) and draws other flops each round (`flops_for_round`), so the average
   covers more of the 44; `smooth` shrinks each solved table toward a least-squares fit on hand features (`smooth`,
   `features`: equity against the opponent's range, pair, suited, ranks, gap); the round line reports how far the
   tables and the ends' frequencies still move (convergence). Each round's solved spots are cached (`cache_dir`, default `~/.cache/theta/realize`, keyed by
   the hand, tree, equity model and settings): a repeat run reads them and samples only the final round.

## Limits

- **Validation: still not better than the bucket model.** On 8-max 20bb ChipEV the BB defends 44-55 % (first attempt,
  results/realize_2026-12-14) and 53-60 % with 6 averaged, smoothed rounds (results/realize2_2026-12-14; mean gap to
  Octopi 2.72 points per action, 2.66 with 8 rounds; bucket model 1.43); Octopi 66-69 %. What was ruled out there: the postflop values
  (BB realizes 0.717 vs a CO open on all 44 flops, the referee 0.72), the tree (two flop sizes, river bets and donks:
  +0.003 of the pot; full convergence +0.003), flop noise (averaged rounds; at its own final ranges theta's BB is
  within about 2 points of hands of the exact model's best response). The rest is a different equilibrium: the blinds
  jam more and flat less (SB raises 1 % instead of Octopi's 20 %), and Octopi's own BB calls lose 0.02-0.3bb with
  about 6 % of hands under exact postflop play.
- Heads-up ends only are solved exactly. Three-way pots use the heads-up kind means: theta-multiway's 3-way flop trees
  are too large to solve per preflop spot (BB / CO / BTN at 20bb: 5.9 GB and about 13 CPU-minutes per iteration with
  one size per street; 1.2 GB and 3 CPU-minutes with a bet-or-all-in flop). About 10 % of the flops seen at the end.
- A small bet tree and a sample of flops: the tables carry the error of both (a 4-flop check, BB vs a 30 % range at
  SPR 3.2: river 75 % instead of check / all-in changed the realization by 0.002 of the pot; the flop sample moves
  it more, see results/realize_2026-12-14).
- The postflop solves are chip EV. With ICM or bounties the share of the pot is applied in the model's units (the
  swing of the end's values between winning and losing the pot): a linearisation.
- Card removal between the preflop folders and the flop is ignored (as in the check-down model's class tables).
- A saved `.hrcz` holds the preflop strategies, not the tables.

## Examples

- `examples/probe.rs`: times one heads-up solve (BETS, FLOOR, TARGET in the environment).
- `examples/smoothcheck.rs <ranges.json> <octopi|gtow|theta> <per-flop.json> [flops]`: the BB-vs-CO referee spot on the
  44 flops (per-flop results cached in the JSON file), R per player and per class, the BB's calls that lose, and the
  error of n-flop draws (raw and smoothed) against all 44 (results/realize2_2026-12-14). Env BETS, TARGET, MAXIT,
  AT_ONCE (flops at a time), SKIP, NOBOOT.

## Tests

`cargo test --release -p theta-realize` (no bets = check-down exactly; a polarized river whose solution is known in
closed form; the flop draws; rounds draw other flops; smoothing keeps what the features explain and shrinks noise) and `cargo test --release -p theta-core realization` (zero tables reproduce the
check-down to the bit; the adjustments are zero-sum and give each class its delta).
