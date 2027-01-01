# GTOpen's solver beside Theta's: what computes (January 2027)

[GTOpen](https://github.com/MatthewPDingle/GTOpen) (Apache-2.0, by Matthew P. Dingle and contributors) is a public poker solver. We read version 1.133.1 (`9d951ccdb`), ran it,
and asked three things: who is right where we differ, which of the mistakes it has mended do we still have, and what does it do better. Nothing of its code is in Theta.
What explains and teaches (WHY, models, My Hands, Practice, reports) is another document. Solving times and nine real flops, turns and rivers were compared before:
[side by side, 2026-12-29](../../results/gtopen_side_by_side_2026-12-29/README.md).

**In short**
- **The rules and payoffs are the same** wherever both can play the spot, but for how a rake cap is shared among side pots. A third count, written for this, agrees with both.
- **Before the flop Theta's EVs are the closer ones.** Each program's all-in strategy was played with real cards: Theta's EVs were right to about 0.001 bb, GTOpen's to 0.01 bb.
- **Two faults of Theta's found through GTOpen's change log, both mended.** Neither gave a wrong number for a spot typed correctly.
- **The best thing to learn from:** it counts a four-player showdown without going through every deal. A wide river took it 0.2 s and Theta 7.8 s.

## Numbers

Scripts, settings and tables: [results/gtopen_solver_2027-01-01](../../results/gtopen_solver_2027-01-01/README.md).

| Checked | How | Result |
|---|---|---|
| Ends of a hand before the flop, Theta | 20 chosen hands and 713 random ones of 2 to 5 players: stacks, side pots, rake, ICM, bounties, a field elsewhere, satellites, straddles, three kinds of ante, short blinds; every end against our own count | the same, to the last hundredth of a chip that a split leaves |
| Rivers of 2, 3 and 4 players | 15 spots; each strategy put into a tree of our own, EVs and best responses over every deal | Theta 15 of 15. GTOpen 11 of the 12 it can play; the twelfth is the rake cap below |
| Push or fold, 3 players: chips, prizes, bounties, rake | 7 spots, both programs | jams within 1.3 points of each other |
| Real tables: 8 at a final table (equal and mixed stacks), 6 at the bubble of a field, 6 with progressive bounties | both programs, then real cards | most jams within 2 to 3.5 points; one 6 (small blind, mixed stacks: 98 % and 92 %) |
| A wide river of 4 players | both, 50 rounds | EVs within 0.03 of a pot of 30 |

The chosen spots hold an all-in for less than a raise, one and two players all-in before the board, three stacks with a side pot, bounties on covered and covering players, a paid
place for everybody, half a blind behind, two players out in one hand, and a satellite.

## Where the definitions differ

| Part | GTOpen | Theta | Which fits |
|---|---|---|---|
| Who may raise again, least raise after a short all-in | facing a full raise, several short ones together count | the same | TDA rules 45-A and 49-A: both |
| First raise below the minimum | allowed, as a study choice | lifted to the minimum | Theta the rules |
| Rake cap with side pots | shared among the pots by their size | main pot first, then what the cap leaves | a choice: the total is the same and we found no published rule. Theta keeps the main pot first. By size, a cap that is reached costs the winner of the main pot less and the winner of the side pot more; below the cap the two ways are one |
| Big blind's ante | on top of the stack; a stack must be larger than its blind | out of the stack, blind first or ante first | Theta: short big blinds exist |
| Player all-in before the board | refused (a stack of 0) | played, with its own side pot | Theta |
| Players out in the same hand | more chips before the hand, higher place; equal: split | the same | both (the usual tournament rule) |
| Bounties | paid by who wins the last chips; those left shared by chips | the same | both; it is a model, not a rule |
| ICM of a field | exact for groups of equal stacks, up to a limit of size | exact for few players, an integral for many | the same numbers; Theta takes any stacks |
| Players all-in together before the flop | any number | three; the next one has to fold | GTOpen |
| Three-way all-ins before the flop | 1,024 dealt samples, hand classes treated as independent of each other | every combination, folded players' cards counted | Theta (real cards, above) |
| When a solve stops | before the flop: the seats' gains added up, 0.01 bb. After: 0.3 % of the pot | before: runs its iterations out and reports the largest gain. After: each player's gain | see idea 2 |
| Seats with a lock or a fixed strategy | not counted as "still to solve" | a gain is what is left to win around the lock | the same |

## Their mended mistakes, tried in Theta

Every line of their change log since 1.0 that the words *wrong, used to, could, fix, mistake, incorrect, before* find (227) was read. These belong to what computes.
"Counted": a number of ours against the third count or a run. "Test": Theta has a test of it, which we read. "Read": only the code was read.

| Their fault (version) | In Theta | How |
|---|---|---|
| A stack such as 14.3333 refused under prizes (1.73.2) | **had it, mended.** 43/3 was refused, 50/3 was not | counted, new test |
| Effective stack shorter than both players' stacks: nobody can go out (1.73.2) | **had it, mended:** the answer warns. The app's form refused it already | counted, new test |
| Two players out in one hand got each other's prize (1.73.2) | no | counted |
| Short all-in let others raise again (1.74.2) | no (since 2026-12-24) | counted |
| All-in share measured on the whole stack, not on what can be called (1.74.2) | no | read |
| Exactly 1 bb could only fold without limps (1.73.10) | no | counted |
| A split at an all-in under prizes counted as half a win (1.74.1); with three players still | no, for two and three | counted |
| Bounty not paid where rounding left a crumb (1.73.2) | no, after the first row | counted, new test |
| The same hand against itself not 50 % (1.7.1) | no | counted |
| Stacks of ten million and more (1.83.1) | no: 340 million behind two-way and 31 million three-way give the answer of small chips | counted |
| Cards of folded players not counted (1.132) | no | counted with real cards |
| A hand that meets almost nobody showed +7 bb (1.42.1) | no | test |
| A hand that cannot be there showed an EV (1.73.10) | **had it in one list, mended** (below) | counted, new test |
| A locked solve never reached its target (1.72.2) | no: a lock that costs 11 chips stops after 50 rounds | counted |
| Old accuracy on a newer strategy after STOP (1.109.1) | no: a cancel measures once more | read |
| Models on rounded 16-bit numbers, up to a third of the pot off (1.126.2, 1.124.6) | no: two-way refuses them in 16 bits | read |
| Locks that treat suits differently on a reduced tree (1.50.0) | no | test |
| Solving on after a change kept the old average (1.62, 1.72.2) | no | test |
| Folding not 0 under prizes after the flop (1.78.1) | other scale: Theta shows whole prize money, and $EV against folding beside it | read |

**Two small things met on the way, mended too** (neither changed a number):
- A three-way hand that cannot be dealt, because the others need its cards, has no EV now in the players' lists (`hand_evs`); it read 0. At a decision it had none before.
- An all-in before the flop has one name, what can be called. It was the whole stack where the least raise is more than anybody can call (11 bb over 7 all-in, into 9). Files with the old name
  open and go on as they are; an older Theta refuses a file with the new one in plain words.

## Ideas worth having, best first

| | Idea | What it gives | Work | What we have |
|---|---|---|---|---|
| 1 | **Four-player showdowns without every deal:** [how it works](#four-players-without-every-deal) | on a river 3 times (thin ranges) to 37 (wide), on a turn 6 to 14, with prizes about 110; turns and prizes for four become usable | large | exact too, but the three-player count once for every hand of the shortest range |
| 2 | **Stop before the flop at a target gain, once the frequencies have settled too.** A small gain alone is not enough there (measured by the work on answer quality, January 2027): hands near indifference still move while nobody can gain much | a small game ends after hundreds of rounds, not thousands; a big one is not stopped too early | small to medium | the gain is computed and shown; the settled check exists after the flop |
| 3 | **Say of a hand "never learned"** apart from "mixed": its strategy sum is 0, so what stands there is the equal split it began with | honest rare lines, which a gain of the whole tree hides | small to medium | part of the work on answer quality |
| 4 | **Solve a rare line afresh** rather than go on with it: theirs stopped at 0.84 % of the pot with 0.05 % asked | rare spots that reach their accuracy | medium | going on, and `from_start` by hand |
| 5 | More than three players all-in before the flop | short-stacked tables of 6 to 9 | large | three |
| 6 | Cold calls and limps allowed seat by seat | smaller trees that keep the calls that matter | small | one switch for the table |
| 7 | More straddles; side games (squid, stand-up, seven-deuce) | live cash games | medium | four straddles |

**What Theta does better already:** EVs before the flop; players all-in before the board; short blinds and both orders of the ante; any stacks elsewhere; FGS, satellites with a target
stack; each player's gain and not only one number; two-way speed on the processor.

## Four players without every deal

The method is GTOpen's (`crates/solver/src/multiway4/eval.rs`, `pairs.rs`, `ordered.rs`, with its README, first written by Atatapupu, December 2026). What follows is in our words; the
formulas were checked against every deal with a program of our own ([four_count.mjs](../../results/gtopen_solver_2027-01-01/four_count.mjs): 1,600 hands with ties, shared cards and folded
players, the same to 14 digits). Nothing of it is built in Theta.

**What is asked.** One pot, one player's hand h. Over all deals of the three opponents' hands x, y, z that share no card with h, the board or each other: the sum of their weights, times h's
share of the pot. Going through the deals costs n³ for each hand.

**1. Ties become a polynomial.** Count an opponent's hand with its weight times 1 if it is weaker than h, times t if it ties, times 0 if it is stronger. A deal in which k opponents tie then counts t^k,
and the integral of t^k from 0 to 1 is 1/(k+1): exactly h's share. Let M(t) be the sum of all deals at one t. It has degree 3 at most, so three values give the integral with no error:

    share = ( M(0) + 4 M(1/2) + M(1) ) / 6

With ties from one opponent at most, M(1/2) alone does.

**2. A pair of opponents, without some cards.** For ranges v and w let T be a range's whole weight and B[c] the weight of its hands that hold card c, both after taking out the hands that touch
a set of cards D. The pairs that share no card weigh

    P(v, w; D) = T_v T_w  -  sum over c outside D of B_v[c] B_w[c]  +  sum over hands x outside D of v(x) w(x)

The last sum gives back the identical hands, which the middle one takes away twice. T and B without D come from the whole sums, less single cards, plus pairs of cards. The sums over c can
be kept as tables too, so that a question with up to four cards in D costs a fixed number of steps, and a hand added to a range one row of 52.

**3. Three opponents.** Let T be the weight of all deals of three, made by adding one hand x of one opponent at a time: it brings its weight times P(the other two; x). For h = {a, b} take out
the deals that touch it. Exactly one opponent i holds a, and of the deals without a exactly one holds b:

    M(h) = T  -  sum over i, c of w_i(a c) P(others; a, c)  -  sum over i, c but a of w_i(b c) P(others; a, b, c)

**4. In order of strength.** Go up through the strengths once. Before h's group the tables hold all weaker hands; the group's tied hands go in at half weight, then at full. Each hand goes in once or twice and
is asked three times at most.

| What | Cost for hands H per range, C = 52 cards | |
|---|---|---|
| Every deal | H³ for each hand, H⁴ in all | |
| Theta today, chips | H_shortest × 3 × the three-player count | H² and a large factor |
| This, wide ranges | C H + C² for each pot, after one sort | H |
| This, a short range (under 36 hands) | H × H_shortest, asking step 2 for the other two with four cards out | H² and a small factor |
| This, prizes with side pots that different players can win | H² (below) | |

**What it needs**

| | How |
|---|---|
| Side pots | one pass for each pot. Who cannot win a pot counts fully (times 1) whatever the hand, as its cards are gone all the same |
| Folded players' cards | the same: a folded range goes in whole before the sweep |
| Split pots | step 1, for 2, 3 and 4 winners |
| Rake | taken off each pot before: shares stay shares. Main pot first (ours) or by size (theirs) makes no difference to the method |
| ICM and bounties, one pot | the value depends on who wins, one of the sets of players left. Three opponents weaker, tied or stronger than each other need up to four sums of step 2 in the same sweep. Linear in H still |
| ICM and bounties, side pots | the value depends on the whole order of four hands (75 with ties). Cut the order in the middle: two weaker seats, two stronger. Go through the pairs (h, q) on one side and ask tables of the pairs on the other, kept by 0, 1, 2 and 3 cards. Each pair goes in and is asked a fixed number of times: H², and about 22,000 rows of table |
| Folded players before the flop (our bunching weights) | **not covered.** Weights on whole deals do not split into ranges; such solves would stay on today's way, or use the method that changes the ranges only |
| Small numbers | sums in f64. Where taking out cards leaves less than about a hundred-millionth of a whole, count the rest again directly: a hand against a sliver of a range otherwise reads noise (the fault of their 1.42.1) |
| Suits alike, 16 bits, locks | nothing: these belong to the walk, not to the showdown |

**Measured** (no ante beyond the pot, no rake; both on the processor, 4 cores, release builds, a quiet machine; the middle of three runs in turn, which lay within 8 % of each other, with prizes 15 %; the same tree, decision for decision)

| Spot (30 in the pot, 60 / 15 / 35 / 20 behind, bet 50 % or all-in, raise all-in) | Hands | Iterations | GTOpen | Theta | Theta takes | Left to gain at the end, mean of the four, GTOpen / Theta |
|---|---|---|---|---|---|---|
| River, wide | 124 to 175 | 50 | 0.21 s | 7.8 s | 37 times | 0.47 / 0.34 % of the pot |
| River, middle | 27 to 44 | 100 | 0.066 s | 0.57 s | 8 times | 0.09 / 0.13 % |
| River, thin | 6 to 10 | 200 | 0.054 s | 0.15 s | 3 times | 0.01 / 0.01 % |
| Turn, middle | 30 to 44 | 20 | 0.79 s | 10.7 s | 14 times | 1.7 / 1.6 % |
| Turn, thin | 6 to 10 | 50 | 0.25 s | 1.4 s | 6 times | 0.18 / 0.22 % |
| River, middle, prizes 50 / 30 / 20 / 10 | 27 to 44 | 20 | 0.060 s | 6.8 s | 110 times | other units |

**What building it means for Theta.** A second four-player path in `multiway/showdown.rs` beside today's, which stays as the judge; the same test as for three players, the two ways bit-near on random
spots with side pots, folds, rake and ties; then prizes; then four at a time in one sweep as for three players (`multiway/lanes.rs`). Five and more players do not follow from it: a fourth opponent
takes another level of step 3, whose cost grows by C each time.

## What of theirs not to copy

- Three-way all-ins by samples and classes: claimed EVs up to 0.01 bb off, and with three stacks they add up to +0.013 bb instead of 0.
- With three or more all-in under prizes a split pot still counts as a part of a win (their notes say so).
- One accuracy for the whole table: seats' gains added up hide which seat is weak.

## For the speed job: how the work is shared

| Where | Three players | Four players |
|---|---|---|
| Processor, cores | rayon over turn and river cards; suits that are alike once; at most 2 action nodes deep (3 on a river) also fork (`multiway/solver.rs`) | over deals, actions and seats (`multiway4/solver.rs`) |
| Processor, one core | one walk over the hands in order of strength, four numbers at a time with AVX2, the same bits without (`multiway/eval.rs`, `pairs.rs`) | three values of t, four queries side by side (`multiway4/pairs.rs`, `ordered.rs`) |
| NVIDIA | level by level over the whole tree, numbers stay on the card, each pass recorded once as a CUDA graph; large trees in groups of turn or river cards that share scratch space; 16-bit, in need 8-bit numbers (`multiway/gpu.rs`, `kernels.cu`, `ends.cu`) | `multiway4/gpu.rs`, `gpu/plan.rs`, `kernels.cu`; their measurements: `docs/four-way-gpu.md` |

## Not checked

Graphics cards (none here). Flop values before the flop under prizes, in either program. Their saves. Four players on a flop: neither was timed.
