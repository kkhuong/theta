# A sampled preflop solve stops when its hand has settled (2027-01-01)

**Decided by the owner, 2027-01-01.** The rule and its numbers: `theta_preflop::mc::settled`. What a user reads: [solver reference](../reference/solver.md), "Until
the hand has settled". Measurements: [results/preflop_stop_2027-01-01](../../results/preflop_stop_2027-01-01/README.md).

## How it is built

- One place says whether a hand has settled: `mc/settled.rs` (`Look`). It asks the two measures that were there, `measure` (the gain on new deals) and `learnt`
  (how far each decision moved), and measures nothing of its own.
- One sampling loop, `McSolver::sample_until`, with three ends (`Until`): a number of deals, HRC's indicator, settled.
- The strategies are remembered at `MIN_DEALS` hands, its doublings and halvings (they were at powers of two), so at a look the older copy is that of exactly half
  the hands. Three copies: a hand out of its file is also remembered where it began and at doublings of that.
- **How far a decision moved is only ever taken over one whole doubling** (2027-01-02). Before, a count between two looks took the change since a copy from up to a quarter of the hands and
  divided it by the doublings since. That read too small: three players with 25, 20 and 18bb showed 1.4 points at 69 million hands and counted as settled, and really moved 4.2 over the doubling
  to it. Now only a count where the hands have just doubled can be settled; in between the answer says how far the play moved then, and when that was (`Accuracy::doubled_at`).

## What was settled by measurement

- **"No frequency moved"**: how often the range takes an action, at every decision the hand comes to at least 1 % of the time.
- **The gain is an interval.** The lower bound reads too small (up to a third; with play after the flop five times: 0.04bb from 20,000 new deals, 0.21bb from
  2 million), the upper one holds the noise of the new deals. The upper one must be under the limit.
  20,000 new deals a player leave it far too wide on a big table, so more are taken, four times as many at a try, only once the play stands still and while the limit lies between the bounds
  (the lower one less two errors), up to 3 % of the hands dealt for each player. Undecided at the end is not settled.

## What the change could break, looked at before

| Place | What could go wrong without an error | What notices |
|---|---|---|
| a call that gives its own number | it deals another number | `preflop_settles.rs: a_number_is_dealt_exactly` |
| the rounds before exact flop values took the call's number | `MIN_DEALS` and more in every round | `realize::round_deals`: a call without a number gives them the old default |
| calculations that begin after the flop | the rule is about hands before the flop | they keep their number; the engine refuses `Settled` there |
| who stops it | another answer than a solve asked for as many | `it_stops_by_itself_with_the_answer_of_as_many_hands` (one thread) |
| a file, a session, `.hrcz` | a settled hand is solved again; or a rough one counts as settled | the same test; a file without a measure is measured first |
| chips and prizes | a big blind in the wrong unit (the setup counts hundredths, the EVs do not) | `settled::tests::what_a_big_blind_is_worth` |
| a number that is none | it would never stop | a hand that cannot be measured ends at its first look, and says that nothing is measured |
| a count between two looks | it counts as settled on a movement nobody saw | `between_two_looks_nothing_is_settled`, `moved::tests::a_movement_is_over_a_true_doubling` |
| Ctrl-C on the command line | a solve without an end of its own loses everything | `theta-cli/tests/stopped.rs` |
| nodelocks | the lock's cost counts as gain left | the measure leaves locked actions as they are (`accuracy::tests::a_lock_is_kept`) |
| Stop during or after a look | the caller waits for a long measure | the looks see the flag; a stopped run is measured briefly (`Care::Quick`) |
| forms kept by the browser | the old 10 million stays for everybody who had opened the page | the field has a new name |

| a decision passes by its worth (2027-01-02) | an EV nobody knows counts as nothing lost, or hands that win hide those that lose | `settled::tests::a_move_worth_next_to_nothing_does_not_count`, `accuracy::tests::a_move_is_worth_what_the_earlier_play_loses` |
| | the gain is not measured well once the decisions pass | `measure_until_decided` asks `Look::stands_still`, the rule itself |

GPU kernels: not touched. They deal in batches, so a copy may be taken some hands after a doubling (a 32nd of them at most): two copies count as a doubling when the one has 1.9 to 2.1 times the hands of the other.

## Two limits for the gain

The owner decided (2027-01-01, after the first measurements): a hand that is checked down after its first street and one that is played on have limits of their own. Eight players with
20bb and one bet size after the flop could gain 0.21 to 0.29bb after 30 million hands and 0.12 to 0.19bb after 120 million: it halves for four times the hands, so the limit of the
other hands would be tens of billions of hands away.

## A move that is worth next to nothing

Decided by the owner, 2027-01-02. Two games of 8 players with 20bb had not stopped by 560 and 1,120 million hands. What still moved by 1.5 points and more was nearly always the BB against an
open and a call, met in about 1 % of hands: weak offsuit hands between fold and call, 2 to 5 points for 0.002 to 0.007bb. So a decision also passes when its earlier play loses less than
`SETTLED_MOVE_WORTH_BB` there. The EVs are the running averages of the solve, from the same deals that moved the play, not from new ones.

Both games solved again with it, one seed, 4 threads, a program run for each doubling:

| Game | What kept it going or let it stop, at 140 / 280 / 560 million hands | Stops at | Solving |
|---|---|---|---|
| one | 0.015 / 0.012 / 0.005bb (8.9 / 7.3 / 3.6 points) | 560 million | 73 min, beside other work |
| the other | 0.019 / 0.011 / 0.003bb (10.3 / 7.4 / 3.6 points) | 560 million | 45 min, partly beside other work |

At 280 million only the worth kept the first going, and by little: its gain, measured well there, was 0.018 to 0.057bb (the second was not measured there). So another run of such a game can
stop at 280 million.
