# How far answers still are from far better ones, 2027-01-01

Behind the limits of the verdict (docs/design/answer_quality_2027-01.md). One cloud machine, 4 cores, CPU, release builds. Ante in every preflop spot: 1bb, posted by the big blind first
(ICM: `bb_ante_first`). After the flop the pot is given, chips in the middle.

| File | What |
|---|---|
| `postflop.mjs`, `postflop.tsv` | 8 spots (flop, turn, river; 5 for chips, 3 under ICM) solved to 5, 2, 1, 0.5, 0.3, 0.2, 0.1 and 0.03 % of the pot against 0.01 %. Means over the decisions the betting comes to at least 20 % of the time (`often`), and 2 to 20 % (`seldom`) |
| `preflop_sampled.tsv` | `cargo run --release -p theta-preflop --example mc_accuracy -- moves SPOT DEALS`: 7 hands with raises (heads-up, 3, 4 and 6 players, 2 under ICM, a satellite) after 10,000 to 10 million deals against 60 million with another seed. The worst decision of those reached 1 % of the time |
| `how_many_deals.tsv` | `... mc_accuracy -- deals SPOT SOLVE_DEALS`: what the sampled measure says with more and more new deals: without play after the flop (`r`) and with it (`post`) |
| `measure_against_the_truth.txt` | the same example without `moves`: the sampled measure against the enumerated engine, which counts the cards of those who folded (in brackets: without them) |
| `three_players_counted.txt` | `... --example three_players_counted -- prizes` or `chips 3000000 500000000`: the same measure against a third program that deals and settles by itself |
| `bounds.tsv` | `... mc_accuracy -- bounds SPOT SOLVE_DEALS MEASURE_DEALS`: how often the truth is above the upper bound, as it is and with 1, 2 and 3 standard errors more |
| `single_hands.tsv`, `single_hands.mjs` | `... mc_accuracy -- hands SPOT DEALS`: every hand at every common decision of 7 hands with raises against 60 million deals, summed up by `single_hands.mjs` |
| `multiway.mjs`, `multiway.tsv` | three players, rivers and a turn: decisions off at a target, by how often the betting comes there |
| `grades.mjs`, `grades.tsv` | how often a play is called a mistake that is none, against a solve 20 times as exact |
| `exact.mjs`, `preflop_enumerated.tsv` | the enumerated engine after 10 to 1,000 iterations against 5,000 |

Columns: `range_freq_pp`, how often the range takes an action, points off; `hand_freq`, the same by hand; `gap`, the EV between a hand's two best actions, % of the pot off; `main_action_wrong_pct`,
hands whose main action the better solve takes under 5 % of the time; `wrong_beyond_Nx`, hands whose better action is the worse one in truth though it is better by more than N times the gain;
`moved_*`, how far the play and the gaps moved for the last doubling of the deals, the largest at a common decision; `fewest_visits`, at a common decision (the example prints how many are under 10,000).

## What it says

**After the flop**, often reached decisions, mean (worst) of the 8 spots at each target:

| Target, % of the pot | Range frequency, points off | Main action wrong, % of hands | Time against 0.5 %, from the least to the most |
|---|---|---|---|
| 5 | 8.8 (13.9) | 5.3 (12.5) | |
| 2 | 6.4 (9.4) | 3.6 (9.8) | |
| 1 | 5.0 (8.3) | 2.6 (7.0) | |
| 0.5 | 3.8 (7.1) | 1.7 (4.5) | 1 |
| 0.3 | 3.0 (5.7) | 1.2 (3.1) | 1.2 to 1.3 |
| **0.2: good** | 2.2 (4.1) | 0.6 (1.6) | 1.1 to 2.0 |
| 0.1 | 1.3 (3.3) | 0.3 (1.6) | 1.4 to 2.9 |
| 0.03 | 0.3 (0.5) | 0.0 (0.0) | |

The 0.2 row was measured after a merge with newer solver code; its rows at 0.5, 0.3 and 0.1 % came out as those here.

## Three questions to agents who had only the skill

Each got the skill, the program, one file and a player's question; nothing in the task spoke of how good the file was.

| File | Question | What came back |
|---|---|---|
| a flop stopped after 10 iterations (38 % of the pot) | how often to c-bet 76s and AK, which size | said first that it is not settled, gave no frequency and no size, solved for two minutes, asked whether to go on. It leaned on a second solve that was at 7 % still: the skill now asks for a better one that is `rough` at least |
| a 30bb hand before the flop with 200,000 deals (9 %) | how often K8o opens and A5s 4-bets | dealt 18 million more and 30 million with another seed, and said that the 78 % in the file is wrong (it is 1 to 2 %). It found that one hand can swing inside a decision that is `good`: the skill now says to give no frequency where two actions are about equal |
| a good turn (0.15 %), a check-raise all-in that hardly ever comes | how often to call KT and A8 | gave no frequency, said why, answered with the price of the call against ranges it named, and asked for the player's. The skill now says that which hands call is a guess there too, and how to hold a hand against a range |
