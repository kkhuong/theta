# How exact is this spot, and solving on from here (2027-01-01)

Asked for by the owner on 2027-01-01. Two things are built on one piece of machinery, `theta_postflop::solver::cut_out`: the part of a solved hand
from one decision on, as a small game of its own.

## What was there already

| Place | What it does | Used here |
|---|---|---|
| `node_values.rs` | each hand's EV and best-response value at a decision, in any storage, with payouts, nodelocks and folded players' cards | yes: the accuracy at a decision is made of it |
| `warm.rs` | two trees walked together, one's numbers written into the other, whatever the storages and the cards left out | yes: putting the solved part back |
| `problem.rs` | nodelocks and bonuses copied from one tree to another | yes: the part keeps them |
| `spots/resolve.rs`, `resolved.rs` | a saved *file* solved again from the start | no: another thing, in spite of the names |
| `spots/runout.rs` | bet sizes that differ by card | no |
| `auto_sizing.rs`, `best_size.rs` | sizes chosen by solving the whole spot once per menu | no: that is what trying a size at one decision avoids |
| Play's gadget (`theta-preflop/play_matrix.rs`) | safe re-solving for a matrix solver, without a turn that still has a river to come | the theory; the solver there cannot take a turn |

So there was no way to solve a part of a postflop tree, and no third way is added beside another.

## The part as a game

`TreeConfig::inside` lets the tree builder begin at a decision inside the hand: it replays the line by the hand's own rules and builds from there. Chips
put in count from the beginning of the hand, so an end of the part is the same end of the hand, and the payout table, the rake and the folded players'
weights are the hand's own, shared and not copied. The ranges are those the solved strategies bring. A part is always f32 with averages; the hand keeps
its storage.

## Is it safe? (A: solving on from here)

Solving a part with the ranges fixed is not safe. The answer is right against those ranges, but the other player may do better by coming to the decision
with *other* hands. Burch, Johanson and Bowling (AAAI 2014) gave the remedy, the resolving gadget: before the part begins, the other player may keep for
each hand what it was worth in the hand as solved. Moravčík et al. (AAAI 2016) made it max-margin; Brown and Sandholm (NeurIPS 2017) put both to work
in Libratus; Kubíček, Lisý and Sandholm (arXiv 2601.17131, 2026) show that the gadget with the blueprint's ranges as a prior does about as well as the unsafe
way and stays safe.

What is built (`Entrance::Guarded`): each player's play is solved on its own. The other player comes with the range he has, and beside it may bring any
hand he was dealt, up to the weight `GUARD_WEIGHT`, or keep what that hand was worth to him at best. Two solves, one for each player.

**Only who has acted is guarded against** (`Game::safe_parts`): a player who has not acted before the decision cannot choose what he comes with. So at the first decision of the spot both
players' play is solved at once, as the ranges come, and gets as exact as asked; after one check OOP's play needs no guard, IP's does. Guarded for nothing, the first decision of a turn stayed at 0.21 %
where 0.1 % was asked, and no second call helped (a review found it; `nobody_is_guarded_against_who_has_not_acted`).

**Measured** with `cargo run --release -p theta-postflop --example solve_on_bench`. Every n-th card behind one line was solved on and put back, all
at once, so that an effect on the whole hand shows. "Whole" is what OOP and IP can each still win, % of the starting pot. "More" is the most any one hand
can win more by coming there than before, % of the pot there. 4 cores, CPU, ranges of 20 to 50 % of hands, target 0.05 % of the pot there.
**These rows are without the operation's check** (below): what is worse after than before would have been put back, or not solved at all.

| Spot | Whole before | as they come: whole after / more | guarded: whole after / more |
|---|---|---|---|
| flop to turn, SPR 4, badly solved (20 iterations) | 16.23 / 13.00 | 15.86 / 12.96, 15.1 | 15.79 / 12.97, 4.1 |
| flop to turn, SPR 16, 60 iterations | 7.67 / 6.39 | 7.66 / 6.26, 3.6 | 7.66 / 6.24, 0.05 |
| turn to river, SPR 3, 20 iterations | 7.94 / 4.33 | 7.55 / 4.04, 12.9 | 7.55 / 4.04, 1.6 |
| the same, 300 iterations | 0.061 / 0.064 | 0.059 / 0.060, 1.1 | 0.058 / 0.058, 0.3 |
| turn to river, short (SPR 0.75), 20 iterations | 1.82 / 1.21 | 1.63 / 1.07, 6.1 | 1.63 / 1.08, 0.9 |
| turn to river, ICM bubble, 20 iterations | 9.64 / 7.18 | 9.36 / 6.89, 13.5 | 9.36 / 6.89, 2.0 |
| turn to river, tiny ranges, 20 iterations | 3.84 / 2.77 | 2.91 / 2.69, 13.0 | 2.99 / 2.70, 5.6 |
| **tiny ranges, well solved (300)** | 0.013 / 0.010 | **0.016 / 0.117**, 4.2 | 0.015 / 0.012, 0.1 |

The last row is why it is guarded: with the ranges as they come a solved hand got ten times worse. (Its 0.012 is a target of 0.05 % met on a spot that was
more exact than that; the operation leaves such a decision alone.) Badly solved hands gain the same both ways.

**What it costs:** two solves instead of one, and a part that is not always brought to 0 at the decision itself. The tree's ranges leave, for instance, 0.3 %
or, where a line is rare, 0.9 % there, because closing the rest would let another hand win more. The screen shows that number and says why.

**And it is checked every time.** In a game with payouts the gadget is no proof (the sum of the two players' prizes is not fixed), and every solve stops somewhere.
So `postflop_solve_on` measures the whole hand before and after. Where the hand is less exact than before, by the average
or by the weaker side that a solve shows, or the decision is no more exact, the old numbers go back and the answer says so. Until 2027-01-02 each player's best response was judged by itself: then a hand that
gained 0.031 on one side and lost 0.005 on the other was refused, with a decision that would have gone from 9.4 to 1.9 %, and the answer said it "would not have been better".

The operation itself on the spot of the last row, all 48 rivers behind "bet 66, call" one after another, each on top of the last (chips; the mean of both
players' gains, % of the pot; counted with the check as it was until 2027-01-02):

| The hand | accuracy asked | put in / went back / exact already | whole hand |
|---|---|---|---|
| 300 iterations | 0.1 (the default) | 0 / 0 / 48 | 0.0111, unchanged |
| 300 iterations | 0.0005 | 36 / 2 / 10 | 0.0111 to 0.0068 |
| 20 iterations | 0.1 | 37 / 9 / 2 | 3.32 to 2.16 |

0.001 % of the pot counts as rounding, per call.

## Other sizes at a decision (B)

`postflop_other_sizes` solves the part twice, with the tree's sizes and with the new ones beside them, both as the ranges come and to the same accuracy. Nothing goes into the hand, so
there is nothing to guard: the question is what this decision would look like, not what the whole hand may safely play. The part with the tree's sizes is solved again too, because the
hand's own numbers there are only as exact as the hand is; their error would be counted as the size's worth.

**What it does not know:** in a hand that has the size, both players come to the decision with other ranges. Measured with `solve_on_bench sizes`: OOP's bet of 125 % of the pot (50 % in the
short spot) after two checks, tried at one card, against the whole hand solved with that size on every card.

| Spot (hands exact to, % of the pot) | The size is bet: tried | in the whole hand | OOP's EV, % of the pot: tried | in the whole hand |
|---|---|---|---|---|
| turn to river, SPR 3 (0.07) | 22.3, 22.8, 19.1, 5.1, 0.0, 1.3 % | 18.8, 20.2, 17.8, 3.0, 0.1, 1.1 % | 56.9, 56.9, 55.6, 56.7, 50.7, 55.6 | 57.6, 57.4, 54.7, 56.8, 50.5, 56.2 |
| turn to river, short (0.01) | 0.6, 2.9, 0.5, 1.6, 0.9, 10.5 % | 0.1, 1.8, 0.0, 0.6, 0.1, 7.4 % | 0.1 apart at most | |
| turn to river, ICM bubble (0.05) | 0.0 to 0.5 % | 0.0 to 0.7 % | 0.1 apart at most | |
| **flop to turn, SPR 4 (1.05)** | 26.0, 15.1, 21.5, 35.9, 14.6 % | **13.1, 7.9, 9.1, 18.5, 7.2 %** | 52.1, 49.3, 50.9, 53.0, 52.4 | 50.8, 48.1, 49.5, 51.3, 51.3 |
| flop to turn, SPR 16 (1.6) | 11.2, 11.7, 3.3, 0.0, 1.9 % | 7.3, 8.7, 6.3, 2.6, 3.7 % | 48.5, 48.8, 53.0, 52.2, 38.9 | 48.1, 48.5, 52.7, 51.4, 38.7 |
| **turn to river, tiny ranges (0.01)** | 0.0, 0.1, 0.0, 0.0, 0.0, 8.3 % | **12.4, 14.2, 12.4, 11.0, 1.9, 19.2 %** | 79.8, 77.7, 79.8, 80.5, 25.1, 90.0 | 77.1, 74.1, 77.1, 77.8, 24.4, 90.3 |

Then over every card of eight spots, hands exact to 0.01 % (the flop: 0.08 %). How far OOP's EV (% of the pot) and how often he bets the size (points) are from the whole hand, at the
middle card / at the worst:

| Spot | 125 % added: EV | used | 50 % added: EV | used | 125 % in a tree with one river bet: EV | used |
|---|---|---|---|---|---|---|
| turn to river, SPR 3 | 0.3 / 1.0 | 1.7 / 10.2 | 0.2 / 0.3 | 1.9 / 4.5 | 0.2 / 1.5 | 2.1 / 16.8 |
| Kh9h5d2d, SPR 2.5 | 0.0 / 0.3 | 1.0 / 3.6 | 0.0 / 0.2 | 1.6 / 4.4 | 0.3 / 0.7 | 1.9 / 6.7 |
| 7s6s2hQd, SPR 4 | 0.2 / 1.0 | 3.7 / 9.1 | 0.1 / 0.3 | 2.0 / 6.9 | 0.9 / 1.5 | 7.0 / 13.6 |
| Ac8d3hJs, tight ranges, SPR 1.5 | 0.1 / 0.3 | 0.5 / 6.3 | 0.1 / 0.2 | 0.1 / 7.4 | 0.0 / 0.4 | 0.9 / 8.8 |
| TdTs4c6h, SPR 3 | 0.2 / 1.1 | 0.9 / 6.2 | 0.0 / 0.3 | 0.5 / 2.4 | 0.4 / 1.6 | 2.3 / 11.5 |
| ICM bubble | 0.1 / 0.7 | 0.3 / 2.0 | 0.4 / 1.2 | 3.9 / 22.9 | 0.5 / 1.8 | 1.7 / 5.9 |
| flop to turn, SPR 4 (10 cards, the size at this decision alone) | 1.1 / 1.9 | 4.8 / 7.4 | | | | |
| **ranges of a few hands** | 3.0 / 4.3 | 6.1 / 16.4 | 0.7 / 3.2 | 4.6 / 38.6 | 0.9 / 10.5 | 19.1 / 31.8 |

The whole hand has the size at every river bet of both players, as somebody adds it to the sizes. A review counted again with a tree of its own and found 3.2 % of the pot on one river with
ordinary ranges, more than any of these. So neither number is safe: a size that is worth less than that here may be worth nothing. With ranges of a few hands the whole answer turns on single
combos. Every answer and the dialog say so, with these numbers, and give no verdict where the solves or the hand are not exact to 1 % of the pot. Whoever wants to be sure solves the hand with the size in it.

**A way to come closer (proposed, not built):** solve the whole hand with the size added, started from the answer there is (`theta_postflop::warm`) and stopped when the decision is exact enough. The ranges then move
too. What it would save against a solve from nothing is not measured.

A reader counted once more, as the app asks (the decision by its path): over 12 rivers the answer said "better" 11 times, and in 10 of them a hand solved with the size was worth less. So after
the first decision nothing under a measured limit is called better or worse (`too_close_to_tell`), and whether a decision is the first is asked of its path, never of how the call named it.
Under payouts that limit is of what the pot is worth to the player who acts (`theta-study/src/equity.rs: pot_swing`, as the quiz holds a loss); how exact a solve is stays in % of what it is
worth to the two on average, as every accuracy.

**The limit** was 3 % of the pot until a reader tried 75 % in trees whose only bet is 10 %: "better" by 3.2 %, and worse in the whole hand. Measured with `solve_on_bench far`: nine turns, after
two checks, trees with one river bet of 10, 25, 50, 100 or 250 % and another size of 10 to 200 % tried, every third river (every fourth without the all-in), all hands exact to 0.05 %; against the whole
hand with the size at every river bet of both players. The largest difference of OOP's EV, % of the pot, by how many times larger or smaller the size is than the nearest of the tree (the
all-in counts as one), ordinary ranges (eight of the turns):

| Times larger or smaller | The tree has the all-in | It has not | The limits (`RANGES_OFF`) |
|---|---|---|---|
| up to 1.9 | 2.8 | 6.1 | 3 / 7 |
| up to 2.9 | 5.9 | 13.3 | 6 / 14 |
| more | 7.9 | 25.9 | 8 / 26 |

With the all-in there, 3 % for all called a size better in 7 of the 196 pairs at the river where it seemed to win most, and in 4 of them it lost in the whole hand; with these limits in none, but none is called better
either: after the first decision a size has to win a lot before this can say so. Two things make the difference. With the size at this one decision alone (`here`) it is up to 4.6 % with the all-in and 18 %
without: the other ranges. The rest is that the other player has the size too, which a part solved on its own does not give him. Ranges of a few hands (the ninth turn) were off by up to 17 % with
the all-in and 90 % without, so there no limit holds; the note says so. Raises were not measured and go by the same limits.

At the first decision of a spot there is no difference, and a test holds the two together there.

## What a number promises

- "Accurate to x % of the pot here" is what a player can still win from this decision on **against the ranges that come here**. It is not the accuracy of the hand,
  which stands beside it after solving on.
- Where the betting comes less than 0.1 % of the time, the decision has the mark and the words of the rare spots before the flop: `not_solved_yet` while
  more than 1 % of the pot there can be won, then `rare_line`: solved, for ranges that hardly ever come.
- Solving on does not make the ranges better. They are those of the hand as it was solved. A reader measured it over 20 rivers, before and after solving on, against the exact hand:

  | The whole hand exact to | EV off, % of the pot | Frequencies off, points |
  |---|---|---|
  | 14.9 % | 7.0 to 6.7 | 31 to 17 |
  | 4.8 % | 6.2 to 6.5 | 13 to 10 |
  | 2.2 % | 3.0 to 3.1 | 10 to 7 |
  | 0.37 % | 0.59 to 0.59 | 1.9 to 1.7 |

  The play gets better, the EVs do not. So above 1 % for the whole hand every answer that calls a decision solved says whose hands come there (`ranges_text`).

## In a file

Decided: **the file carries it, and the format does not change.** What was solved on is strategies and regrets in the places the format has for them; the whole
hand's accuracy in the file is measured with them, and `changes` names the decision with its accuracy before and after. An older Theta opens such a file and shows
the right play, so there is nothing for it to refuse. Going on with the whole solve starts from the new play.

## What it touches, and what would notice

| | |
|---|---|
| payoffs | chips, rake, ICM, an all-in for less: `gains_at_brute.rs` counts all by hand; `solve_on.rs` solves on in each |
| storage | f32, 16 bits, low memory, compact, compact with averages: `every_storage_takes_the_answer` |
| cards left out | a part at a left-out card, a hand more or less reduced than its part: `every_decision_can_be_cut_out` |
| nodelocks, player models, folded cards | kept, and all together with ICM. A lock of a PioSolver command and a trusted read are refused with the reason |
| the rest of the hand | bit for bit as it was: `the_decision_gets_exact_and_the_hand_no_worse` |
| a new size's ends | paid by the spot's own model anew: `at_the_first_decision_it_is_the_whole_spot_with_the_size`, chips and ICM |
| devices | the CPU only. A river takes 5 to 60 ms and a turn 1 to 3 s on 4 cores; the graphics card was **not measured** |
| three and more players | not built, see below |

**Three players.** The accuracy at a decision is not the same code: `multiway` has its own tree, walks and storages, and no reader of best responses at a decision below
the root. It needs that reader (the walk exists, for the root), and the gains are then each player's against both others. Solving on safely is open for three
players: no gadget has the two-player guarantee, and only a check afterwards (Li and Huang, arXiv 2611.25981, 2026) is known.

**What it is solved on to** (the owner, 2 January 2027: "solve on from here should always use the same accuracy setting that it started with"): the target and the iterations of the spot's own solve, by the one rule
for every operation that solves a spot again (`spots/aim.rs: goal`), as % of the pot at the decision. Until then it was 0.1 %, whatever the hand had been solved to. A trial of other sizes is a
question of its own and keeps 0.1 % (`other_sizes.rs: TRIAL_ACCURACY_PCT`).
