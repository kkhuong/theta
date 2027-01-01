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

**Measured** with `cargo run --release -p theta-postflop --example solve_on_bench`. Every n-th card behind one line was solved on and put back, all
at once, so that an effect on the whole hand shows. "Whole" is what OOP and IP can each still win, % of the starting pot. "More" is the most any one hand
can win more by coming there than before, % of the pot there. 4 cores, CPU, ranges of 20 to 50 % of hands, target 0.05 % of the pot there.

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
So `postflop_solve_on` measures the whole hand before and after. Where either player can win more against it than before, or the decision is no more exact, the
old numbers go back and the answer says so. The measure is each player's best response against the whole hand, not his gain: a gain also moves with what he
has.

## What a number promises

- "Accurate to x % of the pot here" is what a player can still win from this decision on **against the ranges that come here**. It is not the accuracy of the hand,
  which stands beside it after solving on.
- Where the betting comes less than 0.1 % of the time, the decision has the mark and the words of the rare spots before the flop: `not_solved_yet` while
  more than 1 % of the pot there can be won, then `rare_line`: solved, for ranges that hardly ever come.
- Solving on does not make the ranges better. They are those of the hand as it was solved.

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
| devices | the CPU only. A river takes 5 to 60 ms and a turn 1 to 3 s on 4 cores; the graphics card was **not measured** |
| three and more players | not built, see below |

**Three players.** The accuracy at a decision is not the same code: `multiway` has its own tree, walks and storages, and no reader of best responses at a decision below
the root. It needs that reader (the walk exists, for the root), and the gains are then each player's against both others. Solving on safely is open for three
players: no gadget has the two-player guarantee, and only a check afterwards (Li and Huang, arXiv 2611.25981, 2026) is known.
