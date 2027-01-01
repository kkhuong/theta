# Badugi sampled solver, first measurements (2026-12-30)

`crates/theta-draw/src/sampler.rs`: external-sampling Monte Carlo CFR with linear weights, one thread, M3 Pro, `fast-test` build. Single runs while other tests ran, so times are rough.

## Recall on the tiny exact game

`TinySpec::mixed()`: 12 cards, 16 deals, one draw of at most one card, pot 20, 40 chips behind. Exact exploitability in chips after 1,000,000 iterations (`recall_cost`).

| Seed | Remembers thrown cards | Remembers only the cards held |
|---|---|---|
| 1 | 0.0155 | 0.0642 |
| 2 | 0.0197 | 0.0631 |
| 3 | 0.0164 | 0.0493 |

Forgetting thrown cards costs about 0.04 chips here, 0.2% of the pot. On a 12-card deck one thrown card matters far more than on 52, so this is likely an upper end for one draw. Not measured for more draws.

## Growth on the full deck

Suit twins tied, pruned draw menu, up to three bets per round, 100 chips each (`full_hand_timing`).

| Draws left | Iterations | Time | Rows stored | Public nodes |
|---|---|---|---|---|
| 1 | 50,000 | 4.0 s | 4.0 M | 2,209 |
| 2 | 5,000 | 4.3 s | 9.2 M | 167,368 |
| 3 | 200 | 9.8 s | 3.3 M | 2,206,445 |

Trying every draw choice at every draw does not scale past one or two draws.

# Cuts that make a full hand fit (later on 2026-12-30)

## Cost of each cut on the tiny exact game

`cut_costs`: `TinySpec::mixed()`, 500,000 iterations, one seed, current cards only.

| Cut | Exploitability (chips) | Time |
|---|---|---|
| None | 0.094 | 2.9 s |
| Merge lines that reach the same state | 0.077 | 2.6 s |
| Try one sampled draw choice per visit | 0.073 | 0.9 s |
| Skip hopeless actions (threshold 5,000) | 0.039 | 0.9 s |
| Sensible draw menu | 3.50 | 1.7 s |
| Two-choice draw menu | 3.38 | 1.3 s |

A skip threshold of 50 cost 0.57. The draw menus are built for 52 cards. On this 12-card deck each rank appears once, so throwing a live card is often right and the menus forbid it. The tiny game cannot price the menus.

## Full deck, one draw left, head to head

`full_deck_matches`: 100 chips each, pot 20, up to three bets, 2,000,000 iterations, 200,000 deals played from both seats. These runs were made before the fix to showdown payoffs after an all-in last draw, which gave wrong payoffs on some of those lines. Rerun before relying on small gaps.

| Challenger | Against | Chips per hand won |
|---|---|---|
| 200 buckets | same, 50,000 iterations | +2.11 ± 0.04 |
| 2,000 buckets | 200 buckets | −0.70 ± 0.03 |
| Every suit class | 200 buckets | −1.95 ± 0.04 |
| Every class, neighbouring draw counts | every class, two choices | +0.18 ± 0.06 |
| Every class, sensible menu, 1,000,000 iterations | every class, two choices | −2.52 ± 0.06 |

At this budget, finer hands lose because each row sees too few deals. This does not show that buckets are better at convergence.

## Growth with the cuts on

`full_hand_timing`: 100 chips, 200 buckets, two draw choices, 300,000 iterations.

| Draws left | Time | Rows | Public nodes |
|---|---|---|---|
| 1 | 2.7 s | 121 k | 1,627 |
| 2 | 9.1 s | 351 k | 4,157 |
| 3 | 22 s | 516 k | 5,752 |

## First full-hand run

`full_hand_learns`: 200 chips each, blinds 5/10. 1,000,000 iterations took 89 s and stored 827 k rows over 10 k public nodes. It won 5.5 ± 0.1 chips per hand from a 100,000-iteration run. On the button, `As2h3d4c` limped 87% of the time and `9s9hJdQc` folded nearly always. The nuts limping that often may be undertraining; not checked.

## Threaded training

`iterate_batched` on 10 threads, batches of 20,000: 4,000,000 iterations in 96 s, about 3.7 times the serial rate. It won 1.16 ± 0.08 chips per hand from the 1,000,000-iteration serial run. `As2h3d4c` now limped 95% of the time, so more training did not remove that. Cause unknown.

## Best-response estimate

`response_gain` trains a responder against the frozen strategy and measures its gain on fresh deals. It is a lower bound on exploitability inside the solver's own buckets and draw menu. On the tiny game it read 11.69 against an exact 11.66, 0.85 against 0.87, and 0.00 against 0.015.

`full_deck_gain`, 200 buckets, responder trained 2,000,000 iterations:

| Game | Iterations | Gain, chips per hand |
|---|---|---|
| One draw left, pot 20, 100 chips | 0.5 M | 3.25 ± 0.04 |
| | 2 M | 0.74 ± 0.03 |
| | 8 M | 0.25 ± 0.02 |
| Full hand, 200 chips, blinds 5/10 | 1 M | 4.01 ± 0.06 |
| | 4 M | 1.03 ± 0.05 |

The full hand is still far from converged at 4 M iterations (about 10 big blinds per 100 hands).

The responder now starts from the strategy it answers. A cold start could report a negative gain. The table above was measured with the cold start. With the warm start, one draw after 1 M iterations reads 1.07 ± 0.03.

## Training variants tried and dropped

One draw left, 1 M iterations, 200 buckets. Gain found by the responder, and chips per hand won from the base run.

| Variant | Gain | Won from base |
|---|---|---|
| Base (linear weights) | 1.07 | |
| Regrets floored at zero | 2.49 | −1.29 |
| Floored, weights $t^2$ | 2.90 | −1.46 |
| Weights $t^2$ | 2.04 | −0.36 |
| New draw rows start on the table's draw | 1.45 | −0.09 |
| One sampled draw choice on the last draw | 1.17 | −0.26 |
| 50 buckets | 2.75 | −0.25 |
| 1,000 buckets | 0.81 | −0.71 |

The last row shows the limit of the estimate: a responder in finer buckets learns less, so the estimate looks better while the strategy plays worse. Compare bucket counts head to head only.

## Why the nuts limps

`predraw_values`: full hand, 200 chips, blinds 5/10, 4 M iterations. Values are net chips per hand for that one hand when both players go on with the trained strategy. Standard errors are about 0.2 to 0.3.

| Hand on the button | Strategy | Limp | Raise |
|---|---|---|---|
| `As2h3d4c` | limps 95% of the time | 58.2 | 56.8 |
| `As2h3d7c` (same bucket) | limps 95% of the time | 50.9 | 50.0 |
| `As2h3dKd` | raises 99% of the time | 15.8 | 16.3 |
| `As2h5dKd` | raises 99% of the time | 13.2 | 16.0 |
| `4s5h8dKc` | raises 97% of the time | 3.1 | 3.8 |
| `TsJhQdKc` | limps 45% / raises 55% of the time | −8.3 | −8.5 |
| `9s9hJdQc` | folds | −13.4 | −13.3 |

Folding is worth −5. Over all hands the button folds 16%, limps 32% and raises 52% of the time. Facing a raise the big blind folds 17%, calls 58% and re-raises 25% of the time. Facing a limp it raises 40% of the time.

Inside this strategy limping the nuts is worth about 1.4 chips more than raising, so the limp is a choice the values support. A likely reason is that the big blind raises limps often [Reasoning]. It may not hold in a less abstracted game.

`TsJhQdKc` plays on although folding is worth 3.3 chips more. Its bucket probably mixes a weak made hand with draws of the same average score.

## Cost of buckets and the draw menu

`abstraction_cost`: one draw left, 100 chips, pot 20, up to four bets, 8 M iterations, 400,000 deals from both seats. Base: 200 buckets, two draw choices. Standard errors about 0.02.

| Challenger | Chips per hand won from base |
|---|---|
| Same, other seed | +0.03 |
| Neighbouring draw counts | −0.05 |
| 1,000 buckets | −0.04 |
| 1,000 buckets, 24 M iterations | +0.09 |
| 50 buckets | −0.10 |

At this budget the abstractions cost under 0.1 chips per hand head to head. Head-to-head play understates what an opponent built to exploit the abstraction could win.

## Buckets split by draw count

`split_cost`: hands whose table draw takes a different number of cards never share a bucket. 200 buckets still. Head to head, 600,000 deals from both seats. The split solver is the challenger.

| Draws | Iterations | Stack | Split vs plain, seeds 1 vs 2 | Split vs plain, seeds 3 vs 4 |
|---|---|---|---|---|
| 1 | 8 M | 100 | +0.049 ± 0.016 | +0.007 ± 0.015 |
| 3 | 6 M | 200 | +0.683 ± 0.030 | +0.658 ± 0.030 |

On one draw the split is inside the seed noise. On three draws it wins about 0.67 chips per hand. The full-hand spec now splits buckets. The Play blueprint is retrained under that spec.

On the first deal of the three-draw run, `TsJhQdKc` facing a limp: the plain solver raised 99.5% of the time and the split solver raised 92.8% of the time. Play-out values of calling and raising were negative for the plain strategy on that hand in the first seed pair and mixed in the second, so those values are too noisy to rank the two strategies. The head-to-head figure is the comparison that counts.

## Blueprint last round against the exact solver

`last_round_against_exact`: one hand per suit class, ranges taken from the unsplit 8 M blueprint, then that last-round strategy graded by exact CFR. Exploitability as a percent of the pot. The exact solver then runs 200 more iterations from a fresh start.

| Pre-draw | After the draw | Draws | Pot | Blueprint | Exact |
|---|---|---|---|---|---|
| limp, check | check, check | 1 vs 1 | 20 | 7.95% | 0.02% |
| limp, check | check, check | pat vs 1 | 20 | 27.46% | 0.01% |
| limp, check | check, check | 1 vs 2 | 20 | 4.81% | 0.02% |
| limp, check | check, check | 2 vs 1 | 20 | 4.91% | 0.02% |
| raise, call | check, check | 1 vs 1 | 40 | 3.14% | 0.01% |
| raise, call | check, check | pat vs 1 | 40 | 6.48% | 0.01% |
| raise, call | check, check | 1 vs 2 | 40 | 3.01% | 0.01% |
| raise, call | check, check | 2 vs 1 | 40 | 5.07% | 0.02% |
| raise, call | check, bet, call | 1 vs 1 | 100 | 1.74% | 0.01% |
| raise, call | check, bet, call | pat vs 1 | 100 | 4.06% | 0.00% |
| raise, call | check, bet, call | 1 vs 2 | 100 | 0.98% | 0.00% |
| raise, call | check, bet, call | 2 vs 1 | 100 | 3.99% | 0.01% |

The worst line is the limped pot, pat against a one-card draw: 27.46% of the pot. Play re-solves the last round exactly from these ranges, so the bot does not play this blueprint last round. The figure is the cost of using the blueprint last round as a study answer.

The same spots on the split 8 M blueprint:

| Pre-draw | After the draw | Draws | Pot | Blueprint | Exact |
|---|---|---|---|---|---|
| limp, check | check, check | 1 vs 1 | 20 | 4.63% | 0.02% |
| limp, check | check, check | pat vs 1 | 20 | 4.79% | 0.00% |
| limp, check | check, check | 1 vs 2 | 20 | 2.81% | 0.02% |
| limp, check | check, check | 2 vs 1 | 20 | 5.48% | 0.02% |
| raise, call | check, check | 1 vs 1 | 40 | 5.21% | 0.01% |
| raise, call | check, check | pat vs 1 | 40 | 6.23% | 0.01% |
| raise, call | check, check | 1 vs 2 | 40 | 2.06% | 0.01% |
| raise, call | check, check | 2 vs 1 | 40 | 7.13% | 0.02% |
| raise, call | check, bet, call | 1 vs 1 | 100 | 1.53% | 0.01% |
| raise, call | check, bet, call | pat vs 1 | 100 | 3.69% | 0.01% |
| raise, call | check, bet, call | 1 vs 2 | 100 | 0.84% | 0.00% |
| raise, call | check, bet, call | 2 vs 1 | 100 | 4.47% | 0.01% |

The limped pat-versus-draw line falls from 27.46% of the pot to 4.79%. The worst split line is a raised pot, two-card draw against a one-card draw: 7.13% of the pot.

## Play blueprint

Unsplit: 8 M iterations, 200 chips, about five minutes including measurement, 25 MB on disk. The warm-started responder (2 M iterations) wins 0.24 ± 0.05 chips per hand. This is not comparable with the cold-start 1.03 above.

Split buckets, same budget, before the burn rule: the warm-started responder wins 0.13 ± 0.05 chips per hand. File `blueprint-v2-200-8000000.bin`, 25 MB.

After the burn rule, the same budget: the warm-started responder wins 0.295 ± 0.053 chips per hand. File `blueprint-v3-200-8000000.bin`, 25 MB.

`blueprint_against_quick`: the blueprint alone, last round included, against the quick bot at 6 iterations per round. 160 deals, each played twice with the cards swapped: −0.4 ± 2.7 chips per hand. The sample is far too small to tell the bots apart.

The same match on the split blueprint, 800 deals, each played twice with the cards swapped: −1.72 ± 1.30 chips per hand. That run used reduced last-round solves and the pre-burn deal. It is still too noisy to separate the bots, and the sign does not favour the blueprint.

After the burn rule, the same match on `blueprint-v3-200-8000000.bin`, 3,200 deals, each played twice with the cards swapped, reduced last-round solves: −0.87 ± 0.64 chips per hand. The error bar still covers zero. The file's stored warm-start gain is 0.295 ± 0.053 chips per hand.

## Other cuts on three draws

`cut_cost_three`: same protocol as the split measurement. Full hand, 200 chips, blinds 5/10, 6,000,000 iterations, 600,000 deals from both seats, two seed pairs. The challenger is the changed spec. A positive number means the change won chips from the current full-hand spec.

| Change | Seeds 1 vs 2 | Seeds 3 vs 4 |
|---|---|---|
| Enumerate every draw choice | +0.068 ± 0.025 | +0.079 ± 0.025 |
| Never skip hopeless actions | +0.149 ± 0.026 | +0.117 ± 0.026 |
| 1,000 buckets | −1.077 ± 0.030 | −1.061 ± 0.030 |
| Neighbouring draw counts | −0.396 ± 0.032 | −0.407 ± 0.032 |

At this budget, sampling one draw choice and skipping hopeless actions each cost a little, and the current spec keeps both because they are what make the hand fit. More buckets and the wider menu lose, as they did on one draw.

These did not fit the same measurement:

| Change | Why |
|---|---|
| Lines kept separate | The public tree is too large. |
| Every hand, no buckets | Stopped at 30,104,092 rows after 1,100,000 iterations. |
| Sensible or all draw choices, with 200 buckets | Refused: buckets need the two-choice or neighbouring menu. |
| Sensible or all draw choices, every hand | The every-hand base hits the row limit before 6,000,000 iterations. |
| Remember thrown cards, twins tied | Refused: tied twins need current cards only. |
| Remember thrown cards, twins untied | Stopped at 31,193,181 rows after 160,000 iterations. |

## 3-way solver

`crates/theta-draw/src/multiway.rs`: the same sampling for three players. Training can run in batches on several threads; the result depends on the batch size and not on the thread count. Graded by an exact best response for each seat, and by a sampled best-response estimate that tracks that exact gain on the tiny game.

| Tiny game | Iterations | Largest gain before | After |
|---|---|---|---|
| Last round, 8 deals, 50 chips | 300 k | 21.2 | 0.085 |
| One draw, 8 deals, 30 chips | 600 k | 26.5 | 0.018 |

`three_way_timing`, full deck, 100 chips, 100 buckets, at most two cards drawn and three bets: two draws left has 45 k public nodes and takes 20 s per 200 k iterations; three draws has 66 k nodes, takes 32 s and stores 2.8 M rows.

`three_way_gain` after the burn rule, same three-draw spec, 100 chips, cap on. Each seat's responder trains 1,000,000 iterations. The gain is a lower bound inside those cuts. Times are the training batches only.

| Iterations | Rows | Seat 0 | Seat 1 | Seat 2 |
|---|---|---|---|---|
| 500,000 | 3,065,651 | 9.23 ± 0.18 | 6.28 ± 0.15 | 8.29 ± 0.15 |
| 2,000,000 | 3,282,594 | 1.55 ± 0.11 | 1.13 ± 0.10 | 1.59 ± 0.11 |
| 6,000,000 | 3,369,177 | −0.14 ± 0.08 | 0.14 ± 0.09 | −0.26 ± 0.09 |

At 6,000,000 iterations the largest seat gain is inside its error bar. This spec draws at most two cards and allows three bets, and its buckets are not split by draw count.
