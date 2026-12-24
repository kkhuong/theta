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
