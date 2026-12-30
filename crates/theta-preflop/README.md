# theta-preflop

theta's preflop engine (layer 1, [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)); was theta-preflop, renamed in
refactor phase 2 ([docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md)). Depends on the foundations
(theta-runtime, theta-cards, theta-payout) only: never on theta-postflop. Where preflop needs postflop solving
(equity realization) it takes a solver from its caller; theta-api passes theta-postflop's.

| Module | What |
|---|---|
| `grain` | How finely a hand's chips are counted: hundredths, or 100 / 10,000 times finer where an amount or the big blind needs it (`SMALLEST_OF_BIG_BLIND`, one line to change); who converts what |
| `betting`, `tree`, `preflop`, `preflop3` | Preflop trees and betting rules, HRC's two- and three-way equity tables |
| `nash` | The enumerated Nash solver (CFR+, HRC-exact in `THETA_COMPAT=hrc`) |
| `mc` | The Monte Carlo solver (abstractions after the flop, branches, line stats, saved hands); `mc::live`: what a live session does to its hand between runs and around a look in the middle of one |
| `fgs`, `bubble`, `spot`, `continuation` | Future Game Simulation (`fgs::gpu`: its batches of future hands on CUDA, Vulkan or Metal, class `preflop.fgs`; its review of imported hands takes a `ReviewHand`: theta-study builds it from theta-history's parsed hand), MTT / satellite / bubble spots, continuation values |
| `realize` | Equity realization: exact postflop values at the flop for the Monte Carlo solver (was theta-realize; below) |
| `rare` | Rare-line marking: how often a decision is reached, the 0.1 % rule, the action that led off the solution (was in theta-api) |
| `memory` | Memory estimates before a preflop build: per-node prices (was in theta-api) |
| `play_matrix` | Play vs theta's one-street matrix DCFR with safe re-solving gadgets (was theta-api `play/matrix.rs`) |
| `native`, `embedded`, `abstraction` | theta's data files (`.tdat`, memory-mapped tables), the card abstractions |
| `rangetools`, `grade` | Range tools; decision grading (EV loss, the equilibrium mix; Play and My Hands) |

It re-exports the foundations under their old paths (`theta_preflop::tuning`, `theta_preflop::cards`, ...).

Tests: `cargo test --profile fast-test -p theta-preflop` (realization's tests here use a stub flop solver; those with
real flop solves are theta-api's `tests/realize.rs`).

## Equity realization (`realize`)

theta's Monte Carlo solver can play after the flop with a card abstraction (1024/256/256 buckets) and simple bet
rules. That model is harsh on the player out of position: on 8-max 20bb ChipEV the blinds defend less than Octopi and
GTO Wizard (results/octopi20_2026-12-14). `realize` values the flop with exact 2-way solving instead, the way
equity-realization ("EQR") preflop models work:

1. The preflop tree is built without betting after the flop (`PostflopRules::Off`): a pot that sees a flop is a
   showdown on the dealt board ("check-down").
2. `spots(solver)` lists the ends where two or more players see a flop with chips behind, with the ranges that reach
   them (per hand class, the product of each player's average action probabilities on the way) and how often.
3. `solve_heads_up(spot, flops, settings, flop_solver)` solves a 2-way end exactly on a weighted set of flops
   (`flops(n)`: n draws, in proportion to their weight, from the 44 flop classes of theta's referee set, 22,100 flops
   in all) with a small bet tree (`Bets`, default: flop 33 %, turn 75 %, river check or all-in, all-in as the only
   raise, two bets per street), two flops at a time (`FLOPS_AT_ONCE`), each on every core. The flop solves are the
   caller's `FlopSolver`: a `FlopRequest` (board, pot, effective stack, bets, the two ranges as 1326 combo weights,
   target and iteration limit) in, `FlopEvs` (every hand's postflop and check-down EV, exploitability, iterations)
   out. theta-api passes theta-postflop's `realize::solve_flop_evs` (`theta_api::realize_solve_flop`): DCFR 20
   iterations at a time to the target, 16-bit storage and suit-isomorphic turn / river cards (about 0.7 GB per 20bb
   flop at full ranges), then the same game without bets for the check-down EVs. Per hand class it returns `delta` =
   (postflop EV - check-down EV) / pot, both from the same solve setup, and the range means. The realization factor
   of a class is `R = postflop / check-down`.
4. `compute(solver, settings, round, cache, previous, flop_solver, progress)` builds `mc::realization::Realization`
   for the whole tree: solved ends get their tables; ends reached less often than `min_frequency`, and pots of three
   or more players, get the frequency-weighted mean table of the solved 2-way ends of the same kind (out of
   position or last to act, stack-to-pot class < 1.5 / < 4 / more). The solver adds, per deal, to each player's
   showdown value

       pot * (mean[i] + dev[i][class_i] - 1/(k-1) * sum_{j != i} dev[j][class_j]),   dev = delta - mean

   which is zero-sum on every deal and, averaged over the opponents' hands, gives a class `pot * delta`.
   Tables of zeros (R = 1 everywhere) reproduce the check-down model to the bit (test
   `zero_tables_reproduce_the_check_down`).
5. theta-api runs it as `nash` with `postflop: {"type": "realization"}`: sample `round_iterations` deals, compute the
   tables from the ranges reached, restart the strategy averages (regrets carry on), `rounds` times, then the final
   `iterations` deals. `max_spots` (16) bounds the solved ends per round (most frequent first); `damping` averages each
   end's table with the previous round's; `average` instead keeps the average of all rounds' tables (round r
   weighted r: fictitious play over the tables) and draws other flops each round (`flops_for_round`), so the average
   covers more of the 44; `smooth` shrinks each solved table toward a least-squares fit on hand features (`smooth`,
   `features`: equity against the opponent's range, pair, suited, ranks, gap); the round line reports how far the
   tables and the ends' frequencies still move (convergence). Each round's solved spots are cached (`cache_dir`,
   default `realize` in theta's cache directory (`theta_runtime::cache::realize_dir`, which moves the tables of the
   older `~/.cache/theta/realize` there on first use), keyed by the hand, tree, equity model and settings: `key_of`, `cache_path`): a
   repeat run reads them and samples only the final round.
6. `realize::leafnet`: learned flop values (`postflop: {"type": "leafnet"}`), a small MLP ensemble trained on exact
   single-flop solves that values every 2-way end instantly ([docs/reference/leafnet.md](../../docs/reference/leafnet.md);
   the shipped net is `data/leafnet.tdat`).

### Limits

- **Validation: still not better than the bucket model.** On 8-max 20bb ChipEV the BB defends 44-55 % (first attempt,
  results/realize_2026-12-14) and 53-60 % with 6 averaged, smoothed rounds (results/realize2_2026-12-14; mean gap to
  Octopi 2.72 points per action, 2.66 with 8 rounds; bucket model 1.43); Octopi 66-69 %. What was ruled out there: the
  postflop values (BB realizes 0.717 vs a CO open on all 44 flops, the referee 0.72), the tree (two flop sizes, river
  bets and donks: +0.003 of the pot; full convergence +0.003), flop noise (averaged rounds; at its own final ranges
  theta's BB is within about 2 points of hands of the exact model's best response). The rest is a different
  equilibrium: the blinds jam more and flat less (SB raises 1 % instead of Octopi's 20 %), and Octopi's own BB calls
  lose 0.02-0.3bb with about 6 % of hands under exact postflop play.
- 2-way ends only are solved exactly. Three-way pots use the 2-way kind means: 3-way flop trees are too large to
  solve per preflop spot (BB / CO / BTN at 20bb: 5.9 GB and about 13 CPU-minutes per iteration with one size per
  street; 1.2 GB and 3 CPU-minutes with a bet-or-all-in flop). About 10 % of the flops seen at the end.
- A small bet tree and a sample of flops: the tables carry the error of both (a 4-flop check, BB vs a 30 % range at
  SPR 3.2: river 75 % instead of check / all-in changed the realization by 0.002 of the pot; the flop sample moves
  it more, see results/realize_2026-12-14).
- The postflop solves are chip EV. With ICM or bounties the share of the pot is applied in the model's units (the
  swing of the end's values between winning and losing the pot): a linearisation.
- Card removal between the preflop folders and the flop is ignored (as in the check-down model's class tables).
- A saved `.hrcz` holds the preflop strategies, not the tables.

### Examples and tests

- theta-api `examples/realize_probe.rs`: times one 2-way solve (BETS, FLOOR, TARGET in the environment).
- theta-api `examples/realize_smoothcheck.rs <ranges.json> <octopi|gtow|theta> <per-flop.json> [flops]`: the
  BB-vs-CO referee spot on the 44 flops (per-flop results cached in the JSON file), R per player and per class, the
  BB's calls that lose, and the error of n-flop draws (raw and smoothed) against all 44 (results/realize2_2026-12-14).
  Env BETS, TARGET, MAXIT, AT_ONCE (flops at a time), SKIP, NOBOOT.
- theta-api `examples/leafnet_data.rs` (old generator, its lines are refused by the trainers; use `theta datagen`), theta-preflop `examples/leafnet_train.rs`
  and `examples/leafnet_eval.rs` (the leaf net).
- Tests: `cargo test --profile fast-test -p theta-preflop realize` (a stub flop solver: the requests and the
  aggregation; the flop draws; rounds draw other flops; smoothing keeps what the features explain and shrinks noise;
  the leaf net's file and split), `cargo test --profile fast-test -p theta-api --test realize` (real flops: no bets =
  check-down exactly; a polarized river whose solution is known in closed form) and
  `cargo test --profile fast-test -p theta-preflop realization` (zero tables reproduce the check-down to the bit; the
  adjustments are zero-sum and give each class its delta).
