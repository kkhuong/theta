# Random search for wrong answers before the flop (2026-12-24, branch theta-preflop-fuzz)

The postflop engines have had such a search since 2026-12-23 (`theta-reference-fuzz`). This is the one for the preflop solvers, the
payouts and the operations around them: random and hand-picked hands, an independent reference written from the rules, every failure
shrunk to its smallest hand. **Eight engine bugs and nine kinds of bad input were found and fixed.**

**Antes.** The random hands have an ante of 0, 0.1, 0.125, 0.25, 1 or 2bb, from every player or as a big-blind ante (blind first or ante first),
always from the stack. Every result below states its own.

**CPU only.** The three-way updates of the enumerated engine have a Metal twin (`nash_gpu`): see "GPU twins".

## What is found by whom

| code | what |
|---|---|
| `theta-preflop/tests/fuzz/chips.rs` | the hand by the rules, chip by chip: legal actions, side pots, who knocked out whom |
| `fuzz/prizes.rs` | ICM by drawing the finishing order, busts, bounties, milestone seats |
| `fuzz/values.rs` | EVs and best responses from the strategies alone |
| `fuzz/future.rs` | the next hand's seats by the blind rules; FGS against a real solve of the next hand; ICM properties |
| `fuzz/spec.rs`, `fuzz/checks.rs`, `preflop_fuzz.rs` | a seed makes a hand; what must hold; shrinking |
| `theta-preflop/tests/fuzz_findings.rs` | each engine bug at its smallest hand; failed before the fix |
| `theta-api/tests/preflop_bad_input.rs` | every leaf of 25 valid calls replaced by nonsense (several thousand calls), and the bad calls by name |
| `theta-api/tests/preflop_random.rs` | hands saved and read back; the enumerated engine against Monte Carlo |

With two players left the reference is hold'em exactly. With three or more it follows what the enumerated engine documents: a player who
folded without acting leaves no trace, and a fold gets the weight that the other actions leave.

## Engine bugs, by importance

| # | bug | effect | a plain default solve? |
|---|---|---|---|
| 1 | Three players all-in for 1bb or less filled a pot of three, and the big blind, with nothing to pay, was made to fold | stacks 1 / 1 / 1 / 10bb, no ante, ChipEV: big blind 944.5 chips; Monte Carlo, which plays four-way pots, 991.3; now 993.5 | **yes**, with three such stacks (two with `max_active` 2); enumerated engine |
| 2 | Rounding of running sums passed a 1e-12 check | a nodelocked hand or a long CFR+ solve ended with "children outweigh the node" or "end node frequency .. does not match outcomes" (2 of the first 1,800 random hands of the long search, 1 of 1,789 convergence runs) | not seen in one; nodelocks, player models |
| 3 | A nodelock on a closing check before the first iteration (the default of `locks`) | the checked hands were in the showdown twice until the first iteration ended; "hand weight out of range" in some trees | no |
| 4 | Nodelocked action played 0 % that nobody meets | exploitability not a number, `nash` answered with an error | no |
| 5 | `check_nodes: plain`: a checked pot was valued against all the checker's hands, not those that check | EVs off by 0.01bb (42bb deep, no ante) after 10 iterations | no: `auto` never does it with normal blinds |
| 6 | The same with equal blinds | "children outweigh the node" after 1 or 2 iterations | no |
| 7 | A straddler all-in for less than 1bb was folded out of a pot that is checked down | wrong winner in that end | no: straddle and short stack |
| 8 | Behind a button straddle of a short stack a "raise" below the bet was offered | a nonsense action | no: the same |

HRC mode keeps 1, 5, 6, 7 and 8 as HRC has them.

## Bad input, now refused with a reason

| input | before |
|---|---|
| amounts from about 1e17 chips (stacks, splash, blinds) | EVs of -7e16 chips, or a panic. The limit is 1e13 |
| an ante, blind or stack above 0 but under 0.005 chips | read as 0; `bubble_factors` panicked |
| small blind larger than the big blind (`next_level` too) | solved |
| negative bounties, `other_bounty`, satellite `extra` | solved |
| more than ten stacks in `bubble_factors` or `tree_preview` | half a minute for 24, a panic for more |
| `subtree.start` beginning with a character like "é" | panic |
| `mtt_stacks` with a total 1e6 times too large; `payout_ladder` with 1e12 entries | 80 s and 50 million stacks; the ladder was not tried (one prize per place, 1.25e11 of them) |
| `AsAs` in a range | one combo of AA, without a word; now ignored with a warning (HRC mode keeps it) |
| **an ante of 0.125 with a big blind of 1** (the example in USAGE.md) | played as 0.13 without a word; the answer now has a warning |

The last one is no bad input and reaches ordinary use of the API, CLI and MCP (the app sends chips and is exact). 8-handed, 10bb, ChipEV,
`max_active` 2, 300 iterations: with a big blind of 1 and ante 0.125 the first seat jams 16.4 % of the time; with 100 and 12.5, 15.7 %.

## Edge cases

| edge case | covered | result |
|---|---|---|
| 2 to 9 players, 0.01 chips to 300bb, unequal at every seat | yes | right after the fixes |
| less than the ante, the small blind, the big blind; exactly 1bb | yes | bug 1 |
| all-in from a blind or an ante; a call worth less than a call | yes | right |
| side pots of several depths, ties, the odd hundredth | yes, up to 8 in a pot (Monte Carlo), 3 (enumerated) | right, to the hundredth |
| four players all-in from the antes | yes | enumerated engine refuses with a reason; Monte Carlo solves |
| antes: none, everyone's, big blind's (both orders), larger than the stack | yes | right |
| ante on top of the stack | no option of the engine: the caller adds it to the stacks | - |
| dead small blind, small blind 0, equal blinds, straddles, splash | yes | bugs 5 to 8 |
| jam or fold, limps, one or many sizes, "3x", "% of the pot", thresholds | yes | right |
| re-raises that reopen the betting or do not, raises over a short stack | yes | right; see question 3 |
| bet caps | only saved and read back; `tests/bet_caps.rs` covers them | - |
| ChipEV, rake | yes; with rake only that no chips appear | right |
| ICM: one, equal, zero, fewer, more prizes than players; bubbles | yes | right |
| tournament ICM with 0 to 3 players elsewhere | yes | DE-ICM right to 1e-9; HRC's integral (the default under 100) see below |
| satellites, milestone seats, two at the target at once | yes | right |
| bounties: knockout, progressive with factor 0 to 1, covered and covering, split, two busts at once | yes | right |
| mystery bounties | their value only through a knockout bounty | right |
| FGS depth 0 to 2, a player busting next hand, dead blinds next hand | yes | conserves the prizes; the next hand's values within 1.3 of 100 of a real solve |
| FGS in 2-way postflop pots | no: `theta-fgs-postflop-seating` | - |
| nodelocks 0 %, 100 %, mixed, unreachable, a whole player, removed; player models, trust | yes | bugs 2 to 4 |
| frequency locks (Monte Carlo) | bad input only | - |
| chips and prizes conserved in every outcome | yes | right |
| seats renamed, chips scaled, more chips never worth less | ICM only | right |
| exploitability against an independent best response | yes, trees up to 60 nodes | right after bugs 4 to 6 |
| 0 and 1 iteration | yes | right; at 0 the EVs of trees with a fold beside a check are the start of the solve, no answer |
| same bits on 1 and 4 threads | enumerated: yes. Monte Carlo on several threads is not repeatable by design | same bits |
| saved and read back | Monte Carlo, 1,200 hands (`.theta`); the enumerated engine has no saves | same |
| convergence | two players, 1,789 hands, 1,000 iterations | all under 0.2 % of the money |

**HRC's tournament ICM integral** is good to six digits on ordinary stacks, three when one stack is thousands of times another: 0.015bb
beside 200bb came out worth 50.005 where every prize is 50. No ante is involved. `method: "de"` is right there too.

## GPU twins

The Metal kernel of the enumerated engine gets the changes of the reaches and returns sums (`table_rows`, `triple_changes`); neither was
touched and no bug was in them. All eight bugs were in the tree, the reaches and the readers, which the CPU does for both: Metal gets
the fixes with them. The Monte Carlo kernels (`theta-preflop-mc-gpu-fixes`) and FGS on the GPU (`theta-fgs-gpu`) are on other branches; they
build their trees with the same functions. Owed on the Mac: `cargo test --profile fast-test -p theta-preflop --features gpu --lib nash_gpu`.

## Planted bugs

`mutations.py` plants one at a time and runs the quick tests.

All 15 are caught by the quick tests (20 s for the engine and payouts, 15 s for the API, 4 cores).

| | planted bug | caught by |
|---|---|---|
| p1 | the big blind's ante is paid out again in every side pot | hands that failed, random hands, random next hands of fgs, random sampled hands (70 hands) |
| p2 | a caller behind a short big blind pays only the short bet | hands that failed, random hands, random sampled hands (37 hands) |
| p3 | the smallest re-raise adds one big blind, not the last raise | random hands, random sampled hands (2 hands) |
| p4 | two bust at once: the smaller stack finishes higher | random hands, random sampled hands (24 hands) |
| p5 | a dead small blind also with two players left | random payouts |
| p6 | progressive bounty: the winner's own bounty grows by the share paid out | random hands, random sampled hands (27 hands) |
| p7 | a three-way showdown reads the third player's table in another seat order | random hands, random next hands of fgs (2 hands) |
| p8 | a showdown after a third player folded forgets that player's cards | hands that failed, random hands (19 hands) |
| p9 | the best response moves nodelocked hands | random hands (19 hands) |
| p10 | FGS, the next hand never has a dead small blind | random next hands of fgs |
| p11 | Monte Carlo, a player level with the best is ranked above | random sampled hands |
| p12 | milestone satellite: a seat won in the hand is still there for the others | random hands, random sampled hands (4 hands) |
| p13 | tournament ICM of large fields cut off too early | random hands, random sampled hands (11 hands) |
| p14 | ICM of many tables at once: the last prize is lost | random hands, random sampled hands (17 hands) |
| p15 | FGS, the next hand is played without antes | random next hands of fgs |

## The long search

On the fixed engine, seeds in brackets; the refused hands are those where nobody can act or four players are all-in in the enumerated engine.

| search | hands solved | mismatches |
|---|---|---|
| enumerated, 2 to 6 players [10000, 22000) | 11,166 of 12,000 | 0 |
| enumerated, 2 to 9 players [22000, 25000) | 2,691 of 3,000 | 0 |
| Monte Carlo, 2 to 8 players [10000, 40000) | 27,120 of 30,000 | 1, the reference's (below) |
| payouts, 2 to 9 players | 1,000,000 | 0 |
| FGS's next hand against a real solve, 2 to 4 players | 1,500 | 0; largest gap 1.3 of 100 |
| saved and read back; both engines | 1,200; 300 | 0 |
| convergence, 2 players | 1,789 of 2,000 | 0 |

The one mismatch (seed 26149; its smallest hand has an ante of 2bb from every player): the big blind and a button straddler are all-in from antes, the small blind checks half a big blind,
the next player completes to a whole one. The engine lets the small blind raise then; so does the reference now, as nobody has raised.
Other mistakes of the reference on the way: card removal of a player still to act, the odd hundredth of a split pot, best responses that moved
nodelocked hands (the engine keeps them, as documented).

**Gates:** full CPU workspace suite 1,767 passed, 0 failed, 38 ignored; clippy adds no warning; check-arch 0; check-docs, secret and path
scans clean. One golden recorded again (`nash_pushfold_bunching`): only the new warning about its 0.125 ante, no number.

## Questions for the owner (nothing was changed)

1. **Amounts finer than a hundredth of a chip.** Should the engine scale such a hand by itself, so that an ante of 0.125 with a big blind of
   1 is exact? Answers and saved hands of such calls would change slightly.
2. **`max_active` 3 in the enumerated engine.** After fix 1 the third short stack folds where it would call: its EV reads low (84 chips
   against Monte Carlo's 91, 1 / 1 / 1 / 10bb, no ante). Should such tables go to the Monte Carlo engine, or get a warning?
3. **Several short all-ins that together make a full raise.** The engine measures an all-in against the last full raise, so a player who had
   already called the first short all-in may re-raise when the second one completes it. The TDA rule looks at what that player faces.
4. **Tournament ICM below 100 players elsewhere** uses HRC's integral. DE-ICM is more accurate; make it the default there too?

## Not covered

Realization and leaf-net flop values, betting after the flop beyond a short run, card abstractions, frequency locks, branches, live sessions,
player models through the API, continuation values, bunching (only that it runs and stays finite), four or more players all-in in the
enumerated engine, large fields beyond three players elsewhere, the readers of theta-study beyond the arguments they share.
The independent review of this branch is owed.

## Running it

```
cargo test --profile fast-test -p theta-preflop --test preflop_fuzz --test fuzz_findings
cargo test --profile fast-test -p theta-api --test preflop_bad_input --test preflop_random
THETA_FUZZ_FROM=0 THETA_FUZZ_SEEDS=5000 THETA_FUZZ_PLAYERS=6 cargo test --profile fast-test -p theta-preflop --test preflop_fuzz random_hands_long -- --ignored --nocapture
python3 results/preflop_fuzz_2026-12-24/mutations.py WORKTREE
```
