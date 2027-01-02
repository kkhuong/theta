# One loop, landing 1: two players learn in street.rs (2027-01-01)

Two players' learning walk is written once for any number of players, in `crates/theta-postflop/src/street.rs`. Two players walk there now; three and four follow in landing 2.
The trial with all of it, its numbers and the plan of the landings: the same folder on the branch `theta-one-loop-0101`.

**The same bits** as the commit before (e5a758856), every stored number, EV and gain, 1 and 4 threads: river, turn and flop in f32, 16-bit, last iterate and compact; a turn with each way of counting folded
players' cards. `cpu_speed`, BB against BTN, no ante: the pot is dead money. In the tests, against the old walk kept as their reference (`walk_before_tests.rs`): a turn in every storage,
with locks, frozen hands, decisions that stand still and incentives.

**Time**, fastest of 10 to 24 runs, old and new in turn; minus is quicker (`@0.5`: half a pot behind):

| spot | storage | 1 thread | 4 threads |
|---|---|---|---|
| river | f32 / 16-bit | +0.1 / -0.1 % | -0.4 / -0.2 % |
| turn @0.5 | f32 / 16-bit | -2.9 / -1.5 % | -1.1 / -3.0 % |
| | compact / last iterate | -1.2 / -1.1 % | -1.7 / -1.6 % |
| turn @0.5, folded cards | marginal 16-bit / exact f32 | | -3.8 / -1.9 % |
| flop @0.5 | f32 / 16-bit / compact | | -2.4 / -3.2 / -4.1 % |
| a check: river f32, turn @0.5 16-bit | | +0.3 / -1.4 % | -0.4 / -1.6 % |
| a check: flop @0.5 | f32 / 16-bit / compact | | -4.4 / -5.8 / -3.4 % |

Turn f32 and the two with folded cards first read +4.5, +10.6 and +0.2 % on short runs; the table has the longer ones. Instructions of a round on the turn, one thread: +0.08 to +0.15 %.

**What could have broken, and what would notice:** our decisions that no opponent reaches stop learning (solves stall at several % of the pot), or hands that stand still learn: both were put in on purpose, and the
comparison with the old walk failed. Compact storage's lent rivers, suit twins, dead-card rivers: the same comparison, and `pinned_answers`.

# Landing 2: two to four players of the general solver learn there too

`multiway/river.rs: Round` brings their game to the loop: what an end is worth, how a card is dealt, the all-ins of a street together, every street in phases from three players on (four went node by node before).

**The same bits** as landing 1: three players on river, turn and flop, f32 and 16-bit, chips and prizes, with suit twins and without, 1 and 4 threads (`cpu_speed`; pot 9 bb with a 1 bb ante in it). Four players: EVs and gains to the
last printed digit on two turns and a flop. In the tests, against the old walk kept as reference (`multiway/walk_before_tests.rs`): two, three and four players, side pots, prizes, suit twins, both storages, every rule but
Monte Carlo, no strategy sums, folded players' cards, a locked player whose bets nobody sees. Two players in street.rs: unchanged, to the bit.

**Time**, fastest of 12 to 20 (four players and the prizes turn: of 3, one thread); minus is quicker:

| spot | 1 thread | 4 threads |
|---|---|---|
| 3 players, river: chips f32 / prizes 16-bit | -4.3 / -6.1 % | -4.5 / -6.2 % |
| 3 players, turn @0.5: chips f32 / prizes 16-bit | -2.7 / -1.7 % | -3.5 / -1.1 % |
| 3 players, turn_mid_prizes_3 | -8.0 % | |
| 3 players, flop @0.5: chips f32 / 16-bit | | -10.5 / -10.7 % |
| 4 players: turn_thin_4 / turn_mid_4 / flop_thin_4 | -6.7 / -3.0 / -7.6 % | |
| 2 players (street.rs, f32): river / turn @0.5 / flop @0.5 | +0.2 / -0.5 % / | +0.2 / -1.6 / -0.4 % |
| 2 players, turn @0.5, 16-bit | +0.2 % | +1.1 % (median -0.9 %) |

Instructions of a round, one thread: 3 players -3.0 to -4.6 %, 2 players the same.

**Where nobody comes to our decision** each game keeps its rule (`DISCOUNTS_WHERE_NOBODY_COMES`): two players discount the regrets there, three and more leave them, as both 3-way GPU kernels do. The trial's README says why not one rule.

**What could have broken, and what notices:** suit twins no longer tied after an update (left out at first; the comparison saw it only once its board had twins, so it has now), and the two-player rule for unreached decisions: both make
the comparison fail. A solve told to stop leaves at the next card or the next end, in phases as well.

# Landing 3: the walks that measure are one walk too

What the average strategies are worth to a player, as played (`Worth::Played`) and with the best answer (`Worth::Best`), is walked in `street/measure.rs` for two to four players, one or both at once. Before, two players had `br_walk` in
two forms (node by node, a street in phases) and three and four had `values_both` in two more. The same pieces as the learning walk: `Game`, its ends, its scratch. What is new of a game is how the next card is measured (`Measured`).
`group_walk.rs` shares the deal of a card (`walked_cards`, `from_twins`, `sum_of_cards`), `rnr_walk.rs` the values of a played decision.

**The same bits** as landing 2: EVs, gains and the stored numbers by `cpu_speed` for two and three players (river, turn and flop; f32, 16-bit and compact; chips and prizes; suits reduced and not; 1 and 4 threads), and
every printed digit for four players (two turns, a flop) and a three-player turn with prizes. In the tests against the old walks, kept as reference (`walk_before_tests.rs`, `multiway/walk_before_tests.rs`). No recorded answer moves.

**Time of a check**; minus is quicker (fastest of 5 to 15; the four-player and prizes spots of 3):

| spot | 1 thread | 4 threads |
|---|---|---|
| 2 players, turn: f32 / 16-bit | +0.2 / +0.5 % | -1.1 / -0.9 % |
| 2 players: river f32 / flop compact | +0.6 / -0.7 % | +1.4 / +1.9 % (median +0.1 / -0.7 %) |
| 3 players, f32: river / turn | -3.1 / -5.5 % | -4.0 / -5.5 % |
| 3 players, flop f32 | -3.8 % | -1.7 % |
| 3 players, turn with prizes | the same | the same |
| 4 players: turn_thin_4 / turn_mid_4 / flop_thin_4 | -11 / -4 / -12 % | -14 / -4 / -10 % |

Rounds: unchanged (-2.9 to +0.0 %). The last mend: two players' turn check was 2.5 % slower on one thread at first, from lists that grew at every street and small functions no longer built in; now +0.4 % instructions.

**What could have broken, and what notices** (each put in on purpose): a best answer that deviates where a hand's play is fixed (both comparisons fail); suit twins that an opponent plays apart, not measured on their own (nine tests fail
for two players, five for three and more).

# A hand's strategy from its numbers, once

Regret matching and the average strategy (a hand's positive numbers over their total, even shares where there is none) were written out in the multiplayer solver (two), the saves, the warm start, the search for a bet's size and
theta-play's matrix game (two). All use `fast.rs: regret_match_into` or `average_into` now, `positive_shares` where a new vector is wanted. The same bits: the formula written out by hand is the test (numbers below 0, both zeros, nothing above 0, too
small for `1 / total`), and `cpu_speed` gives landing 3's for two and three players. Three players' rounds take the same time (-1.1 to +0.4 %).

Apart on purpose: `solver.rs: regret_match, average` multiply by `1 / total`, so their last bit differs; the f64 walks and the Pio session read them.

# After the first reading

The copies a fresh reader and the copy checker found are one now: the rows of a decision's or a deal's children, over threads or not (`street/measure.rs: each_row`), the sum over the next cards in the general solver (three before), a lock's
play (`street.rs: play_locked`, four), the hands a card takes (`fast.rs: take_out, dealt`).

Solves against a trusted read (`rnr_walk.rs`) had DCFR's update, the lock's play and the best answer written out again, and one measuring walk twice. They learn by `street.rs: learn, learn_regrets, learn_sums` now, answer by
`street/measure.rs: worth`, and measure in one walk (`values`, `Who`): 184 lines fewer.

**The same bits**: 120 solves against a read (five boards, suits reduced or not, a nodelock or none, either hero, trust 0, 0.35 and 1; the stored numbers and every number of the read-out; 1 and 4 threads), and `cpu_speed` for two and three players.

# The slower spots, mended (2027-01-02)

The numbers judge found two players with few hands 2 to 4 % slower than before the loop (b9a582ba4), and four players on a turn 9 to 14 % slower on 4 threads. The timings above had wide ranges and, for four players, one thread: neither shows there.

**Four players, turn, several threads.** Landing 2 put every street in phases for them too; before, they went node by node. In phases a street's own decisions sit on one thread. Now a decision that is worth several threads (`PAR_WORK`) splits its
actions again when there are several, and everything below it goes in phases as before.

**Two players, few hands.** What a walk does once for each node shows when a node has 30 hands: noting an end was a call of its own; the walker's own reach was looked up where only the opponents' is asked; the hands a card takes were found by a
division; a check asked the same reach twice behind every card and allocated a list for every street.

Against b9a582ba4, release build (fat LTO), fastest of 5 to 11 in turn (the same program against itself: up to 3 %, on 4 threads up to 6 %); minus is quicker. Every answer is the same to the bit.

| Spot | Round, landed | Round, now | Check, now |
|---|---|---|---|
| 4 players, turn, all-ins only, 4 threads: f32 / 16-bit | +16.9 / +14.5 % | -0.8 / -6.2 % | -3.3 / -9.3 % |
| the same f32, 1 thread | | +0.9 % | -2.8 % |
| 4 players, turn with bets, 4 threads, f32 | +2.9 % | -6.6 % | -5.3 % |
| 3 players, turn, wide, 1 / 4 threads | | -6.0 / -3.2 % | / -10.1 % |
| 2 players, few hands, 1 thread: river / turn / turn 16-bit | +4.1 / +2.8 / +1.7 % | +0.6 / +0.6 / -0.6 % | -1.3 / +0.9 / +0.9 % |
| 2 players, few hands, flop, 1 / 4 threads | +3.5 % / | +4.3 (median +2.1) / -2.7 % | +1.1 / +1.7 % |
| 2 players, wide, turn, 1 / 4 threads | | -0.3 / +0.8 % | +1.1 % / |

Instructions, two players with few hands, one thread: a round +0.1 % (river, turn) and +1.1 % (flop), a check -1.1 % (turn) and +0.5 % (flop); landed: +2.4 and +2.8 % for a round of the river and turn, +3.4 % for a check of the turn.

# The f64 walks that measure are one

`measure.rs: values` answers one or more questions (`Mode`) in one walk: the average strategy, the best response, Pio's MES. Before, `values` had the first two and `both_values_counted` the first and the last, written out twice. They stay f64 and apart from
the loop of `street.rs`: `Game::ev`, `exploitability` and the Pio session's numbers are these, and the tests hold them against the fast walk.

**Kept apart by name:** a frozen hand keeps its play in the best response and takes the best action in Pio's MES, as Pio shows it (`Mode::PioMes`).

**The same bits** as the two walks before, held against them in a test that is not kept (five boards of 3 to 5 cards; chips, rake, a nodelock, frozen hands, locked decisions; suits reduced or not, twins played apart or not; with and without threads):
64,680 values, 54 walks in which MES and the best response differ, as many left-out cards walked on their own.

**Time** of a walk (release build, fastest of 15): the actions are split over threads now whoever asks, on the river from 100 hands on. On 4 threads, alone: a turn -30 %, a flop -20 %, a river of 235 or 1,081 hands three times quicker; both
questions together: -2 to -12 %. A river of 62 hands and few bets is not split any more: 0.08 ms to 0.006 together. Slower: a river of 63 hands and many bets, together on 4 threads, 0.13 to 0.22 ms. One thread: -25 to +2 %.

# What is still walked or updated apart

| What | Goes or stays | Why, and the cost |
|---|---|---|
| `variants.rs: walk_k_nodes` (two players: predicting, adaptive, pruning) | gone | the loop (the last section) |
| `variants.rs: update_k`, `multiway/solver.rs: learn` | gone | `street/learn.rs: update` (the last section) |
| `br_install.rs: install`, `multiway/solver.rs: install_br` | gone | a rule of the learning walk (the last section); they write different rows, which stays |
| `measure.rs: values` (f64) | stays | not on the loop: f64, and the Pio session's numbers; one walk now |
| `rnr_walk.rs: hero_walk, free_walk, values` | gone | the trusted read is a game of the loop (`TwoTypes`, the last section) |
| `multiway/solver.rs: es` | stays | MCCFR: one drawn deal through the tree, not every hand at once |
| `group_walk.rs` | stays for now | many groups of opponents at once, by column: a `Measured` with the groups as rows. A day; its ends are its own kernels |
| `variants.rs: walk_si` | stays | carries a second reach and a second row of values through the walk, for two rules hardly anybody chooses |
| `gpu_split.rs: walk_cpu_units, top_walk` | stays | ends where the GPU begins; whoever changes it needs a Mac |
| `solver.rs: cfr` (f64) | stays | the independent check of the fast walk |

# The update rules' numbers come from one table (2027-01-02)

`kernel.rs: CfrVariant::step` gives a rule's numbers for a round. Nine places had them written out: the walks of two players (DCFR beside the table), the three GPU kernels of two players, the estimate of bunching (the averages' factor), theta-play's matrix game,
three and more players on the CPU, and the 3-way GPU kernels, whose table answered "no discount" for a rule it did not know. `reference/solve.rs` keeps its own: it is the check.

**Two players: no number moves.** The formula written out is a test, bit for bit for rounds 1 to 3000.

**Three and more: last digits.** Their tables counted in f32, the one table in f64. Compared over 3,000 rounds: the discount of positive regrets is the same to the bit for every rule; the averages' factor differs in 1,459 (dcfr) to 2,184 rounds, by 1 to 3
last places; apdcfr+ also in the weight of a round (683 rounds, 2 last places). CPU and GPU had the same numbers and move together. Recorded again: ten rows of `pinned_answers.tsv`, all of three players (in 16 bits from the third or fourth digit of a gain on, as
the dither follows every digit), and theta-api's `postflop_multiway` (at most 0.001 of a combo).

**One case moves more:** three or more players, begun with a rule that keeps negative regrets (dcfr) and gone on with one that does not (cfr+, pcfr+ ...), from a file or not. The first round still counted the old negative regrets in full; they are dropped at once
now, as two players do (`a_rule_without_negative_regrets_drops_those_it_finds`).

**Solves converge as before.** Rounds until the largest gain is 0.1 % / 0.03 % of the pot, measured every 5 rounds; before -> after where it differs, "no": not in 400 rounds. Pot 30, stacks 60 / 25 / 35 / 20, bets 50 % and all-in, one raise level, chips.

| Rule | Rows | 3 players, turn Qh9c5d2s | 3 players, turn Ks7s2d9d | 3 players, river | 4 players, river |
|---|---|---|---|---|---|
| dcfr | f32 | 255 / no | 60 / 125 | 90 / 190 | 65 / 115 |
| dcfr | 16-bit | 265 / no | 60 / 120 | 100 / 200 | 70 / 115 |
| dcfr+ | f32 | 175 / 355 | 50 / 100 | 95 / 195 | 55 / 80 |
| dcfr+ | 16-bit | 130 -> 135 / 395 | 50 / 100 | 105 / 210 | 55 / 80 |
| pcfr+ | f32 | 290 / no | 130 / 290 | 195 / 475 | 110 / 175 |
| pcfr+ | 16-bit | 290 / no | 130 / 295 | 195 / 475 | 110 / 175 |
| apdcfr+ | f32 | 325 -> 320 / no | 125 -> 140 / 225 -> 220 | 155 / 235 -> 455 | 135 -> 140 / 200 -> 215 |
| apdcfr+ | 16-bit | 365 -> 335 / no | 135 -> 140 / 200 -> 210 | 155 -> 180 / 240 -> 300 | 130 -> 170 / 195 -> 250 |

apdcfr+ moves both ways because it is that sensitive, not because of the table. Forty solves each with the starting ranges nudged by up to a millionth, rounds to 0.03 %, mean (least to most):

| apdcfr+ | before | after |
|---|---|---|
| 3 players, river, f32 | 300 (235 to 435) | 311 (220 to 510) |
| 3 players, river, 16-bit | 328 (220 to 460) | 328 (215 to 535) |
| 4 players, river, f32 | 262 (160 to 385) | 262 (175 to 390) |
| 4 players, river, 16-bit | 254 (170 to 420) | 248 (165 to 395) |

dcfr, nudged the same way, stays within 5 to 10 rounds before and after in both storages (190 to 200, and 115 to 120).

**Two limits of the dropped regrets.** A decision that nobody comes to is left alone, so an old negative regret waits there until somebody comes; it plays as 0. And for the adaptive rules (apcfr+, apdcfr+) the drop counts as a move of the regret, which sets the
next prediction, with two players too; the test leaves those rules out.

# One update of a decision (2027-01-02)

`street/learn.rs` has what a decision learns, by every rule and for two to four players: `learn` (DCFR, its value and update together) and `update` (any rule).

**Two players: no number moves.** The update from before is kept as the test's reference: every rule but the scale-invariant ones, f32 and 16-bit, pruned or not, last iterate or not, with locks, frozen hands and incentives
(`the_one_update_gives_the_bits_of_the_update_before_it`). One case differs on purpose: a NaN stands in a rule that floors regrets at 0, where it became a 0 and hid a broken payoff (`a_nan_payoff_stays_in_floored_regrets`).

**Three and more: apcfr+ and apdcfr+ only.** They weigh the prediction by how well it has fitted so far. The first round was left out; it now counts against a prediction of 0, as with two players and as in the paper (arXiv 2503.12770, eq. 10: both sums start at
round 1, with r^0 = 0). No pinned answer moved. Mean rounds to 0.03 % of the pot over 40 solves each with the ranges nudged by up to a millionth, before -> after, f32 / 16-bit:

| Rule | 3 players, river | 4 players, river |
|---|---|---|
| apcfr+ | 365 -> 370 / 365 -> 370 | 170 -> 165 / 171 -> 168 |
| apdcfr+ | 311 -> 322 / 328 -> 346 | 262 -> 233 / 248 -> 252 |

The standard errors of apdcfr+ are 6 to 12 rounds; these runs show no clear gain or loss.

**No slower.** Release builds, few hands (where an update weighs most), median time of a round against the build before; "itself": the build before, run a second time as if it were another.

| Rule | Spot | Threads | Itself | After |
|---|---|---|---|---|
| dcfr | 2 players, river | 1 | 0.0 % | 0.0 % |
| dcfr | 2 players, turn | 1 | +0.1 % | +0.2 % |
| dcfr | 2 players, turn | 4 | -1.2 % | -0.1 % |
| dcfr | 2 players, flop | 1 | -0.6 % | -0.7 % |
| dcfr | 2 players, flop | 4 | -3.1 % | -3.6 % |
| dcfr+ | 2 players, river | 1 | -0.2 % | +0.3 % |
| dcfr+ | 2 players, turn, 16-bit | 1 | -0.4 % | +0.3 % |
| pcfr+ | 2 players, turn | 1 | -0.3 % | -2.7 % |
| dcfr | 3 players, turn | 1 | -0.3 % | -0.1 % |
| pcfr+ | 3 players, turn | 1 | -0.2 % | -0.2 % |
| dcfr | 4 players, turn | 4 | +0.2 % | -5.2 % |

**What stays apart, as a property of the game** (`street.rs: Stored`): with two players a locked or frozen hand learns nothing; with three and more a locked hand goes on learning behind its lock, as a timed unlock (`unlock_at`) plays on from those regrets.
Only two players prune and have frozen hands; only three and more tie suit twins after the update.

# The rules that predict, and pruning, walk the one loop (2027-01-02)

Two players had a second walk for the rules that predict (PCFR+ and its family) and for pruning. It is gone; what is left of the walks for two players is `walk_si`, for the two scale-invariant rules. Three steps, a commit each:

1. **A decision has one number.** What a predicting rule remembers lay in a second tree shaped like the game's, which every walk, the saving, the loading and the locks went through beside it. It is kept by decision number now (`by_decision.rs`, the store
   theta-pio had for its own state). For that the rivers that compact storage shares have the numbers of the unshared tree; they used to start at 0 for every card.
2. **The rules that predict** ask the loop's `plays`. What they play was written for two players and again for more; it is `street/learn.rs: match_expected` for both.
3. **Pruning** asks `skips`: the actions a round leaves out. The hands of unknown value behind them are `street/learn.rs: unknown_values`.

**No number moved.** The stored rows of 16 rules, in f32, 16 bits and shared compact rivers, with and without pruning, with and without strategy sums, on a river, a turn and a flop: the same bits as the build before in all 448 solves, and the same counts of decisions, skipped
actions and ends. Three and four players: the same values of every hand with dcfr, pcfr+ and apcfr+. The old walk stays in the tests as what the loop is compared with (`every_rule_in_the_loop_is_the_walk_it_was`), with the old update and the old formula.

**Faster where the second walk was.** The river's ends are valued several at a time there too, and only the iterations that prune go node by node. Release builds, few hands, f32, time of a round against the build before; mean and its standard error over 9 (dcfr alone on one
thread: 40) pairs, each with its memory placed elsewhere:

| Rule | Spot | Threads | After |
|---|---|---|---|
| pcfr+ | river | 1 | -9.6 % +- 0.2 |
| pcfr+ | turn | 1 | -15.2 % +- 0.4 |
| pcfr+ | flop | 1 | -9.6 % +- 0.2 |
| pcfr+ | turn | 4 | -12.8 % +- 0.7 |
| dcfr, pruned | river | 1 | -12.8 % +- 0.2 |
| dcfr, pruned | turn | 1 | -15.7 % +- 0.3 |
| dcfr, pruned | flop | 1 | -11.2 % +- 0.2 |
| dcfr, pruned | turn | 4 | -19 % +- 5 |
| dcfr, pruned | flop | 4 | -20 % +- 3 |
| pcfr+, pruned | turn | 1 | -9.6 % +- 0.4 |
| dcfr+ | turn | 1 | -0.4 % +- 0.7 |
| dcfr | turn | 1 | +0.3 % +- 0.2 |
| dcfr | flop | 1 | +1.5 % +- 1.1 (median +0.2 %) |
| dcfr | flop | 4 | -1.2 % +- 0.8 |

Plain dcfr runs 0.1 to 0.2 % more instructions. A first version, with the other rules' branches inside the walk's own functions, cost it about 1 %; they are functions of their own (`river.rs`). One build varies by 5 % with where its memory lies, so single pairs of runs do not show such a
difference.

# A best answer is written by the one loop (2027-01-02)

`install_best_response` writes a player's best answer to what the others play on average into his strategy. Each of the two solvers had a walk for it. It is a rule of the learning walk now (`Answer`): the others come as they play on average, he comes to every decision of his
with every hand, and after its children a decision gets, hand by hand, the first of its best actions (`street/measure.rs: best_actions`, by the worth the measuring walk gives it). What is written stays apart: two players' sums and regrets, the general solver's sums, its
suit twins alike.

The same values and the same stored numbers, bit for bit, as the walks before (`a_best_answer_is_written_as_the_walk_before_wrote_it`, in both solvers: every storage, locks, prizes, two to four players, twins played apart; the last of the best actions instead of the first
fails both). One difference can come where two players' f32 rows hold a lock whose frequencies do not add up to exactly 1: the opponent then plays those rows made to add up to 1, as the check that says what the answer is worth has it, not the lock's own numbers; the last bit of a
frequency.

Time of the call, release, few hands, median of 7 pairs while the test suites ran on the same machine, so only roughly: two players' turn -14 % on one thread and -47 % on four, three players -35 % and -50 %, four players in 16 bits -22 % and -56 %. The general solver's had used
one thread only.

# A round that broke is said (2027-01-02)

A value that is not a number for one round only, and right again after it, could pass unseen: in f32 it stands as a regret nobody plays by (rules that floor regrets at 0 used to drop it and recover; since they keep it, such solves stayed at about 12 % of the pot without a
word), in 16 bits it is lost on storing. Every round now looks at the values of the player's hands at the root, which such a number reaches from wherever it arose, and the game remembers it (`theta-runtime/src/gains.rs: BrokeDown`) until the solve is started again. Every check then ends
with the error a lasting one gives ("the solve broke down"), and no file is written. By every rule, in every storage, two to four players, Monte Carlo, and against a trusted read (`a_round_that_broke_is_never_forgotten`, in both solvers, and `rnr.rs`).

Not seen: a payoff of a line no hand reaches in that round, or one a pruning round leaves out; neither touches a regret. Rounds on a GPU do not look.

**It found one at once.** The two scale-invariant rules (`iro-prm+`, `ireg-prm+`) broke by themselves, in round 4 or 5 of a flop or a turn with few hands: where a hand's regrets were so small beside its prediction that they rounded away, its strategy was 0 / 0, its value no number, and its
regrets began again from 0. What the formula comes to there is the best action, and that is what is played now (`variants.rs: si_strategy`, `tiny_regrets_beside_a_prediction_play_its_best_action`). Their numbers move from that round on; every other rule's are the same bits (the 448
solves above).

# One form for plain DCFR too (2027-01-02)

The owner's word of this day: design first, up to 5 % slower in all. DCFR had a way of its own through the loop for its speed: `learn` beside `update`, `iterate_dcfr` beside `iterate_with`, a rule `Dcfr` beside the others, a type of three numbers (`Discount`) beside the table's `Step`, and
four written-out versions of the regret update. All of it is gone; every rule of both solvers, the trusted read, simultaneous updates and the GPU hosts take `kernel.rs: Step`, and `update` is three parts: regrets, what a predicting rule keeps, sums. Every rule values a fold and a
showdown in one sweep now, as DCFR did. About 175 lines less.

The 448 solves of above: the same bits, every one. Instructions of a round with few hands (five or so each, where a decision's overhead weighs most) against the special path: river +3.8 %, turn +2.9 %, flop +2.3 %; a check +0.1 to +0.5 %.

# A trusted read walks the one loop (2027-01-02)

`rnr_walk.rs` had three walks: the hero's against the two types of villain, the free villain's, and the one that measures both; and the free villain's numbers lay in a second tree of the game's shape. It is a game of its own for the loop now (`TwoTypes`): with the hero walking, the villain
has every hand twice, as the read and as the free player, and an end is valued against the sum. His rows are kept by decision number (`by_decision.rs`), so a file, the suit twins and a tree built anew find them without a walk beside the tree. How a deal's cards are walked and measured is written
once for both (`river.rs: cards_walked, cards_measured_by`).

60 solves, both heroes, trust 0, 0.3 and 1, rivers, turns and flops, suits reduced, rake, bonuses, some hands locked: everything the readout says and the strategies are the same to the bit as before.

# The general solver keeps its predictions by decision too (2027-01-02)

What a predicting rule remembers lay on every decision of the general solver as two lists, empty for the other rules. It is in the same store as two players' now (`by_decision.rs`, `kernel.rs: Remembered`), by the decision's number, and a decision is 48 bytes smaller. The same bits with
dcfr, cfr+, pcfr+, pdcfr+, sapcfr+, apcfr+ and apdcfr+ for two players, three and four on a turn and three on a river (every hand's values after some rounds). A reader of the current strategy no longer mixes a prediction in; only tests and two examples asked it.

# What it all costs and gains (2027-01-02)

The whole of it against main 7aa2eca5d: release builds, time of a round, mean and its standard error over 5 to 21 pairs, each with its memory placed elsewhere.

| Rule | Spot | Threads | Full ranges | Five or so hands each |
|---|---|---|---|---|
| dcfr | 2 players, river | 1 | +2.1 % +- 0.3 | +4.3 % +- 0.4 |
| dcfr | 2 players, turn | 1 | -0.7 % +- 0.8 | +3.4 % +- 0.5 |
| dcfr | 2 players, turn | 4 | +1.6 % +- 0.4 | +1.2 % +- 1.7 |
| dcfr | 2 players, turn, 16-bit | 1 | +0.5 % +- 0.2 | +1.8 % +- 0.4 |
| dcfr | 2 players, flop | 1 | | +0.7 % +- 0.5 |
| dcfr | 2 players, flop | 4 | +0.6 % +- 0.3 | +1.2 % +- 1.9 |
| pcfr+ | 2 players, turn | 1 | -15.8 % +- 0.7 | |
| dcfr, pruned | 2 players, turn | 1 | -13.0 % +- 0.6 | |
| dcfr | 3 players, turn | 1 | | +0.4 % +- 0.4 |
| dcfr | 4 players, turn | 4 | | +4.3 % +- 3.9 (median +0.7 %) |

The price is the one form for plain dcfr; before it (the section above it) plain dcfr cost 0.3 % at most.

Since then (a reader's point): where nobody is locked and the rule neither prunes nor predicts, all regrets of a decision are learned in one call, without the questions the other cases ask of every action. The same bits (the 448 solves);
a round with few hands takes 1.1 % fewer instructions on the river, 1.0 % on the turn and 0.6 % on the flop. The times above are from before it.

Main's hands solved on from one decision (`cut_out.rs`) learn on this loop as well: the same bits as on main in 72 cut-outs (river and turn, f32 and 16-bit, guarded or not, with another size or without, put back or only read).
