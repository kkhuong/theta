# Random search for wrong answers (2026-12-23, branch theta-reference-fuzz)

The reference solver of `results/reference_solver_2026-12-23` agreed with the engines on a fixed set of spots. Here it is
extended to what it left out (ICM, bounties, bunching, reduced trees, the betting trees themselves) and run on random
spots with random engine options. **Ten engine bugs were found and fixed, none in the answer of a plain default solve;
one weakness of an opt-in option is left open.**

Branch: `theta-reference-solver` (872116ef) with `theta-zero-reach-cubecl-fix` (2359bb3f) merged in.
Code: `crates/theta-postflop/src/reference/fuzz/`, example `examples/reference_fuzz.rs`, regression tests
`tests/fuzz_findings.rs`, `tests/dead_rivers.rs`, `reference::tests::fuzzed`.

**Ante structure: none.** Every spot is postflop; the starting pot is dead money and no ante or blind is modelled.

## What a spot is

A seed fixes everything (`Spec2::random`, `Spec3::random`):

| | heads-up engine | multiway engine |
|---|---|---|
| players | 2 | 3 (80 %), 2 and 4 (10 % each) |
| street | river 78 %, turn 20 %, flop 2 % (bets on the flop only) | river 82 %, turn 16 %, flop 2 % |
| board | random, rainbow, two-tone, monotone, paired, trips, quads, connected, low, high | the same |
| ranges | 1 to about 14 combos, suit-symmetric or not, weights 1 to 1e-4, hands on board cards among them, sometimes both ranges the same | 1 to 12 combos |
| money | pots 4 to 4400, stacks 0.03 to 13 pots, whole and hundredth chips | pots 7.5 to 100, each stack 0 to 7 pots (side pots, players all-in before the flop) |
| menus | 0 to 3 bets (0 % to 300 %), raises, raise levels, donk menus, all-in, cap 0 to 4, all-in threshold, all-in commit, live caps | 0 to 2 bets, raises, all-in, cap 0 to 3, threshold, live caps, rounding, a player who sits out |
| rake | 3, 5 or 10 %, capped, uncapped or cap 0, folds raked or not | 5 or 10 %, the same caps |
| payoffs | chips, ICM with 0 to 4 other stacks, bounties | chips, ICM with other seats, bounties by seat |
| bunching | exact, separable, marginal; 1 or 2 folded players, groups of 1 or 2 | marginal, the same |
| nodelocks | up to 3, at the start or mid-solve, some removed again: everything on the first action, on the last, a pure or mixed row, half the hands or all, at the root or anywhere (unreachable decisions too) | the same |
| solver | 12 CFR variants, pruning, f32 / 16-bit / low memory / compact (levers on, off) / compact_avg, reduced by suits or not, fast isomorphism | 11 algorithms, f32 / 16-bit / low memory, 3 showdown kernels, reduced by suits or not |

## What is checked

- **The tree**: rebuilt from its documentation (`tree2.rs`, `tree3.rs`) and compared decision by decision.
- **One iteration** (DCFR, linear, DCFR+, and for multiway CFR+ and plain CFR): the reference takes the engine's regrets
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
| + the largest frequency gap between suit twins, reduced trees only | a reduced tree values a left-out card as its twin; 8- and 16-bit rows round twins apart by a dither (seed 11208: 3e-4) |
| one iteration: regrets 2e-6 x opponents' weight (3 players 4e-6) + 1e-6 of the regret, sums 2e-6, + 1.01 rounding steps in 16 bits | f32 and the storage's own step |
| GPU: twice these | other summation order |

BARS_PLACEHOLDER

## Results

RESULTS_PLACEHOLDER

## Bugs found and fixed

Each was shrunk to its smallest spot; each regression test failed before the fix.

| # | bug | effect | reach |
|---|---|---|---|
| 1 | Heads-up: ranges that share all their cards (Jd4c against Jd4c) built a game | every EV NaN, a target never met | any caller; the multiway engine refused it already |
| 2 | A raise at a `max_bet` cap in fractional chips (9.29 + 5 against 14.290000000000001) | the only legal raise missing from the tree | live caps with `chip_unit` 0.01 |
| 3 | Heads-up saves of the predictive variants left out the predictions | a reloaded solve goes on differently (it still converges) | `cfr_variant` pcfr+ and its family |
| 4 | Multiway saves of `apcfr+` / `apdcfr+` left out the adaptive step | the same | those algorithms |
| 5 | A compact tree with its rivers built (a node read or nodelocked) judged by its first river card whether rows leave out blocked hands | `expand_isomorphic` panicked | storage compact |
| 6 | The last iterate on 16-bit rows kept sums nothing updated | every reader showed the uniform strategy | refused by `postflop_solve` |
| 7 | MCCFR on 16-bit rows or without sums | panic; now an error | refused by the API |
| 8 | Pruning gave hands that would play a skipped action the mean of the other actions, and the decision above learned from it | `dcfr` stalled up to 0.77 % of the pot (5 of 232 rivers over 0.3 % after 3000 iterations; now 0), `linear` at up to 37 % (now 6 %) | `prune: true`, off by default |
| 9 | Dead-card rivers with bunching: a river stood for the same rank in another suit, which the folded hands can tell apart | EVs off by up to 0.03 chips in 55 on a checked-down spot | `THETA_DEAD_RIVERS=1`, off here |
| 10 | compact_avg saves: a decision whose regrets were all 0 came back with its sums as regrets; sums were rounded again | a reloaded solve goes on differently | storage compact_avg (opt-in) |

Bug 9 is already handled on `theta-cloud-dead-rivers-default-1223` (`unmerge_dead_rivers`, which keeps the suit reduction): keep that
branch's version when the two meet.

**Shared code.** 1, 2 and 9 are in the tree build and the bunching set-up, before any kernel, so CPU, Metal and CubeCL all get them. 3, 4, 5, 6, 7, 8 and 10
are CPU storage, saves and options the GPU kernels refuse or do not have. No GPU kernel code changed.

## Left open

- **Pruning with `linear`**: 31 of 232 small rivers over 0.3 % of the pot after 3000 iterations, worst 6 %; none without
  pruning. A skipped action's regret stands still nine iterations in ten, and linear CFR, unlike DCFR, does not shrink
  negative regrets quickly. Discounting skipped rows and scaling up the revisits were tried: neither fixes it. Both options are off by
  default. Refusing the pair would be a small change; it is a product decision. The search skips its convergence check for this pair only.
- `BEST_RESPONSE_HONOURS_LOCKS` in `spot3.rs` is false: this branch has the old multiway best response (finding F1). Set it to true when
  `theta-3way-nodelocks` is merged; the search fails on the first nodelocked spot otherwise.

## Mistakes of the reference and the checks

Found by the same mismatches and corrected; no engine change:

- The reference's side pots gave a player all-in before the flop no separate claim to the starting pot (multiway seed 10).
- Bunching weights were applied twice in the multiway expected values (seed 12).
- The engine keeps a deal's 1 / (cards to come) out of the regrets below it, the reference has it in them: one factor per decision, now
  taken out before comparing.
- Compact rivers are shared until built, and runouts skipped by fast isomorphism are stale until copied; both documented, and the checks now
  do as the readers do.

## Planted bugs

`mutations/run.py` plants one bug at a time in a worktree and runs the two quick tests (400 + 400 spots). m1 to m7 are the patches of the
first reference.

MUTATIONS_PLACEHOLDER

## Not covered

- Metal: no Apple GPU here (command below). CUDA: no NVIDIA GPU here.
- Menus by runout (`TreeConfig::runout`), trust (`set_trust`), incentives, warm starts, timed unlocks.
- Sampled folded ranges (four or more folded players) and exact groups of three.
- theta-study's and theta-api's own valuations (MTT ICM, FGS, satellites, progressive bounties, the bounty pool): the bounties here are paid to
  the winner at face value on top of theta-payout's ICM.
- Wide ranges, several bet sizes on several streets, flops with turn or river bets: too slow for the reference.
- Convergence with 3 or more players has no guarantee: measured, and failed only above 5 % of the pot.

## Running it

```
cargo test -p theta-postflop --profile fast-test --lib reference::tests::fuzzed::random_      # the quick test
THETA_FUZZ_SEEDS=20000 cargo test -p theta-postflop --profile fast-test --lib reference::tests::fuzzed -- --ignored --nocapture
cargo run -p theta-postflop --profile fast-test --features reference --example reference_fuzz -- --players all --from 0 --to 2000
cargo run -p theta-postflop --profile fast-test --features reference --example reference_fuzz -- --players 2 --one 546
```

On the Mac (owed; 40 spots of each kind, `THETA_FUZZ_SEEDS` for more):

```
THETA_GPU_TEST=1 cargo test -p theta-postflop --profile fast-test --features gpu,reference --lib reference::fuzz::gpu -- --nocapture --test-threads 1
```
