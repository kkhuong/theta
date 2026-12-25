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

The last one is no bad input and reaches ordinary use of the API, CLI and MCP (the app's full form sends chips and is exact; its quick tournament form sends the amounts typed in). 8-handed, 10bb, ChipEV,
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
   against Monte Carlo's 91, 1 / 1 / 1 / 10bb, no ante; with a big blind ante of 1bb 62 against 122, 0.6bb: the review's table).
   Should such tables go to the Monte Carlo engine, or get a warning?
3. **Several short all-ins that together make a full raise.** The engine measures an all-in against the last full raise, so a player who had
   already called the first short all-in may re-raise when the second one completes it. The TDA rule looks at what that player faces.
   By that rule the engine is wrong here: see the review. **Decided 2026-12-24: the TDA rule**, `results/tda_raises_2026-12-24`.
4. **Tournament ICM below 100 players elsewhere** uses HRC's integral. DE-ICM is more accurate; make it the default there too?

## Not covered

Realization and leaf-net flop values, betting after the flop beyond a short run, card abstractions, frequency locks, branches, live sessions,
player models through the API, continuation values, bunching (only that it runs and stays finite), four or more players all-in in the
enumerated engine, large fields beyond three players elsewhere, the readers of theta-study beyond the arguments they share.

## Running it

```
cargo test --profile fast-test -p theta-preflop --test preflop_fuzz --test fuzz_findings
cargo test --profile fast-test -p theta-api --test preflop_bad_input --test preflop_random
THETA_FUZZ_FROM=0 THETA_FUZZ_SEEDS=5000 THETA_FUZZ_PLAYERS=6 cargo test --profile fast-test -p theta-preflop --test preflop_fuzz random_hands_long -- --ignored --nocapture
python3 results/preflop_fuzz_2026-12-24/mutations.py WORKTREE
```

## Independent review (2026-12-24, session_01NocKKL3LVE9SFn715X47qS, of c0996e2fb)

By a session that wrote none of it. The eight fixes are right, main fails all eight finding tests, and ordinary solves keep their
bits. **The review found one more engine bug, more common than the eight, and fixed it. Its commits are unread.**

**How the answers were checked.** Not with `tests/fuzz`: a separate simulator (own chip replay, side pots and hand evaluator) deals cards to
every seat, 400,000 to 2 million hands, and plays the strategies the engine returned; with two players left also an exact best response of its own,
which shares only the engine's table of all-in results. All ChipEV, blinds 0.5 / 1bb unless said.

**Bug 1**, EVs in chips (1bb = 100), `max_active` 3. "Off" is the sum over the seats of the distance to Monte Carlo, which plays four-way pots:

| stacks (bb), last two the blinds | ante | main: big blind | here | Monte Carlo | off, main | off, here |
|---|---|---|---|---|---|---|
| 1 / 1 / 1 / 10 | none | 944.5 | 993.5 | 991.3 | 94 | 14 |
| 1 / 0.8 / 0.6 / 20 | none | 1911.2 | 1994.3 | 1990.7 | 159 | 22 |
| 1.125 x3 / 12 | 0.125bb each | 1104.6 | 1206.3 | 1195.4 | 182 | 64 |
| 1 / 1 / 1 / 10 | big blind 1bb, blind first or ante first | 802.4 | 943.7 | 922.8 | 241 | 121 |
| 1 / 1 / 1 / 10 / 8 | none | 705.0 | 710.5 | 779.6 | 174 | 143 |
| 1 / 10 / 1 / 1 / 10 | none | 906.8 | 914.1 | 976.0 | 190 | 183 |
| 1 / 1 / 1 / 10, dead small blind | none | 978.8 | 983.3 | 983.5 | 10 | 1 |
| 1 / 1 / 10, `max_active` 2 | none | 901.8 | 1014.6 | 995.0 | 186 | 72 |
| 5 / 5 / 5 / 10 (control) | none | 962.7 | 962.7 | 961.2 | 4 | 4 |

The simulator agrees with the engine's EV of its own strategies within 1.9 chips everywhere (0.02bb: with three or more players the engine's
model of folded hands is not exact). So the fold of a free check is gone, and what is left is the limit on players in a pot (question 2): **up to 0.6bb for one seat,
and in the tables with a second big stack the fix hardly helps.** The Monte Carlo engine with `max_active` 3 had bug 1 too and is fixed with it.

**Bugs 2 to 8.** Two players left: after the fixes the EVs and exploitabilities of bugs 3, 5 and 6 (11 cases, 0 to 200 iterations, nodelocks of 0 %, 50 % and
100 %) and of bug 2's long CFR+ run equal the review's own to all three decimals shown; main is off by up to 1.6 chips after 200 iterations (bug 5, 10bb) or
gives an error. Bugs 4, 7 and 8, three and four players: the simulator agrees within 2.5 standard errors; the wrong pot of bug 7 lies behind a fold
that is hardly ever played, so its EVs move little. The stated causes are the ones in the code.

**What else changes.** 93 hands on main and here, every number of the full answer compared: 2 to 9 players, 5 to 100bb, equal and unequal stacks, four ante types,
ChipEV, rake, ICM, progressive bounties, satellites, tournament ICM, FGS, all-in or fold and raise trees, nodelocks before and after, CFR+, Monte Carlo: the same bits,
before and after the review's fixes, but for one hand that main refuses (item 1 below).
The same in HRC mode, with the hands of bugs 1, 5, 7 and 8 added.
One answer became a refusal: three players all-in from the antes and a big blind with a free check (1 / 1 / 1 / 10bb, ante 1bb each). Main folded the big blind;
the enumerated engine has no four-way pot, and the message now names the Monte Carlo engine.

**Found and fixed by the review**

1. **Raise trees with the bunching effect (the default) were given up**: "children outweigh the node". 18 of 240 random ordinary hands (3 to 6 players, 5 to 150bb,
   ante none, 0.125bb each or 1bb from the big blind, ChipEV and ICM, 30 iterations), on main too. The check allows a node's children half its weight more; at nodes reached about
   once in 100,000 hands the folded hands move more than that. An absolute allowance was added: 0 of 240 now, no solved hand changed (replaced since: larger tables still failed, see the second review). The search missed it
   because it ran three iterations with bunching and its raise trees are seldom ordinary ones. The totals of a node's showdowns exceed the node by up to 0.05 of all hands in
   such trees; that is the bunching model, older than this branch, and the EVs still share out all the money. One such hand against the simulator: 0.02bb.
2. **The merge did not compile**, without a conflict: `combine_totals` had a new argument, and `theta-mc-seed-merge` and `theta-fgs-gpu` add four calls of it. It has its
   old arguments again.
3. **The rounding warning** was only in `nash`'s own answer (JSON `warnings` and the text). Now also in every result of a live session, and for FGS's `next_level`. Still silent,
   and said so in USAGE.md: `tree_preview`, `hand_config`, `preflop_memory`, `bubble_factors`. The app does not show the warnings of a preflop solve on screen.
4. **`both_engines_agree`** skipped every error and compared 5 of 10 hands. It skips only hands where nobody can act, runs 20 seeds and fails when too few are compared.
5. **The bad-input test needed more than 13.5 GB** and was killed when run alone on a machine with 15 GB: a flop subtree with exact hands and a range spoilt to every hand
   takes 4 GB, and the calls run side by side. That case now starts on the turn: 1.4 GB, 4 s instead of 14 s, no call over 2 s here.

**The reference** (`tests/fuzz`). Side pots, ties, knock-outs, two busts at once and dead blinds are written from the rules, and the simulator agrees with them. It shares
three rules with the engine and cannot find an error in them: when a short all-in reopens the betting (question 3); that behind a straddle all-in for less, callers
owe the big blind and not the whole straddle; the weights of folds with three or more players (the simulator does check those).

**Question 3, the TDA rule.** Rule 49A of the 2026 rules (version 1.1, https://www.pokertda.com/view-poker-tda-rules/): "an all-in wager (or cumulative multiple short all-ins) totaling
less than a full bet or raise will not reopen betting for players who have already acted and are not facing at least a full bet or raise when the action returns to them", and "the
minimum raise is always the last full valid bet or raise of the round". Example: raise to 2bb, all-in 2.5bb, button calls 2.5bb, all-in 3.2bb, the raiser calls. The button faces
0.7bb, less than a full raise of 1bb: no raise by the TDA rule, and the engine offers one. It is wrong there, not a variant the TDA rule permits. The raiser, who
faces 1.2bb, may raise by both. The smallest re-raise after it differs too: to 4.4bb in the engine, 4.2bb by the rule. The Illustration Addendum was not read.

**The refusals.** Valid calls tried on both sides give the same answers: 9e12 chips, blinds of 0.01 / 0.02, equal blinds, no small blind, ten stacks, bounties of 0, bubble factors without
blinds, a ladder of a million entries, a field of 100,000. Two odd calls are refused now: a small blind above the big blind with `skip_sb` (nobody posts it), and
`mtt_stacks` with a big blind of 0. The app sends neither.

**The merges** (trial, not pushed): `theta-merge-train-20261224`, then `theta-fgs-auto-depth` 29279339d, `theta-mc-seed-merge` e0d29075, `theta-fgs-gpu` 062ec50b, `theta-fgs-postflop-seating` 80693a079,
then this branch. This branch's only conflict is in `theta-study/src/equity.rs` with `theta-fgs-auto-depth`: keep both (its `let depth = fgs_depth(..)` line and this branch's checked `next_level`).
On the merged tree, CubeCL on software Vulkan: the kernels' own tests pass (44), Monte Carlo on the GPU (`gpu_only`, 300,000 deals) gives the hands of the eight bugs the CPU's tree and EVs
within 0.9 chips of the mean of two CPU runs, which are up to 0.7 chips apart; FGS to depth 2 with 5 and 6 players, short stacks and equal blinds, gives the CPU's bits. Not run on the merge: the whole workspace suite, Metal, CUDA.

**Gates** on the review's code: the CPU workspace suite, 1,769 passed, 0 failed (the test in item 5 changed after it and was run by itself); macOS arm64 and Windows type-checks, no warnings; clippy, no new
warning; check-docs, check-arch, both scans clean. The 15 planted bugs were run again
on the review's code: all caught.
Owed: a reader for the review's commits, and on the Mac the `nash_gpu` line under "GPU twins".

## Second review: the review's commits (2026-12-24, session_01NocKKNr1gTBFHvgxh4qsu5, of c0996e2fb..61a627ac6)

By a session that wrote none of it. **The live warnings, the test of both engines, the smaller bad-input case and the docs are right. The allowance of
e84ef33c was not enough and is replaced, and one more fault that gave up ordinary hands is fixed. Those commits are unread.**

**Is the excess only the folders' conditioning? Yes.** 99 random hands (90 with 3 to 6 players, 9 with 7 to 9; 5 to 150bb, 8 to 45bb with 7 or more; ante none, 0.1bb or 0.125bb each,
or 1bb from the big blind; ChipEV and ICM; 30 iterations) were solved with the bunching effect, then got the plain tables back with their strategies untouched. Every node then
adds up: the largest excess is 2e-15 per class and 2e-13 on totals, where HRC's strict check allows 1e-9 and 1e-5. A bookkeeping fault would still be there.

**It grows with the folders**, because each one raises a weight by up to 1326 / 1128 = 1.18 times. Largest excess, as a share of the node's weight, 30 to 100 iterations:

| folders | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|
| ceiling, 1.18 to the power of the folders, less 1 | 18 % | 38 % | 62 % | 91 % | 124 % | 164 % | 210 % |
| measured | 9 % | 27 % | 43 % | 72 % | 33 % | 77 % | 101 % |

How tight the folders fold matters less: the largest excesses came where the tightest folder folds 10 to 60 % of hands.

**The fixed allowance still gave hands up.** One of ten larger tables: 36 / 29 / 11 / 21 / 9 / 24 / 11 / 29 / 8bb, big blind ante 1bb (blind first), ChipEV, `[F, F, F, F, F, F, F, R220, R700]` in
iteration 22: 0.00086 against 0.00051. Now a node that fails the ordinary bound (half its weight, no absolute part) is measured against what its own tables can do
(`Solver::conditioning`), which the conditioning cannot pass. 240 hands of 3 to 6 players (40 iterations) and 12 of 7 to 9 (60): none given up. Only a check changed, no number.

**What the check still catches.** Eight planted faults, 7 hands each; hands stopped:

| planted | half (before) | with the allowance | now | strict, plain tables (new test) |
|---|---|---|---|---|
| a class's child counted twice | 6 | 6 | 6 | 6 |
| a total's child counted twice | 7 | 7 | 7 | 7 |
| a rebuilt showdown keeps its old class weights | 7 | 7 | 7 | 7 |
| a rebuilt showdown keeps its old total | stopped by another check while solving | | | |
| every two-way showdown weighs 1.3 times too much (6 hands) | 6 | 2 | 2 | 6 |
| every two-way showdown weighs 1.02 times too much | 1 | 0 | 0 | 7 |
| the class weights are not divided by their norm | 5 | 1 | 0 | 0: no bookkeeping, the plain tables have no norm |
| a showdown forgets the third player who folded | 1 | 0 | 0 | 0: the quick tests catch it (p8 above) |

So a loose check cannot stand for the strict one. `the_excess_is_only_the_folders_conditioning` does: it solves a hand of nine and one of five and holds them to the strict check with the
plain tables back in.

### One more way a hand was given up

"the solve broke down: a player's best-response gain is NaN": 1 of 39 ordinary hands (3 to 6 players, 8 to 80bb, ante 0.125bb each or 1bb from the big blind, ChipEV and ICM, default bunching, 20 iterations), on
c0996e2fb too (main was not tried). At a showdown after a third player raised and folded, a class counts by all three ranges but is valued by the bunched table. Where the live hands block nearly all of what
that player folds, the table is empty for a class that still counts: a weight without a value. Such a class now has the plain table's value (`End::fill_blocked`;
test `a_class_the_folder_blocks_has_a_value`). Of the same 39 hands 36 keep every bit and two that passed through such a class on the way move by up to 0.003 chips (1bb = 100).

### What the excess does to the values

It is not only a matter of the check. A bunched call carries the conditioning and the fold beside it does not, so **the solve lets the last player fold too seldom**: with an excess, never.
Compared with dealt cards (150,000 deals a node, every folder with cards of their own; 64 nodes where the last player faces a call, the two commonest of each of 32 hands, and the
64 with the largest excess; 3 or more folders in nearly all; the hands above, 100 iterations):

| | nodes | distance in the fold share: engine | call weight kept plain | distance in the raiser's value, in pots: engine | kept plain | noise |
|---|---|---|---|---|---|---|
| commonest, 4 to 6 players | 56 | 1.7 % | 1.1 % | 0.4 % (worst 1.1 %) | 0.2 % (worst 1.2 %) | 0.1 % |
| commonest, 7 to 9 players | 8 | 6.4 % | 2.8 % | 1.6 % (worst 2.4 %) | 0.3 % (worst 0.6 %) | 0.1 % |
| largest excess, 4 to 6 players | 56 | 2.0 % | 0.4 % | 1.0 % (worst 3.9 %) | 0.6 % (worst 2.1 %) | 0.1 % |
| largest excess, 7 to 9 players | 8 | 0 | 0 | 1.2 % (worst 2.7 %) | 1.2 % (worst 2.7 %) | 0.1 % |

Example, nine players, big blind ante 1bb: `[F, F, F, F, F, C100, F, R220, F, R900]`, a pot reached in 17 % of hands: the last player folds 29.8 % in the solve, 36.5 % dealt, 40.5 % without conditioning.

**Decided by the owner and done, 2026-12-24** (`results/preflop_fold_bias_2026-12-24`): the bias is gone. Not by the form asked about below, which is
closer to dealt cards than before but takes the folders out of the call as well; the fold and the call now both know them. The question as it was:

**A question, nothing was changed:** should a class's weight at a bunched showdown be divided by its norm over the ranges that are there, not over all hands? Then each class reaches every end as
often as with the plain tables, which is what solver.md says is meant, the folders still change whom it meets and the board, the strict check holds again, and the values above come
closer to the dealt ones. It would change the numbers of every default solve with folders a little. The bias is older than this branch; Monte Carlo solves do not have it.

**Checks:** all 130 test programs of theta-preflop, theta-api and theta-cli, 637 passed, 0 failed, 19 ignored; clippy, check-arch and both scans clean.
**Not checked:** the quotation of the TDA rule, and the first review's simulator.
