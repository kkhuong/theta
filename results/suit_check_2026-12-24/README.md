# The suit check: a measured gain that is true whoever wrote the strategy (2026-12-24)

A suit-reduced tree leaves turn and river cards out and reads their values from a twin card with the hands' suits swapped.
That is exact only while suit twins (AhKh and AsKs on a board where hearts and spades are alike) play the same. Until now
every *writer* of a strategy had to keep them equal (`Game::tie_suit_twins`); one that forgot gave a wrong answer AND a wrong
accuracy, together and in silence. Now the *reader* checks: a measuring walk compares the opponent's reach with itself under the
swap at every deal, and where they differ it walks the left-out card on its own. This is steps 2 and 3 of the audit of
2026-12-24 (2-way, CPU walks; they also measure a GPU solve after its read-back).

## Before the code: what the change touches

### Every walk that sums over cards

`chance_sum` (f32) and `chance_rows_sum` (f64) are the only 2-way places that read a left-out card. Their callers:

| Walk | Who asks | Through the check? |
|---|---|---|
| `fast::br_nodes` | `exploitability_fast`, `_evs`, `_gaps`, `exploitability_per_player`, `ev_fast`, `hand_evs_fast`, `node_hand_evs`, `node_hand_values`. So: every stop rule (`solve_with`, `realize`, the study loop, Play's exact turns and rivers), the spike guard and the settle rule (they only see the number), reports, exports, auto sizing, a save after opening, a GPU solve after read-back | **yes** |
| the same, called by `rnr.rs` and `why.rs` | the read's gain, action EVs next to a trusted read, the plain part of WHY | **yes**, they call `br_walk` |
| `solver::values` (f64) | `exploitability`, `ev`, `hand_evs`, `node_ev_weight(_at)` (EQR, UPI's `calc_ev`) | **yes** |
| `solver::both_values` (f64) | `player_results`, `results_line`, `node_mes_weight`, theta-pio | **yes** |
| `river::br_walk` | river subtrees of `br_walk` | nothing to do: a river deals no card (the audit listed it) |
| `rnr_walk::hero_values`, `villain_values` | "trust the read": the trust game's gap, its best response | **not yet** (audit step 5): the reach is a pair of rows, the free villain has a tree of his own |
| `why_walk` | WHY's batched pieces | **not yet** (step 5): one walk carries many reaches |
| 3-way `chance_*` (`multiway/solver.rs`) | every 3-way gain and EV | **not yet** (step 4), see "What the multiway step needs" |
| `br_install::install` | writes a best response (play as model) | no: it writes, it does not measure; the gain measured after it is checked (step 7) |
| `solver::install_mes` | UPI's exploitative strategy | no: expands the tree first |
| `fast::walk_nodes`, `variants`, `rnr_walk` (solving), `cfr` | the iterations | no: solving keeps the fast sums, and `tie_suit_twins` stays (without it a solve converges to a game that is not poker, however honestly it is measured) |

### What could tell twins apart

| Part | What happens |
|---|---|
| Storages: f32, 16-bit, low memory (last iterate), compact, compact_avg | the walk compares *reaches* (range x every row played so far), so it does not matter where a row is kept |
| Shared river subtrees, left-out hands (compact) | read as instances, again for a card walked on its own |
| Bunching: marginal, separable, exact | the weights are per board; a card walked on its own uses its twin's board, right only if the two boards' weights are equal: `verify` compares them bit for bit in `set_bunching` |
| Payouts: chips, rake, ICM, satellite, bounty, tables | no card in them |
| Dead-card rivers (`IDENTITY_PAIR`) | no swap, so the reach equals itself; right only while no hand holds either card and neither suit can flush: `verify` |
| Nodelocks, frozen hands | in the rows. A lock whose twins are up to 1e-5 apart is accepted (`symmetry.rs`): the check then sees it and measures it as it is |
| `set_fast_isomorphism` (full tree, cards skipped) | the skipped cards go through the same function |
| Swap tables themselves | the walk cannot see a wrong table (it would swap wrongly twice): `verify` |

### What could go wrong without an error

1. The comparison runs on the wrong player's reach, or the result is swapped back wrongly. Would show as a number between the reported and
   the true one. Test: equal to the expanded tree's in every storage and payout, twins parted.
2. The slow walk starts for nothing: rows that differ by rounding only. 16-bit sums are rounded at random *by hand index*. Every iteration ends
   with a tie, which copies codes, so after an iteration they are equal; but a solved f32 game turned into 16 bits (`set_compression`, an f32
   file opened in 16 bits, a warm start) is rounded outside an iteration. Test: the count is 0 after each of them.
3. A result that depends on the thread count (the order of a sum). Rows are kept per card and added in card order. Test: 1 and 4 threads, same bits.
4. A slower solve. Timed below.
5. A changed answer where twins are equal. Test: same bits before and after on every spot of `examples/twins_check.rs`.
6. `verify` refuses a game that worked. Test: the whole suite; it runs at every build.

## What was built

- `crates/theta-postflop/src/twins.rs`, for any number of players: `left_out` (the comparison and the second walk), `swaps` and `deal`
  (the tables). `chance_sum` and `chance_rows_sum` take the rows of the cards walked on their own; a solving walk passes none.
- `measure.rs`: the f64 measuring walks, moved out of `solver.rs` (its 3,000-line limit), with `verify_twins` and `left_out_walks`.
- `Game::verify_twins` at the end of every build, before a file goes into a game (`save::install`) and in `set_bunching` (an error leaves
  the game as it was, but for dead-card rivers built one by one). Bunching: `GameBunching::twins_alike`.
- `Game::left_out_walks()`: how many left-out cards the measuring walks valued on their own, all told. A caller reads it before and after a check.
- 16-bit rows (`Orbits::round_alike`): twins whose numbers were equal get equal codes when a solved game is rounded to 16 bits outside
  an iteration (`set_compression`, an f32 file opened in 16 bits). Without it a tied Ks7s2c4c game walked 78 left-out cards after
  `set_compression`, for rounding alone.

Different from the audit: `river::br_walk` needs nothing (no card comes after a river); the result is not swapped back in a step of its own,
because the sum over the left-out cards already reads a row in the twin's frame through the swap; the count is per game, not per call; WHY's and
the trusted read's plain `br_walk` calls got the check for free.

**A fault found on the way** (older, not about twins): a `compact_avg` **flop** written out on the full tree (`expand_isomorphic`: a
nodelock that tells suits apart, UPI) lost the strategy sums of its left-out turn cards, which then played their last iterate: 21.59 % of
the pot became 22.15 % on a short Ks7s2c test solve with twins tied. Fixed in `fast::copy_framed`; the test
`compact_sums_survive_isomorphic_expansion` now has a flop.

## The proof

Tests: `src/twins_tests.rs` (they switch the tie off or set twins apart by hand, which no public call can do). "True" is the same strategy on the
tree with every suit written out. No ante (the pot is the dead money).

**Solves whose tie is switched off**, nothing else touched. AsTs6d3d, AA,AKs,AQs on both sides, pot 10, 50 behind, chip EV, 2,500 iterations
(f32 and 16-bit: DCFR; the others DCFR+), % of the pot:

| Storage | Read from the twin (before) | The new walk | Every suit written out |
|---|---|---|---|
| f32 | 0.2767 | 3.5526 | 3.5526 |
| 16-bit | 0.0081 | 0.0103 | 0.0103 |
| low memory | 1.1548 | 5.3538 | 5.3538 |
| compact | 1.1150 | 5.6408 | 5.6408 |
| compact_avg | 0.3285 | 5.5198 | 5.5198 |

**Twins set apart by hand**: 5 turns (two-tone, monotone, paired, two double pairs of suits; with dead-card rivers) x 5 storages x chips, rake,
ICM, marginal, separable and exact bunching, a nodelock, and 7 flops. Compared: the gain, each player's gain, EVs, every hand's EV, best responses at
a node and below a left-out card, by the f32 and the f64 walks. Largest difference allowed: 0.002 % of the pot. All pass. With the old read 6 of
the 11 tests written by then fail (`raw/old_read_vs_true.tsv` has every spot's two numbers).

Also: a file whose twins differ opens with its true number in every storage; 1, 3 and 4 threads give the same bits; eight wrong tables, a dead card
somebody holds, and one flipped bit in the bunching weights of a twin board (each method) are refused.

**Twins equal: the same bits.** `examples/twins_check.rs bits` solves 200 spots (8 boards, 5 storages, the payouts and bunching methods above) and
hashes every measured number: identical before and after, in the release build and in the test build (`raw/bits_same_before_and_after.tsv`).

## What it costs

Release builds, one thread, processor time (not the clock), 6 interleaved rounds of 3; medians in ms (`raw/timing.tsv`). The machine was busy with
other work, so differences of about 1 % mean nothing; a rerun on a quiet machine is owed. Wide ranges, pot 1000, 2500 behind; a solve is 100
iterations (turns), 20 (separable) or 10 (flops) with a check every 10.

| Spot | Check before | after | Solve before | after |
|---|---|---|---|---|
| Ks7s2c4c f32 chips | 4.85 | 4.82 | 585.60 | 591.50 |
| 8s6s5s2s f32 chips | 3.22 | 3.23 | 376.40 | 378.05 |
| 8s6s5s2s 16bit icm | 7.53 | 7.51 | 852.60 | 851.85 |
| Ks7s2c4c compact chips | 4.96 | 4.97 | 796.20 | 801.25 |
| Ks7s2c4c f32 separable | 107.96 | 108.58 | 941.00 | 938.80 |
| Ks7s2s 16bit chips | 228.60 | 228.91 | 5009.00 | 4981.45 |
| Ts9s4d f32 chips | 499.05 | 500.40 | 6168.65 | 6157.65 |

A check changes by -0.6 to +0.6 %, a solve by -0.6 to +1.0 %, both ways and inside the noise: under the 2 % limit, so no cheaper form was tried. A
check with parted twins costs up to a full-tree check (not timed).

`verify_twins` (test build, medians of 9): 0.001 ms on a turn and 0.02 ms on a monotone flop (0.2 % of the build). With bunching: 0.03 ms (marginal,
turn), 0.2 ms (separable, turn), 14 ms of 307 ms (separable, monotone flop: the largest share, 4.6 %), 2.3 ms of 3.6 s (exact, monotone flop).

## What the multiway step needs

`twins.rs` takes lists: the reach of every opponent, a swap table per opponent and suit pair, the left-out cards. The twin stands only while
**every** opponent equals himself under the swap (`every_opponent_is_asked` runs it with four). For `multiway/`, 3 to 9 players:

1. `ChanceNode::iso` holds `(card, rep, swap)`: map it to `tree::Mirror`. The walks pass all reaches, the valued player's own too: leave that one out.
2. Route `values`, `values_both` and `install_br` (`multiway/solver.rs`); `chance_sum` and `chance_sum_rows` take `Own` rows as the 2-way sums do. The river
   code (`multiway/river.rs`, its `chance_sum_rows` too) passes none while it solves.
3. Swap tables there hold `u32::MAX` for a hand that cannot be dealt after the swap: `left_out` already reads that as "must have no reach". `twins::swaps`
   refuses it, so give it `None` for a swap the ranges do not allow (there: an empty table), and the hands as card pairs (there: combo numbers).
4. `verify`: one `Seat` per player, `twins::deal` with the cards held by any seat. The bunching weights are per player and board
   (`rb`, one `q` per player): compare them as `BoardWeights::Marginal` is compared here, over all players.
5. With more than two players a gain is one number per player, and the best response of each needs its own walk: the cost of a parted check
   grows with players x left-out cards, at most a full-tree check each.
6. The tie copies the first twin there (`Twins::tie`) and takes the mean here: either is fine for the check, which only asks for equal bits.
7. The 3-way GPU measures on the device through twins during the solve; its final figure must come from the CPU walk.

## Not covered yet

- "Trust the read" (`hero_values`, `villain_values`), WHY's batched walk, 3-way (audit steps 4 and 5).
- The sentence "Matching hands played differently; accuracy measured with every suit written out": the count is there (`left_out_walks`), the
  sentence is not. `accuracy_warning` means "unstable" to its readers (the app's badge, `mode.rs`, the text answer), so it needs a second kind there.
- A nodelock whose twins differ by up to 1e-5 is still accepted on a reduced tree: it is now measured as it is, with the slower check each time. Tying
  such a lock when it is set (audit step 7) would avoid that.
- A 16-bit warm start and `restart_keeping` round outside an iteration: a check before the next iteration walks the left-out cards. No shipped caller
  checks there.
- Metal and a *reduced* 16-bit game (audit A6): corrected on 2026-12-25. This said that its checks were true and slower, while a test of the same
  branch asserts that no left-out card has to be walked on its own; on a Mac that test failed (546 cards of a two-tone turn). Every GPU kernel now
  gets a 16-bit tree written out in full (`subtree_plan::prepare_full`), as CubeCL and postflop_solve already did
  (results/merge_2026-12-25-7, "Metal's 16-bit rows").
