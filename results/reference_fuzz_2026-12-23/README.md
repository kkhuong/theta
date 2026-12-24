# Random search for wrong answers (2026-12-23, branch theta-reference-fuzz)

The reference solver of `results/reference_solver_2026-12-23` agreed with the engines on a fixed set of spots. Here it is
extended to what it left out (ICM, bounties, bunching, reduced trees, the betting trees themselves) and run on random
spots with random engine options. **Thirteen engine bugs were found and fixed; one weakness of an opt-in option is left open.**
The defaults (f32, `dcfr`, no live caps) are not affected by any of them, except that ranges with no deal gave a misleading
error (bug 1). The one that reaches an ordinary user is bug 12: the `compact` storage,
which storage `auto` may pick, could report 0.06 % of the pot where the strategies were 2.8 % exploitable, on ranges of a few
combos.

Branch: `theta-reference-solver` (872116ef) with `theta-zero-reach-cubecl-fix` (2359bb3f) and, since
2026-12-24, `theta-dead-rivers-test-bars-1223` (e091e7a86, which holds that day's merge train of main) merged in: dead-card rivers are on by
default here, and rivers are walked in phases.
Code: `crates/theta-postflop/src/reference/fuzz/`, example `examples/reference_fuzz.rs`, regression tests
`tests/fuzz_findings.rs`, `tests/dead_rivers.rs`, `reference::tests::fuzzed`.

**Ante structure: none.** Every spot is postflop; the starting pot is dead money and no ante or blind is modelled.

## What a spot is

A seed fixes everything (`Spec2::random`, `Spec3::random`):

| | 2-way engine | multiway engine |
|---|---|---|
| players | 2 | 3 (80 %), 2 and 4 (10 % each) |
| street | river 78 %, turn 20 %, flop 2 % (bets on the flop only) | river 82 %, turn 16 %, flop 2 % |
| board | random, rainbow, two-tone, monotone, paired, trips, quads, connected, low, high | the same |
| ranges | 1 to about 14 combos, suit-symmetric or not, weights 1 to 1e-4, hands on board cards among them, sometimes both ranges the same | 1 to about 14 combos, on 3 rivers in 10 some combos every player can hold |
| money | pots 4 to 4400, stacks 0.03 to 13 pots, whole and hundredth chips | pots 7.5 to 100, each stack 0 to 7 pots (side pots, players all-in before the flop) |
| menus | 0 to 3 bets (0 % to 300 %), raises, raise levels, donk menus, all-in, cap 0 to 4, all-in threshold, all-in commit, live caps | 0 to 2 bets, raises, all-in, cap 0 to 3, threshold, live caps, rounding, a player who sits out |
| rake | 3, 5 or 10 %, capped, uncapped or cap 0, folds raked or not | 5 or 10 %, the same caps |
| payoffs | chips, ICM with 0 to 4 other stacks, bounties | chips, ICM with other seats, bounties by seat |
| bunching | exact, separable, marginal; 1 or 2 folded players, groups of 1 or 2 | marginal, the same |
| nodelocks | up to 3, at the start or mid-solve, some removed again: everything on the first action, on the last, a pure or mixed row, half the hands or all, at the root or anywhere (unreachable decisions too) | the same |
| solver | 12 CFR variants, pruning, f32 / 16-bit / low memory / compact (levers on, off) / compact_avg, reduced by suits or not, fast isomorphism | 11 algorithms, f32 / 16-bit / low memory, 3 showdown kernels, reduced by suits or not |

## What is checked

- **The tree**: rebuilt from its documentation (`tree2.rs`, `tree3.rs`) and compared decision by decision.
- **One iteration** (2-way DCFR, linear, DCFR+; multiway also CFR+ and plain CFR): the reference takes the engine's regrets
  and sums, makes one pass per player, and every regret and sum must match. Player 1's pass starts from the engine's new
  regrets of player 0, so a tie broken by rounding cannot spread.
- **The readers**: EVs, best responses, exploitability, gain per player, per-hand EVs, and EVs, best responses and weights at
  random decisions, against the reference's own sums over every deal.
- **Strategies**: finite, not negative, summing to 1, nodelocked hands on their rows. Hands holding a dealt card have weight 0.
- **Money**: EVs sum to the pot (no rake, chips).
- **One more property per spot**: save and reload, then 5 more iterations on both (same bits); the same solve on 4 threads (same
  bits); the reduced tree expanded (same strategies); the spot solved reduced and full; a solved game compressed to 16
  bits; an installed best response reaches the best-response value; solved on to 0.3 % of the pot (rivers) or 1 % (turns), and on rivers
  the value compared with the reference's own solve.

Written from scratch for this: ICM by its definition, bounties, bunching weights by listing the folded hands. EVs are compared, not
frequencies, except where the same bits are promised.

### Bars

Shares of the largest payoff (pot + stack, or the prizes). Each term has a checked reason:

| bar | why |
|---|---|
| EVs and best responses 5e-7 (3 players 1e-6), + 1e-7 x (all weight / weight that can be dealt) | f32; card removal subtracts colliding hands, so the error grows with the share that collides (seed 546: 1 in 2500 is left) |
| 2-way, reduced trees in f32 or 16 bits, and fast isomorphism: + the gap between suit twins (their own reach to a decision), measured on the spot, at most 1e-5 | a left-out card is valued as its twin. `tie_suit_twins` keeps twins equal in the compact storages (no allowance there); the others stay equal but for sums added in another order: 5 of 669 edge spots, a hand's EV off by up to 1.8e-6 |
| multiway sums on left-out cards: + the measured gap between twins, itself at most 1e-3, **until `theta-3way-icm-baseline` is merged** | the 3-way twins drift apart (seed 52317, a known bug: below) |
| one iteration: regrets 2e-6 x opponents' weight (3 players 4e-6) + 1e-6 of the regret, sums 2e-6, + 1.01 rounding steps in 16 bits | f32 and the storage's own step |
| GPU: one iteration at twice these (plain f32 3-way: the same as the CPU) | other summation order |

How much of its bar each comparison used at worst (final sweep; 1 would be a mismatch):

| | 2-way | multiway |
|---|---|---|
| EV | 0.22 | 0.25 |
| best response / gain | 0.20 / 0.25 | - / 0.10 |
| exploitability | 0.10 | - |
| EV per hand, at any decision | 0.31 | 0.74 |
| one iteration, regrets | 0.49 | 0.48 |
| one iteration, sums | 0.97 | 0.98 |
| money conserved | 0.12 | 0.04 |

The sums come near 1 because 16-bit sums round by up to one whole step and the bar is 1.01 steps.

## Results

**On main as of 2026-12-24 (merged in), seeds from 700000 on, not used before:**

| | spots | mismatches |
|---|---|---|
| 2-way | 2532 | **0** |
| multiway | 2079 | **0** |
| 2-way edge cases, `dcfr-g3` and `dcfr-g4` among them | 364 | **0** |
| multiway edge cases | 346 | **0** |
| 2-way, river phases off (`THETA_RIVER_PHASES=0`) | 574 | **0** |
| CubeCL, software Vulkan, plain f32: 2-way / 3-way (seeds 0 to 59) | 54 / 44 | **0** |

The suites of the nine crates that use this code pass on it (theta-postflop, -cards, -pio, -payout, -play, -api, -study, -server, -cli).

The sweeps below ran a few hours earlier, before main's merge train came in.

The sweep before it, 2026-12-24, on seeds not used before, 4 cores:

| | spots | mismatches | time |
|---|---|---|---|
| 2-way | 2491: 1913 rivers, 483 turns, 51 flops, 44 refused for having no deal | **0** | 334 s |
| multiway | 2807: 284 with 2 players, 2211 with 3, 230 with 4, 82 refused for having no deal | **0** | 159 s |
| 2-way, `THETA_DEAD_RIVERS=0` | 871 | **0** | 104 s |
| 2-way edge cases | 680 (the table below) | **0**, 1 in the reference | 546 s |
| multiway edge cases | 758 (the table below) | **0** | 424 s |

CubeCL on software Vulkan, before the merge of 2026-12-24 (GPU sources of the branch at 202dd0b8 and before it): 186 2-way and 350 3-way
spots, 0 mismatches.

What the two main sweeps held:

| | 2-way | multiway |
|---|---|---|
| ICM / ICM with bounties | 439 / 239 | 477 / 505 |
| rake | 729 | 813 |
| bunching | 114 exact, 117 separable, 99 marginal | 325 |
| with nodelocks | 845 | 965 |
| unequal stacks | - | 2609 |
| storage | f32 1308, 16-bit 500, low memory 256, compact 261, compact_avg 122 | 16-bit 795, low memory 303 |
| reduced by suits (or dead cards) | 258 | 113 |
| iterations compared | 3665 | 4653 |
| saved and reloaded | 333 | 468 |
| repeated on 4 threads | 336 | 437 |
| solved with the other suit setting | 54 | 403 |
| solved on to a target | 167 | 396 |

### Edge cases

Seeds from 2^40 (`--edge 1`, `gen::EDGE_NAMES`). Each kind is a random spot pushed to one edge.

| edge | how | 2-way / multiway spots | result |
|---|---|---|---|
| 3 to 7 folded players, counted | groups of 1 to 3 (multiway 3 to 6 folded, groups of 1 and 2), the three methods | 92 / 105 | bug 13 found |
| 4 to 7 folded players, sampled deals (multiway 4 to 6) | 20,000 deals; the reference takes the engine's weights and plays the game itself. The weights are compared apart with a listing of all four hands (`sampled_folded_hands_match_the_listing`, within 5 standard errors) | 93 / 103 | covered. Reduced trees showed the bug `theta-bunching-suit-twins` fixes; with its fix in main, none left |
| flops | rainbow, two-tone, monotone, paired and the rest; 0.1 to 15 pots behind; 1 to 3 combos or classes a range | 97 / 109 | covered |
| ICM extremes | almost nothing left, covering everybody, all-in before the flop (multiway), an empty seat, equal prizes, one prize, more prizes than players, prizes of 0, every prize 0 | 97 / 105 | covered |
| odd ranges | one combo each; a range the board blocks (refused); hands out of the same few cards; a board that plays | 69 / 79 played, 34 / 46 refused | covered |
| 0 or 1 iterations | with save and reload, 4 threads, the other suit setting | 97 / 102 | covered. Also `theta-api/tests/stop_and_resume.rs`: stopped after 0, 1, 2, saved, loaded, gone on with to 20: the numbers of the solve that never stopped (2-way in five storages, 3-way in two) |
| long solves on reduced trees | the gain reported against the true gain on the full tree; chip EV, ICM, bunching. 2-way 300 and 1000 iterations; multiway 12 until `TWINS_TIED` | 97 / 107 | 2-way covered. 3-way: the known bug shows (below) |

**Two bugs known from elsewhere are caught** (3-way suit twins; sampled folding weights of suit twins). With their fixes missing and nothing
left out, 1 of 305 multiway and 1 of 258
2-way edge spots fail (edge seeds 500247 and 500016). On a trial merge with `theta-3way-icm-baseline`,
`theta-bunching-suit-twins` and `theta-3way-nodelocks`, all flags set (not committed): 2955 multiway spots and 965 multiway edge spots, 138 of
them long reduced solves, 0 mismatches; both seeds pass. 669 2-way edge spots: 5 over the bar by f32 twins (above), before the allowance for them.

**Every walk that learns goes on below lines the opponent left** (bug 11's kind): read one by one on 2026-12-24 (`fast::walk`, `walk_k`, `walk_si`,
`solver::cfr`, `rnr_walk::hero_walk`, the multiway `cfr`). The Pio walks of theta-pio stop there on purpose, as PioSOLVER does.

The quick test (400 + 400 spots, `reference::tests::fuzzed::random_`) leaves its 19 slowest seeds to the long search and, with 28 edge cases
(`random_edge_cases`), takes about a minute on 4 cores that run other tests beside it.

## Bugs found and fixed

Each has a test that fails without its fix: 1 to 7 and 11 in `tests/fuzz_findings.rs` (1 also through the API, in theta-api's
`postflop_solver.rs`), 8 `pruning_does_not_stall_dcfr`, 9 `tests/dead_rivers.rs`, 10 `compact_sums_rows_store_back_as_they_were`,
12 `a_reduced_compact_solve_reports_its_true_exploitability`, 13 `tests/fuzz_findings.rs`.

| # | bug | effect | reach |
|---|---|---|---|
| 1 | 2-way: ranges that share all their cards (Jd4c against Jd4c) built a game | every EV NaN; `postflop_solve` withheld the result but said "the solve broke down". Now "no deal" | `Game::with_options` and `postflop_solve`. `Game::new` still builds it: theta-pio answers "undefined" there, as PioSOLVER does |
| 2 | A raise at a `max_bet` cap in fractional chips (9.29 + 5 against 14.290000000000001) | the only legal raise missing from the tree | live caps with `chip_unit` 0.01 |
| 3 | 2-way saves of the predictive variants left out the predictions | a reloaded solve goes on differently (it still converges) | `cfr_variant` pcfr+ and its family |
| 4 | Multiway saves of `apcfr+` / `apdcfr+` left out the adaptive step | the same | those algorithms |
| 5 | A compact tree with its rivers built (a node read or nodelocked) judged by its first river card whether rows leave out blocked hands | `expand_isomorphic` panicked | storage compact |
| 6 | The last iterate on 16-bit rows kept sums nothing updated | every reader showed the uniform strategy | refused by `postflop_solve` |
| 7 | MCCFR on 16-bit rows or without sums | panic; now an error | refused by the API |
| 8 | Pruning gave hands that would play a skipped action the mean of the other actions, and the decision above learned from it | `dcfr` stalled up to 0.77 % of the pot (5 of 232 rivers over 0.3 % after 3000 iterations; now 0), `linear` at up to 37 % (now 6 %) | `prune: true`, off by default |
| 9 | Dead-card rivers with bunching: a river stood for the same rank in another suit, which the folded hands can tell apart | EVs off by up to 0.03 chips in 55 on a checked-down spot | `THETA_DEAD_RIVERS=1`, off here |
| 10 | compact_avg saves: a decision whose regrets were all 0 came back with its sums as regrets; sums were rounded again (once more fixed on 2026-12-24 for rows whose largest sum has the code below the top one) | a reloaded solve goes on differently | storage compact_avg (opt-in) |
| 11 | `iro-prm+`: its walk (`walk_si`) skipped subtrees the opponent had left, so our sums there stood still (the zero-reach bug of `results/b200_stall_2026-12-23`, in the one walk that fix had missed) | stalled for good on 7 of 190 small spots, worst 28 % of the pot; now none | `cfr_variant: iro-prm+`, off by default |
| 12 | Compact storage: an 8-bit row drew each entry's rounding from its index, so suit twins with equal regrets rounded apart and the last iterate then played them differently for good, while a reduced tree takes them to be played alike | reported exploitability wrong: 0.06 % said, 2.8 % true (seed 101597); 1 of 231 small reduced spots off by over 0.1 %, now none by over 0.0001 % | storage `compact` (also picked by `auto`) and `compact_avg`, ranges of a few combos |
| 13 | Bunching: a board or hand that the folded players' cards rule out (narrow folding ranges that must hold the card) has weight 0, and was divided by | every EV of the game NaN; `postflop_solve` withheld the result | marginal and separable weights, 2-way and 3-way; needs very narrow folding ranges |

`scripts/check-arch.sh` has a new exception: the rule against a second ICM skips `reference/fuzz/model.rs`, which is a second copy on purpose.
`compact_sums_follow_f32_average` now compares the mean over hands: one hand's largest difference was over its limit for 4 of 16
seeds of the rounding, before and after bug 12's fix.

Bug 9 was fixed at the same time on the dead-card rivers branch (`unmerge_dead_rivers`, which keeps the suit reduction). That version
is the one here.

**Shared code.** 1, 2 and 9 are in the tree build and the bunching set-up, before any kernel, so CPU, Metal and CubeCL all get them. 3, 4, 5, 6, 7, 8, 10
and 11 are CPU storage, saves and options the GPU kernels refuse or do not have.

**Bug 12 was fixed twice, and the other fix stays.** The first fix here (202dd0b8) drew the random bits of an 8-bit code from the value.
`theta-dead-rivers-test-bars-1223` keeps the twins equal instead (`Game::tie_suit_twins`, 037129e1 and 35f62b60). A review compared the
two: both cure the bug, the tie ends less exploitable on long solves (turns, 3000 iterations, 56 cases: 1.36 times less), covers 16-bit
storage with random regrets too, and changes no shader. The sources of 202dd0b8 are therefore gone; its test
(`a_reduced_compact_solve_reports_its_true_exploitability`) stays and passes with the tie alone. **No GPU kernel is changed by this branch.**

Bug 13 is in the weights the host builds, so every kernel gets the fix.

## Left open

- **Pruning with `linear`**: 31 of 232 small rivers over 0.3 % of the pot after 3000 iterations, worst 6 %; none without
  pruning. A skipped action's regret stands still nine iterations in ten, and linear CFR, unlike DCFR, does not shrink
  negative regrets quickly. Discounting skipped rows and scaling up the revisits were tried: neither fixes it. Both options are off by
  default. Refusing the pair would be a small change; it is a product decision. The search skips its convergence check for this pair only.
- **A bug of main whose fix is on another branch.** The search stands aside for it behind a flag, to be set to true when the fix is merged:
  - `spot3::TWINS_TIED` (`theta-3way-icm-baseline`): 3-way suit twins drift apart on reduced trees, fast under tournament payoffs. Seed
    52317 was this bug seen early, and was first put down to f32 rounding here. The flag removes the allowance for it and makes the long
    reduced solves long (300 and 1000 iterations). `Spec3::net_of` then returns `g.ctx.add_back.clone()` twice (that branch reports whole equities).
- `BEST_RESPONSE_HONOURS_LOCKS` in `spot3.rs` is false: this branch has the old multiway best response (finding F1). Set it to true when
  `theta-3way-nodelocks` is merged; the search fails on the first nodelocked spot otherwise.
- `ireg-prm+` does not converge (7 of 153 rivers over 0.3 % after 16000 iterations, worst 89 %): known since
  2026-12-14 and not offered. The eleven others (`iro-prm+` with fix 11): none of 153 rivers; dcfr, dcfr-pf, linear, dcfr+ and `iro-prm+` also none of 37 turns
  (`--family variants`; the six predictive ones were not run to the end on turns).

## Mistakes of the reference and the checks

Found by the same mismatches and corrected; no engine change:

- Seed 52317 (above): a real 3-way bug taken for rounding.
- With every prize 0 the 3-way bar was 0 too, while the values are still net of the test's own baseline (edge seed 2941).
- The reference divided by the weight of a single ruled-out card, as the engine had (edge seed 500471).
- The first version of fix 1 refused the ranges in `Game::new` too and broke seven theta-pio tests. Found by the workspace suite.
- 3-way GPU solvers keep f32 between iterations and round once when they copy back; the reference started from the rounded rows, and
  near a tie that changed a strategy (GPU seed 341). 16-bit spots now take the step in f32. The bars there had been 1000 times too wide.
- A nodelock switches fast isomorphism off; the reloaded game had it on (seed 60001).
- The twin allowance counted frequencies at decisions the hand never comes to, and had no cap.

- The reference's side pots gave a player all-in before the flop no separate claim to the starting pot (multiway seed 10).
- Bunching weights were applied twice in the multiway expected values (seed 12).
- The engine keeps a deal's 1 / (cards to come) out of the regrets below it, the reference has it in them: one factor per decision, now
  taken out before comparing.
- Compact rivers are shared until built, and runouts skipped by fast isomorphism are stale until copied; both documented, and the checks now
  do as the readers do.

## Planted bugs

`mutations/run.py` plants one bug at a time in a worktree and runs the two quick tests (400 + 400 spots). m1 to m7 are the patches of the
first reference; g1 to g3 are in the CubeCL kernels, run by the GPU search.

All 22 are caught (run on the merge of 2026-12-24; m6's patch no longer applied and is planted by the script instead).

| | planted bug | spots that notice | first check |
|---|---|---|---|
| m1 | zero-reach fix undone, fast walk | 22 of 400 2-way | step sum |
| m2 | the same, `walk_k` | 19 of 400 2-way | step sum |
| m3 | the same, f64 walk | 6 of 400 2-way | step sum |
| m4 | card removal at folds | 18 of 400 2-way | EV (f32 reader), best response (f32 reader) |
| m5 | zero-reach fix undone, 3-way | 129 of 400 multiway | 3-way step sum |
| m6 | 3-way chance weight | 55 of 400 multiway | 3-way EV, 3-way hand EV |
| m7 | 3-way uncalled bet | 235 of 400 multiway | 3-way step regret |
| n1 | donk menu offered after the OOP player's own aggression | 3 of 400 2-way | tree |
| n2 | rake cap ignored | 77 of 400 2-way | EV (f32 reader), EV (f64 reader) |
| n3 | 16-bit regrets decoded 0.1 % short | 32 of 400 2-way | step regret |
| n4 | a split bounty goes to one of the winners | 7 of 400 multiway | 3-way EV, 3-way gain |
| n5 | suit isomorphism kept after a card of the suit was dealt (the bug of 2026-12-21) | 3 of 400 2-way | 3-way EV, 3-way hand EV |
| n6 | separable bunching: the hand's own combo not added back in the cross terms | 1 of 400 2-way | EV (f32 reader), EV (f64 reader) |
| n7 | ICM: a busted player gets the last prize instead of the busted players' share | 7 of 400 multiway | 3-way EV, 3-way gain |
| n8 | a nodelock that tells suits apart kept on the reduced tree | 5 of 400 2-way | lock kept |
| n9 | a multiway save loses its nodelocks | 7 of 400 multiway | 3-way save |
| n10 | all-in threshold taken of the pot before the bet | 14 of 400 2-way | tree |
| n11 | 3-way rake cap applied per side pot | 9 of 400 multiway | 3-way EV, 3-way gain |
| n12 | the odd chip of a split 3-way pot vanishes | 64 of 400 multiway | 3-way EV, 3-way hand EV |
| g1 | 2-way kernel: ties pay 1 % less (the plain f32 path, which software Vulkan runs) | 28 GPU spots (40 seeds) | step regret |
| g2 | 3-way kernel, two hands live: the hand's own combo not added back | 6 GPU spots (40 seeds) | 3-way step regret |
| g3 | 3-way kernel, three hands live: a combo all three share not added back | 3 GPU spots (40 seeds) | 3-way step regret |

m3 went unseen until the f64 walk joined the search, and g3 until rivers were added where every player can hold the same combos. g1 is
in the plain f32 path; the double-float path does not run on software Vulkan, and a bug planted there goes unseen here.

## Not covered

- Metal: no Apple GPU here (commands below). CUDA: no NVIDIA GPU here. Software Vulkan runs plain f32 terminal sums, so the kernels'
  double-float paths were not searched, and the 3-way solver's default (double-float) refuses this device.
- Menus by runout (`TreeConfig::runout`), trust (`set_trust`), incentives, warm starts, timed unlocks.
- theta-study's and theta-api's own valuations (MTT ICM, FGS, satellites, progressive bounties, the bounty pool): the bounties here are paid to
  the winner at face value on top of theta-payout's ICM.
- Wide ranges, several bet sizes on several streets, flops with river bets (turn bets in 3 of 10 edge flops): too slow for the reference.
- Convergence with 3 or more players has no guarantee: measured, and failed only above 5 % of the pot.

## Running it

```
cargo test -p theta-postflop --profile fast-test --lib reference::tests::fuzzed::random_      # the quick test
THETA_FUZZ_SEEDS=20000 cargo test -p theta-postflop --profile fast-test --lib reference::tests::fuzzed -- --ignored --nocapture
cargo run -p theta-postflop --profile fast-test --features reference --example reference_fuzz -- --players all --from 0 --to 2000
cargo run -p theta-postflop --profile fast-test --features reference --example reference_fuzz -- --players 2 --one 546
```

Owed on the Mac (no Metal source is changed here; this is the search on the Metal kernels, 40 spots of each kind, `THETA_FUZZ_SEEDS` for more):

```
THETA_GPU_TEST=1 cargo test -p theta-postflop --profile fast-test --features gpu,reference --lib reference::fuzz::gpu -- --nocapture --test-threads 1
```
