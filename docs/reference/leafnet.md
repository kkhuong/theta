# The leaf net: learned flop values for preflop solving

`nash` with `postflop: {"type": "leafnet"}` (Monte Carlo engine) values every 2-way pot that sees a flop with chips
behind by a small neural net instead of exact flop solves (`postflop: {"type": "realization"}`) or the bucket model
(`basic`, the default). It is **opt-in and experimental**: it stays so unless it beats the bucket model against Octopi
(section "Validation").

## What it predicts

For a 2-way end of the preflop tree (the two ranges that reach it, the stack-to-pot ratio, who is out of position)
it predicts, per player and hand class, the class's postflop value minus its check-down value as a share of the pot:
exactly the table an exact realization solve gives (`theta_preflop::realize::Solved::delta`), which the Monte Carlo solver adds
to the showdown value of every deal ending there (theta-preflop's `realize`, `docs/USAGE.md` §8). The rest of the
realization machinery is shared: rounds, averaging, the zero-sum correction of each end, kind means for pots of three
or more.

## Model (`crates/theta-preflop/src/realize/leafnet.rs`)

- One row per player and hand class: the smoothing features of `theta_preflop::realize::features` (a cubic in the class's all-in
  equity against the other range, pair, suited, ranks, gaps, ace) plus the class's own weight, both ranges' widths
  (share of hands) and mean strength (equity against a random hand), where the class sits in its own range by equity
  against the other range, the range's equity, ln(SPR), 1 / (1 + SPR), out of position, and equity x ln(SPR):
  31 inputs (`leafnet::rows`).
- An ensemble of MLPs (inputs normalised with the training rows' mean and standard deviation; two tanh hidden layers;
  linear output), averaged. Predictions are clamped to ±1 pot.
- Pure Rust: forward and backward passes, Adam, minibatches of 512 split over threads
  (`examples/leafnet_train.rs`). No Python at run time or training time.
- Stored as a theta data file (`crates/theta-preflop/data/leafnet.tdat`, `.tdat` kind 3, compiled into the program):
  the meta JSON holds the architecture, the normalisation, the training data's size and errors and the solver
  settings; the `WGTS` section the f32 weights (little-endian). `THETA_LEAFNET=file.tdat` uses another file.

Compared with GTOpen's leaf net (its docs/technical_reference.md): GTOpen feeds both whole ranges (~1,024 inputs) to
~1,300-unit nets trained on ~284k solves from a community pool; theta uses per-class rows with hand features, so a few
hundred solved spots already give ~10^5 rows, and the net is ~5k weights. GTOpen documents that its nets move the
caller's flats (v4 prices the caller ~1 % of the pot higher than v3; calls of a small 3-bet 28.6 % vs 23-26 % in exact
solves); theta's bias is measured below the same way (mean net minus truth over each player's range).

## Training data (`examples/leafnet_data.rs`)

**Old generator: its lines are refused by the trainers; use `theta datagen` ([datagen/README.md](../../datagen/README.md)).** The nets of today were
trained on them; the text stays as their record.

Random 2-way spots, each solved exactly on ONE flop (drawn from the 44 flop classes by weight) with realization's
default tree and accuracy (flop 33 %, turn 75 %, river check / all-in, all-in the only raise, cap 2, 2 % of the pot or
60 iterations, 16-bit, floor 0.002; every pot is 10bb, where each of these sizes is a legal bet: in pots under about 3bb, limped ones, the nets know nothing
of the smallest bet of one big blind that exact flop solves have there since 2026-12-30): both ranges the top 6-65 % of hands by all-in equity, sometimes capped (the top
2-10 % removed: a caller's range), with noisy weights and a mixed edge; SPR log-uniform from 0.6 to 15. One flop per
spot: the targets are noisy (a single flop's value of a class varies by ~0.24 pot), but the net learns their mean over
flops, which is what a preflop solve needs. Rows are weighted by the class's weight on the board plus 0.02, so classes
outside a range (the floor) are still learned: their values decide whether a preflop solve brings them in.

The generator is resumable (it counts the lines of its output and goes on), waits while `theta tune` runs or while swap
grows (256 MB in a minute), sleeps while a file `PAUSE` sits beside its output, stops at `LEAFNET_STOP_AT` (unix
seconds) and uses `THETA_THREADS` threads; `LEAFNET_TARGET`, `LEAFNET_MAXIT`, `LEAFNET_SPR_MAX` trade accuracy for
speed (measured in results/leafnet_2026-12-14/README.md), `LEAFNET_WORKER(S)` split the spots over processes,
`LEAFNET_OFFSET` starts at another spot number. `LEDGER=path` (or `LEDGER_RANGE=a..b` on a pod) takes the spot numbers from the shared
spot ledger instead (several machines, no duplicates or gaps, crashed workers reclaimed: docs/USAGE.md section 20). The trainer takes several files (comma-separated) and
`LEAFNET_FRACTION` for a learning curve:

    THETA_THREADS=6 LEAFNET_TARGET=3 LEAFNET_MAXIT=40 LEAFNET_SPR_MAX=8 LEAFNET_OFFSET=1000000 \
      cargo run --release -p theta-api --example leafnet_data -- results/leafnet_2026-12-14/data_v2.jsonl 20000
    cargo run --release -p theta-preflop --example leafnet_train -- results/leafnet_2026-12-14/data.jsonl,results/leafnet_2026-12-14/data_bench.jsonl crates/theta-preflop/data/leafnet.tdat 40 5 48   # the shipped file's settings
    cargo run --release -p theta-preflop --example leafnet_eval -- results/referee_bb_vs_co_20bb/ranges.json octopi results/realize2_2026-12-14/perflop_octopi_default.json

### Opt-in: warm starts, check cadence and turn-subgame samples

`leafnet_data` has three opt-in switches (`spots::Gen` in `examples/leafnet_spots/mod.rs`; measured in
`results/leafnet_fast_2026-12-21/README.md`). **None of them paid, so they stay off**: warm starts needed more
iterations than cold solves (their label bias was not settled), a finer check cadence saved iterations but no CPU, and
subgame samples did not lower the net's held-out error. None of them changes the stop rule: a solve still runs until its own
exploitability, measured exactly on its own game, is within `LEAFNET_TARGET` or `LEAFNET_MAXIT` iterations have run.

- `LEAFNET_WARM=strategy` (or `regrets`, `as-regrets`): each solve starts from the last solve on the same flop, mapped onto its own
  tree by `theta_postflop::warm::transfer_from_neighbour` (the same board and hands, other weights and stacks). The
  spots are taken in blocks of `LEAFNET_BLOCK` (220), each block by flop and then SPR. `LEAFNET_WARM_EQ` (2) is the
  number of iterations the seed counts as; `LEAFNET_WARM_WEIGHT` (0.3) is the weight of the two regret methods.
- `LEAFNET_CHECK_EVERY`: iterations between exploitability checks (default 20).
- `LEAFNET_SUBS=k`: after the solve, `k` turn cards on every flop line that reaches the turn (check-check, bet-call,
  raise-call; `LEAFNET_SUB_MIN_REACH`, default 0.05, is the share of both flop ranges a line needs). Each card is read
  as an extra sample: the turn-rooted subgame's class values under the flop solve's strategies, as a share of the
  node's pot. Each sample has its own exploitability, and it is kept only when that is within the target. Samples go
  to OUT's `.sub.jsonl` with `source: sub` and the parent's `n` and `parent`. Chip spots only.

With any switch on, the lines gain `iterations`, `cpu_seconds`, `check_every`, `warm` and `subs`, and resuming goes by
the spot numbers already written. Subgame samples are correlated with their parent: `leafnet::split` puts them in their
parent's position, so a parent and its children are always on the same side. The trainer measures the held-out error
on flop-rooted spots only, weights the samples by `LEAFNET_SUB_WEIGHT` (1; 0 leaves them out) and takes
`LEAFNET_EVAL_ONLY` files whose spots only measure. `examples/leafnet_fast_bench.rs` compares the switches against the
cold solve on the same spots.

## Held-out positions

The trainer measures its error on positions it never trains on (`leafnet::split`, after GTOpen PR #222). A
**position** is the pair of ranges (weights to 1e-6): the same ranges at another SPR, on another flop or under other
solver settings count as the same position. Exact repeats (same ranges, SPR and flop: the same spot solved again) are
kept once. A position is held out when any of its spots has `n % 10 == 9`, so no position is ever on both sides, and
`LEAFNET_FRACTION` drops training spots only. No option turns this off. The trainer prints the counts (spots read,
repeats dropped, positions, held-out positions and spots, spots moved to the held-out side) and stores them in the
net's meta (`split`). Tests: `split_keeps_held_out_positions_out_of_training`, `shipped_data_split_is_clean`. Audit
and counts: `results/leafnet_heldout_2026-12-15/README.md` (no leak; the shipped file's 204 spot lines are 172
positions).

## Validation

See `results/leafnet_2026-12-14/README.md` for the numbers of the shipped file: held-out error, error and bias against
the 44-flop exact truth of the referee spot (8-max 20bb, CO opens, BB calls, Octopi's ranges), and the 20bb 8-max
comparison with Octopi (`results/realize2_2026-12-14` method: bucket model 1.43 points per action, realization 2.66).

## The ICM net

Under tournament payouts a chip value does not price a flop: risk costs prize money, so both players lose by betting
into each other compared with checking down, and the short or covered stack more. The chip net's values, taken as
shares of the pot's prize-money swing (what theta does under ICM without this option), miss that. The ICM net
(`postflop: {"type": "leafnet", "icm": true}` with `equity: {"model": "icm"}`, no bounties; experimental) learns it
(after GTOpen PR #224's goal, re-implemented: GTOpen corrects the chip share through its ICM conversion with a
stack-off rule; theta trains on ICM solves directly):

- **Target**: per player and class, postflop minus check-down value in prize money divided by what the pot is worth to
  that player (its ICM value if it wins the pot minus if it loses it), from exact flop solves with ICM payoffs
  (`theta_postflop::realize::solve_flop_evs_icm`: `Game::set_icm` on the bet tree and the check-down tree). The other
  stacks may be the whole field left, at any table: up to 10 players left the values are Malmuth-Harville by subsets, above
  it the same model by DE-ICM (`theta_payout::mtt_de::equities_with_busted`, 2026-12-23).
  A flop where winning the pot is worth less than a trillionth of the largest difference between two prizes to either
  player (a safe seat, equal prizes) has no such target and is refused (`realize::MIN_POT_WORTH`; why there:
  `results/postflop_mtt_icm_2026-12-23`). The shipped nets were trained on tables of 3 to 9 players; no data with a larger
  field exists yet.
- **Inputs**: the chip net's 31 plus two ICM features, `realize::leafnet::icm_features`: for each player (own,
  other) `ln((V(win pot + E) - V(win pot)) / (V(lose pot) - V(lose pot + E)))`, with `V` the player's ICM value and `E`
  the effective stack behind: what winning the stacks behind adds over what losing them costs. 0 in a chip game and
  winner-take-all, negative where ICM makes losing hurt more.
- **Data**: `leafnet_data` with `LEAFNET_ICM=1`: the chip generator's spots (same ranges, SPR and flop for the same
  spot number) under a tournament around the pot: 3-9 players left; a final table (all paid, top-heavy), its bubble
  (one fewer paid), a satellite (equal seats) or winner-take-all; one player covering the other by up to 3x; the
  others' stacks log-normal around an average of 8-60 big blinds. The line gains `icm` (features, kind, stacks,
  payouts). The trainer trains the ICM net (33 inputs) whenever its data has such lines, the chip spots alongside
  with features 0, and reports the held-out ICM spots' error against the chip net and the check-down.
- **In a solve**: each 2-way end's features come from the stacks at the end and the payouts
  (`realize::end_icm_features`); the net's shares are put into the units the Monte Carlo solver applies (it scales
  every player of an end by the first player's swing, so player `i`'s values are scaled by `s_i / s_0`).
- **Shipped model** (`data/leafnet_icm.tdat`): 100 ICM spots plus the chip net's 204, 5 nets x 48 hidden.
- **Accuracy** (`examples/leafnet_icm_eval.rs`: 9 test spots solved exactly with ICM on 8 flops each): whole-range
  error 5.9 % of the pot's prize-money swing (RMS) against 16.6 % for the chip net and 16.2 % for the check-down;
  single class 6.2 vs 14.6 %. A first check on few spots: `results/gtopen2_2026-12-16/README.md`, section 4.

## The tournament net (ICM, MTT ICM, FGS, bounties)

Under FGS (and MTT ICM, bounties) theta used to value a flop with the chip net, its shares applied as shares of the
pot's prize-money swing: off by 19 % of the swing against flop solves paid the FGS value of the stacks after the
hand (results/leafnet_fgs_2026-12-20: 28 2-way ends of 8-max 20-40bb FGS spots). Realization's chip solves,
applied the same way, were off by 13 %. A pot that goes postflop can bust a player, and then there is no next hand.
The tournament net prices that under any valuation:

- **Inputs**: the chip net's 31 plus eight, `realize::leafnet::tournament_features`, read off the active valuation's
  value curve of the end (`realize::end_curve`: `Valuation::end` of every stack the out-of-position player can end
  the hand with; under FGS the next hands simulated, then ICM; a stack of 0 busts its owner). For each player (own,
  then other), four log ratios to a chip game (0 there): what winning the pot plus the effective stack E adds over
  winning the pot, per the player's swing, against E / pot; what losing E after losing the pot costs, likewise; the
  same two at E / 2 (the curve's bend). The ICM net's two features were the log ratio of the first two.
- **Target**: as the ICM net's: postflop minus check-down value as a share of the player's swing, from exact flop
  solves whose terminals are paid the valuation's value of the stacks after the hand
  (`theta_postflop::realize::solve_flop_evs_curve`, `Game::set_utility` on the bet tree and the check-down tree).
- **Data**: `leafnet_data` with `LEAFNET_ICM=1` (features from the spot's ICM table,
  `tournament_features_icm`) and with `LEAFNET_FGS=1` (the same tournaments valued by FGS at depth 2: the two
  players on the button and in the big blind, blinds 0.5/1, BB ante 1bb posted first from the stack; the line gains
  `tour` with the features and the curve). `leafnet_train` with `LEAFNET_TOUR=1` trains it (chip spots get
  features 0).
- **In a solve**: `postflop: {"type": "leafnet"}` under any tournament model uses the tournament net (since 2026-12-26; before, only with
  `"icm": true`, and a call that did not say it got the chip net). `"icm": false` asks for the chip net, which then warns; `"icm": true` is
  refused under chip EV, where the chip net is always used. The chip net is also taken by itself where prize money is linear in chips: two
  players without other tables, or one prize (without bounties, FGS, continuation values or a stack to reach). That hand is the chip EV hand,
  and the tournament net, trained on tables of 3 to 9 players, only adds its own error there. The answer names the net (`leaf_net`: `tournament`, `icm` or `chip`), and so does
  the file of the hand (`engine.flopvalues.net`, with the net's fingerprint), so an opened hand warns as its solve did.
- **Warnings**: `leafnet_error` (how far the tournament net is off by the tests below, in % of the pot's prize money: 1.9 with every
  player left paid, 2.5 on the bubble, 3.1 with one prize, 3.7 under FGS, 6.4 in satellites, its weakest kind), `leafnet_chip_under_payouts` (the
  chip net: 13.2, 14.8, 3.5, 19.4 and 31.0), `leafnet_linear` (the tournament net asked for where the chip net fits), `leafnet_unchecked` (below) and
  `leafnet_unraked` (chip EV with rake). A net of your own (`THETA_LEAFNET_TOUR`, `THETA_LEAFNET`) has no figure: the warning says so. A net
  trained again needs its own figures in `theta-api/src/nash/leafnet.rs`.
- **The sum**: the EVs of a hand valued by this net need not add up to the prize pool exactly (99.95 of 100 with 50/30/20): each player's values
  are predicted on their own.
- **Cost**: Each end's curve costs 0.2-0.9 s under FGS at depth 2 and next to nothing under ICM.
- **Exact alternative**: realization with `tournament: true` solves each end's flops with the same payoffs
  (docs/USAGE.md §8).
- **Training**: `LEAFNET_TOUR=1 leafnet_train`. A spot-player whose share of the swing passes
  `LEAFNET_TOUR_LIMIT` (3) is left out: a pot worth almost nothing to that player, such as a satellite seat all but
  won, gives shares in the thousands. Predictions are held to +-3 of the swing, since in prize units a class can lose
  more than the pot's swing.
- **Shipped model** (`data/leafnet_tour.tdat`; `THETA_LEAFNET_TOUR=file.tdat` uses another): 955 tournament spots
  (418 FGS, 537 ICM) plus the chip net's 204, 5 nets x 48 hidden, 60 epochs.
- **Accuracy** (whole range RMS / single class, % of the pot's prize-money swing): 2.5 / 5.5 on the 28 FGS-exact
  ends (`examples/leafnet_tour_eval.rs`, theta-preflop), where the ICM net gives 9.2 / 10.0 and the chip net 19.4 /
  19.4. On the ICM net's 9 exact ICM test spots (`leafnet_icm_eval` with `LEAFNET_TOUR_NET`) it gives 5.9 / 5.3,
  the ICM net 5.9 / 6.2. Those sets chose the shipped variant; on fresh data solved after shipping it gives 3.7 /
  6.0 on 22 new FGS ends (ICM net 8.4 / 9.3) and 3.6 / 4.6 on 24 new ICM spots (ICM net 7.7 / 7.0; satellites
  6.4 against 14.7). Details, learning curve and data estimate: results/leafnet_fgs_2026-12-20/README.md.
- **Not checked yet**: other tables (`mtt_icm`), bounties, satellites that end at a stack (`milestone`), continuation values and two players (with bounties or FGS). All training and test spots are single tables of 3-9 players
  without bounties; `nash` then adds the warning `leafnet_unchecked`. Under `mtt_icm` the net's inputs are inside the
  training data for ordinary payouts and often outside it late in a satellite
  (results/leafnet_fgs_2026-12-20/mtt_features.sn).
- **Zero-sum**: realization's tables in prize units (this net, the ICM net, `tournament` solves) keep their range
  means. Two players gambling postflop both lose prize money to the rest of the table; until 2026-12-20 the means
  were forced to add up to zero, which cancelled most of that.

## The three-player net

Ends where **three players** see the flop with chips behind (open + flat + big blind, called squeezes, limped pots)
used to take the kind means: the mean table of the solved or net-valued 2-way ends of the same role and stack-to-pot
class, which ignores the third player. `three_way: true` (on `postflop: leafnet` or `realization`) values them with the
three-player net instead (`crates/theta-preflop/src/realize/leafnet3.rs`; idea from GTOpen PR #268, Apache-2.0,
re-implemented in this design, no code copied). Experimental and opt-in; chip EV only (tournament models keep the kind
means there); four-way ends keep the kind means.

- **Target**: per player and class, postflop minus check-down value as a share of the pot, as the 2-way net. A
  net that outputs zero is exactly the check-down (the plain solve); the three range means are corrected to add up to
  zero (chips only move between the three players). The ends' report source is `leafnet3`.
- **Inputs** (`leafnet3::rows3`, 45 per row): the class's hand features, its all-in equity against each opponent
  and their product, its place in its own range, the three ranges' widths and strengths, the stack-to-pot ratio and
  each opponent's stack relative to the player's, the position (first, middle, last after the flop), and the
  **2-way net's value of the class against each opponent alone** (a prior from theta's two-way knowledge; the net
  learns the three-way correction). Flop-blind: one random flop per training spot, so it learns the mean over flops.
- **Labels** (`theta-api/examples/leafnet3_data.rs`, `theta_postflop::realize3::solve_flop_evs3`): exact three-way
  single-flop solves, flop 33 % (and all-in), turn and river check or all-in, raises all-in only, cap 2, 3 % of the
  pot or 30 iterations, 16-bit, one solver thread per worker; random spots of four kinds (open-flat-BB, called
  squeeze, limped, random ranges). Stacks and the pot are rounded to 0.01 bb, and each hand's value is net of that
  rounded stack, so the three players' values add up to the rounded pot. Training: `theta-preflop/examples/leafnet3_train.rs` (held out: spot number
  `n % 10 == 9`). Preflop check: `theta-api/examples/leafnet3_preflop.rs`.
- **File**: a `LeafNet` (`.tdat` kind 3) with 45 inputs; `THETA_LEAFNET3` names it (none is compiled in yet).
- Design, cost per spot, accuracy against held-out exact solves and the kind means, and the full-run plan:
  results/leafnet3_2026-12-20/README.md.
