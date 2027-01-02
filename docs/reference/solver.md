> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Solver

`theta_preflop::nash::Solver` is a port of HRC's "enumerated" engine, the one behind its push/fold
calculations and its preflop-only trees: strategies per hand class (169), at most three players
per pot, Fictitious Play (HRC's default) or CFR+.

**Trees** (`tree`): push or fold, or HRC's two preflop tree configurations, "Simple" and
"General" (ports of its bundled `preflop_simple.js` and `preflop_general.js`), with limps, raise
sizes per bet level and position, flat calls, all-in threshold. A hand that is not all-in at the
end is valued as if checked down, as HRC does for preflop-only calculations. A tree can also come
from a script, as in HRC: see "Tree scripts".

**Equity models** (`nash::EquityModel`):

| Model | What it does | HRC classes |
|---|---|---|
| chip EV | stack in chips; optional rake (no flop no drop, GG, full) | `kD`, `lH` |
| ICM | Malmuth-Harville | `kE`, `kW`, `kC` |
| bounties | knockout or progressive, on top of ICM, MTT ICM or FGS | `lj`, `lk`, `ll`, `kB` |
| MTT ICM | one table of a larger field, given the other stacks | `lg`, `lh`, `li` |
| FGS | ICM after simulating the next hands; optional blind level change | `kX`, `kP`, `qG`, `qI`, `rK`, `rL` |
| continuation | the stacks valued by solving the rest of the tournament for the last 2-4 players (theta only; see "Continuation values") | - |

**Also**: all three ante types, dead small blind, moving button, straddles (single, double,
button), and locking a range at a decision so the other players adapt (`Solver::lock`).

## How it is checked

**When a solve stops:** when each player's gain is within the accuracy, any number of players; 2-way also on the average of the two where `accuracy_of` says `"mean gain"`
(every 2-way solve until 2026-12-28; what the change costs: `results/stop_rule_2026-12-28`). The thoughts before it:
[design note](../design/two_way_accuracy_2026-12-25.md).

Against HRC itself, not just against poker sense. `re/harness` runs HRC's own classes
headlessly; for the same hand the port produces the same tree, the same final stacks and
equities for every showdown outcome, and the same strategy for every hand class after every
iteration, with a difference of exactly zero. That holds for everything listed above, with both
algorithms (CFR+ with HRC's random generator seeded) and 2 to 9 players. `re/harness/fuzz.py`
repeats the comparison on random hands; where HRC's engine gives up (it throws on some
degenerate trees, e.g. three-handed with a small blind as big as the big blind) the port
returns an error at the same node.

Exact agreement needs exact arithmetic: `jmath` reproduces `java.lang.Math`'s `exp`, `ln` and
`pow` bit for bit (the platform `libm` differs in the last digit about one call in ten, enough
to break a tie and send the solver down another path), and `quad` ports the integrator HRC
takes from jquantlib.

Two HRC behaviours the port keeps, and one it does not:

- With full rake HRC counts an uncalled bet towards the raked pot: a 1000 shove into a fold pays
  rake on 1100, not on the 200 contested. The port rakes only the contested pot ("HRC bugs fixed").
- A caller always pays up to a full big blind even when the big blind is all-in for less.
- FGS reports as "start equity" the value of the stacks one hand later.

**FGS depth** is 0 to 20, as HRC's depth rules allow (its wizard's field takes 1 to 19); without one, HRC's
rules choose it by the players at the table (2 to 4: 3, 5 to 7: 2, more: 1). At
depth 0 nothing is simulated: the end states are valued by ICM, as in HRC (`FgsCalculator`
applies ICM below its depth), so the result is that of the ICM model. Compared with HRC through
`re/harness/compare.py` (the `fgs` equity model), identical to the last bit: three players at
depths 0 (two hands), 7 and 10, two players at 10 and 20. Three players at depth 20 were not
compared: HRC's harness had not finished after an hour (at depth 10 it took 11 minutes, the
port 16 s). The work grows quickly with depth and players: on this machine (11
cores, 60 iterations) three players take 2 s at depth 6, 16 s at depth 10 and 51 s at depth 20;
two players under a second at depth 20; four players 232 s at depth 6 and over 15 minutes at
depth 10. Nothing is capped: a job (or the GUI's run) is cancelled as any other, and the
simulation stops at its next future hand on every thread (the hands after the first are valued
in parallel; the cancel flag of the calculation reaches them, `theta_preflop::interrupt::flag`).

**FGS order of work** (`theta_preflop::fgs::FgsMode`). HRC values a hand's end states by recursively solving the next
hands, remembering each. By default theta works breadth first instead (`Calculator::prepare`): starting from the ends
of the tree being built (or the hand asked about), it collects every different hand at depth 1, then every
different hand those lead to at depth 2, and so on to the last depth; then it values the last depth as one batch on
every thread, then the depth above (whose next hands are now all known), up to depth 1. Each hand is valued by the
same code on the same inputs as in the recursion, so the values are identical to the last bit; only where and in
which order the work runs changes. Within a hand, the threshold solver remembers `after_push(player, i, 0)` per
push threshold while the call and overcall thresholds of row `i` are unchanged, and `after_call(player, i, j, 0)` per
push and call threshold while the overcall thresholds after `i`, `j` are unchanged (a version per row, bumped when
a rounded threshold changes); the chains "this seat calls with probability q, else the next one" are walked from
their end in a loop (the same operations as the recursion), and the end-state equities sit in flat arrays. The end
states valued by ICM are valued 8 at a time with one lane per hand (`equity::icm_many`, each lane doing the
operations of `equity::icm` in the same order). `equity::icm` itself visits each subset once in increasing order and
sums the stacks outside a subset by a recursion over subsets that adds them in seat order, as the original summed
them. `THETA_FGS=classic`, `THETA_ICM=classic` and `THETA_ENDS=classic` select the previous order of work;
`crates/theta-preflop/tests/fgs_batch.rs` checks both give the same bits (3 to 9 players, depths 1 to 3, knockout and
progressive bounties, next level, dead small blind, moving button).

**FGS seating** (`theta_payout::equity::next_hand`, `next_hand_played`). A hand's seats are in preflop order, the big blind
last. In the next hand the survivors move on by one: the first to act now is the big blind then. With the dead button rule a
busted big blind leaves a dead small blind (three or more left); with a moving button each busted blind moves the button one
player further instead. So the next hand follows from the order, from who busted and from the button rule; whether this hand's
small blind was dead does not enter. With a moving button and only the two blinds left, HRC gives the same player the big blind
again; the default swaps them (hrc-differences.md). Postflop spots give the order as `table.table_stacks` + `table.seats`.
Tests: `crates/theta-preflop/tests/fgs_seating.rs` (each kind of bust-out against the seats written out by hand).

**FGS on the GPU** (`theta_preflop::fgs::gpu`, class `preflop.fgs`, 2026-12-24; results/fgs_gpu_2026-12-24). The breadth-first
batches are what a GPU needs. The CPU works out each hand's end equities as above; the device runs the 200 (depth 1) or 50 rounds of
threshold searches for all hands of a batch with the same number of players. Within a round every search (a push per seat, a call
per pair of seats, an overcall per triple: 128 with 9 players) reads the round's thresholds and changes none of them, so all are
independent. A round is three launches: `choose` lists, per search, the hands for which a threshold it reads or its window
changed since the last round (another search would give the same answer again), `search` does those (neighbouring threads run the
same search of different hands, so they take the same path), `settle` averages the answers into the thresholds in f32. The
candidates, their order, the moving window and the order of every sum are the CPU's. Three number formats, one source
(`cubecl_backend.rs`): f64 with no operation contracted (the CPU's bits on CUDA); double-float with a fused multiply-add (CUDA
without f64, and `fgs.metal`); and double-float for WGSL devices, whose compilers may turn `(a + b) - a` into `b`: there each
intermediate goes through an exclusive-or with a zero the compiler cannot know, and products use Dekker's splitting instead of
`fma`. The f32 averages are guarded the same way in every format, because a last-bit change of an average at a half moves a
threshold. No standard promises that this works on a driver nobody has tried, so a device has to give the CPU's values on 33 hands of 4
players before its first solve (`self_check`, within 1e-11 of the prizes); the same source from a compiler that reorders sums is off by
3e-4 there and refused. Averages fused into one operation do not show on so few hands, so the check has a round of its own for them: weights
that put an average on a half, where fusing either product gives another threshold. An error while the check runs (a card out of memory) is
no refusal: the next solve tries again. Two batches are on the device at a time, so one is uploaded while the other is solved; a batch
holds up to 256 MB of end equities (about 3,000 hands of 9 players), less where the device's largest buffer is smaller, and the host up
to three of them. No device checks an index, so each batch first needs a proof on the host that none leaves its buffer (`bounds`: the index table, the
first thresholds, the rounds' weights, the sizes, the buffers as made), and `settle` clamps its average to the last threshold, 168, whatever a
device's arithmetic does; a batch that fails goes to the CPU.

DE-ICM works out its field (the other tables) with 4 quadrature nodes side by side, and values the ends of a tree 4
tables at a time (`mtt_de::equities_many`), again with each lane's operations in the original order.

**DE-ICM's quadrature window** (`theta_payout::mtt_de`, 2026-12-16). The paper's window, `x` in `[-3.75, 27.5)`
after `t = exp(x - exp(-x))`, is made for stacks that differ by up to a factor of 1e9. A table player's integrand
summed over the places is at most `s_i exp(-s_i t)` (its clock's rate `s_i`, the stack over 20 times the largest),
so everything past `t` is at most `exp(-s_i t)` of the first prize. Each table therefore integrates up to the first
node where its smallest stack's `s t` reaches 44 (the paper's own margin at a ratio of 1e9: `exp(-44) < 1e-19`) and
no further: 36-63 % of the nodes at stack ratios (largest over the table's smallest) of 2 to 1e4, with the same step sizes (truncating the tail needs no change to
the step). The other tables' part (the field) is worked out only for the nodes asked for and extended when a table
needs more; how far it has been extended never changes a table's numbers (each node is worked out on its own, and
each table reads exactly its own nodes). Against the whole window the equities were identical to the last bit on
every case tried (field sizes 100-2,500, stack ratios 2-1e8, small stacks in the field; test
`window_from_the_stacks_matches_the_whole_window`); the contract allows 1e-12 of the prize pool.
`THETA_DEICM_WINDOW=paper` keeps the whole window (a comparison switch). Measurements:
`results/speed_fgs_icm_2026-12-16/README.md`.

The step size depends on the number of players left, those at the table included (it halves past 50, 200 and 1000), so
a bust at the table can change the grid while the players elsewhere stay the same. The stored field is therefore kept
under its whole grid (step, left end, node count) besides the prizes, the other stacks and the scale. Until 2026-12-21
the grid was missing from that key: with 201 to 206 players left and a table of six, say, hands with a bust and hands
without one read whichever grid was worked out first, and their equities were off by 2 to 40 % in the hands measured so
far (on an artificial payout ladder that pays about nine of ten players left). The stored
fields live as long as the program, so in a long-running app a solve a little below a step could also read the grid of
an earlier solve above it (196 elsewhere: a table of six, then a table of four with the same chips). MTT ICM solves
made before that date with 201-209 or 1001-1009 players left (51-59 with `"method": "de"`), or solved in the same
session as one of these with the same players elsewhere, should be run again (tests
`busts_across_a_step_size_keep_each_tables_equities`, `two_prize_lists_and_two_table_totals_do_not_mix`,
`values_do_not_depend_on_the_calls_before`).

A GPU (Metal) path was considered and left out: Metal has no double precision, and running the threshold solver's
sums, or just storing the ICM values, in single precision moved solved FGS strategies by up to 0.2-0.5 for single
hand classes (results/batch_2026-12-14.md), where our rule asks for identical strategies to 4 decimals.

## Data files

The engine's tables live in `crates/theta-preflop/data/` and ship with theta. A normal build compiles
theta's own versions of them into the program (feature `embedded-data`, `build.rs`), so a binary
needs no file beside it:

| File | Size | What it is | Built in |
|---|---|---|---|
| `2wh.tdat` | 117 KB | heads-up all-in outcome counts of every pair of hand classes (theta's enumeration) with HRC's corrections | always |
| `3wh.tdat` | 23.6 MB | three-way all-in outcome counts (see below) with HRC's corrections | `embedded-data` |
| `abstractions/*.tdat` | 68 MB, 27 files | the precomputed postflop card abstractions ("Card abstractions") | `embedded-data` |
| `lookup7card.dat` | 512 KB | 7-card hand evaluator table | generated by `build.rs` |
| `sklansky.range`, `necombined.range` | 1 KB | hand rankings (Fictitious Play ties, FGS ranges) | always |

HRC's originals are kept beside them (`2wh.dat`, `3wh.dat.br`, `abstractions/*.dat.br`; `3wh.dat` is
git-ignored) and are still read: the programs look in `$THETA_DATA_DIR`, then in
`crates/theta-preflop/data/` of the source tree they were built from, for theta's file first
(`3wh.tdat`, `<name>.<buckets>.<street>.<sha256>.tdat`) and then HRC's (`3wh.dat`, `.dat.br`), and
then use what is built in. A slim build (`--no-default-features`) moved elsewhere needs
`THETA_DATA_DIR`. The `.tdat` files are made from HRC's by `theta-data native` and
`theta-data native-abs` (see "theta data files").

**`3wh.dat`** holds, for every unordered triple of the 169 hand classes (818,805 of them), 13
numbers: how often each possible showdown outcome occurs when those three hands are all-in
preflop (first player wins outright, first and second tie for the pot, and so on; the order is
`betting::OUTCOMES_3WAY`). The 13 numbers of a triple add up to the probability of those three
classes being dealt together, so card removal is built in. `preflop3.rs` reads it.

- Needed for: any pot with three players, the card-removal bookkeeping when a third player put
  chips in and folded, and FGS. Heads-up push/fold works without it.
- Loaded on first use (85 MB of doubles): memory-mapped from theta's table cache and shared with
  every other theta process, or, the first time, decoded (about 0.1 s) and written there (see
  "Preflop tables shared between processes"). If it cannot be found (a slim build without
  `THETA_DATA_DIR`), a solve that needs it fails with an error naming the places it looked.
- Optional, in `crates/theta-preflop/data/abstractions/`: the precomputed postflop abstractions
  (see "Card abstractions").
- Optional, read at run time from `$THETA_DATA_DIR` or `crates/theta-preflop/data/`: `structures.json`
  (HRC's built-in tournament structures; main jar, `net/holdemresources/calculator/structuredata/`)
  and `htmlexport.template` (the page of the HTML export; main jar, `net/holdemresources/misc/`).
  Without them `theta structures` and `--export-html` say where they looked; everything else works.

      unzip -j "/Applications/HoldemResources Calculator.app/Contents/Eclipse/plugins/net.holdemresources.calculator_"*.jar \
        net/holdemresources/calculator/structuredata/structures.json net/holdemresources/misc/htmlexport.template \
        -d crates/theta-preflop/data/

To extract it:

    unzip -j "/Applications/HoldemResources Calculator.app/Contents/Eclipse/plugins/net.holdemresources.preflopdata.holdem_"*.jar \
      'net/holdemresources/handevaluation/preflop/hands/data/3wh.dat' -d crates/theta-preflop/data/

## Rebuilding the equity tables

`2wh.dat` and `3wh.dat` look like opaque arrays of doubles, but every entry is an exact count
divided by a constant: the number of (hole cards, board) combinations with that outcome, over
all combinations (1326 x 1225 x C(48,5) two-way, 1326 x 1225 x 1128 x C(46,5) three-way). All
10.7 million entries are within one unit in the last place of such a quotient.

`crates/theta-data` (`cargo build --release -p theta-data`, then `target/release/theta-data`) works
with the counts, stored as NumPy `.npy` files of unsigned 32-bit integers with the same record
and outcome order as HRC's files (`numpy.load("2wh.npy")` gives a `(14365, 3)` array):

    theta-data gen2 2wh.npy                 # enumerate the two-way table from scratch (5 min)
    theta-data gen3 3wh.npy [classes]       # the three-way table; "0-40" does part of it
    theta-data convert 3wh.dat 3wh.npy      # HRC's doubles to counts
    theta-data compare a.npy b.npy

It has its own evaluator, written from the rules with no data file, so its results do not
depend on anything from HRC.

- Two-way: generated in full; all 43,095 counts equal HRC's. The result is
  `crates/theta-data/tables/2wh.npy` (172 KB), ours to keep and share.
- Three-way: the records whose largest class is one of the lowest 41 (12,341 records, 134,466
  non-zero counts) were generated and all equal HRC's. The full table takes about 7 hours on
  11 cores with the current generator and has not been run. As counts it is 43 MB, half of
  HRC's file.

HRC's doubles are not always the double nearest to count / total: 4,468 of the 43,095 entries of
`2wh.dat` (10 %) and 4,505,092 of the 10,644,465 of `3wh.dat` (42 %) are one unit in the last
place off, never more. theta's table files therefore store the counts and that one-unit
correction per entry (see "theta data files"). The engine uses the exact quotient `count / total`;
the correction gives HRC's doubles back bit for bit (`theta-data verify` checks every entry against
HRC's file). A solve can so differ from HRC's in its last digits, and before it is
solved by more: hrc-differences.md, "The last bit of the equity tables".

## The bunching effect (enumerated engine)

`nash` `bunching: "folded"` (the default; `crates/theta-preflop/src/bunching.rs`, `Solver::set_bunching`)
takes the hands of the players who folded before a two-way showdown out of the deck. GTO Wizard deals every seat a
hand, and so does theta's Monte Carlo engine; HRC's tables (`bunching: "none"`) remove only the live hands.

For a showdown of classes `a` and `b` with folders `j`, each folding class `x` with probability `phi_j(x)` (their
strategy at their fold, as it is when the iteration starts; a nodelocked folder's locked range):

- **Who meets whom.** The pair's weight is multiplied by `M(a, b)`, the average over the combo pairs of `a` and `b`
  of `prod_j P(j folds | the four cards dead) / P(j folds)`. Each factor is exact by inclusion-exclusion over the
  folder's combos: `P(j folds | D) = (S - sum_d s(d) + sum_{d < d'} phi(d d')) / C(48, 2)` with `S` the weighted
  number of folded combos and `s(d)` those holding card `d`. Only the classes of the four cross pairs of cards
  matter beyond the two classes, so the 812,175 combo pairs collapse to 47,008 patterns. The folders are
  independent of each other (two folders may hold the same card); the error of that is second order.
- **The board.** Folder `j` holds a given card of rank `r` with probability `s_j(r) / S_j` (scaled from 52 to the
  48 cards left); summed over the folders that is `q_r`, and a board is dealt with weight
  `prod over its cards (1 - q_rank)`. With `1 - q_r = mean * (1 + eps_r)`, each outcome's probability is
  `E[outcome * prod (1 + eps)]` over the total, expanded to second order in `eps`. That needs, per matchup and
  outcome, the board's rank moments `E[outcome n_r]` (13) and `E[outcome pairs_rs]` (91 rank pairs; `n_r` the cards
  of rank `r` on the board), averaged over the combo pairs: `data/bunch2.tbn`, 14,365 pairs x 104 moments x 3
  outcomes, enumerated over every board of every matchup by `theta-data gen2-bunch`. Random folders give `eps = 0`
  and change nothing. A first-order version (the change per removed card) recovered only 65-90 % of the Monte
  Carlo's shift (small pairs worst); the second order is what ships.
- **How often an action is taken** (since 2026-12-24, `nash/tilt.rs`). To the other players, a decision is worth
  `sum_c P(c | h) EV_c(h)` for their class `h`. Both parts know the folders: `EV_c` through the tables above, `P(c | h)` through a
  tilt. A folder `j` leaves class `x` in the deck `P(j folds | x dead) / P(j folds)` times as often as chance (exact per folder),
  `s(x)` is the product over those who folded before the decision, and an action taken with the range `R_c` (the actor's reach
  times its frequency) has the share `sum_x R_c(x) s(x) co(h, x)`, divided by the sum over all actions, the fold included. With
  two ranges in the pot that is the whole formula. With three, the plain weights know all three ranges and are multiplied by
  `sum_x R_c s co / sum_x R_c co` before the division. The totals (a player's EV) use the same shares over all hands.
- **Weights.** The end nodes count classes by the plain tables, folders or not, so HRC's bookkeeping check that a decision's
  children do not outweigh it is as strict as without the bunching effect. Until 2026-12-24 a bunched showdown's weight carried
  the folders' effect and the fold beside it did not: the last player folded too seldom (7 points at common decisions of
  tables of 7 to 9) and the check had to be loose. `results/preflop_fold_bias_2026-12-24` has the maths, the forms
  compared and the distances to dealt cards.
- **What stays approximate:** the folders are independent of each other (but for the cards at three-way showdowns, below); in pots of
  three, how one folder's cards block two ranges at once; EQ, which the EQR is measured against, is by the plain tables.
- **Refresh.** The folders' tables follow the strategies: before every iteration each set of folders whose ranges
  moved by more than 0.002 in some class since its table was built gets a new table (in parallel; each table on
  one thread, so the numbers do not depend on the thread count), shared by every showdown with those folders, which
  then recompute their tables from their players' reach. Fictitious play moves the ranges less every iteration, so
  late iterations rebuild little. The tilts follow by the same rule, and after a nodelock at once. The tables and tilts are
  brought up to date once more when the iterations asked for are done, so the EVs reported go with the strategies reported.
- **A third player who put chips in.** A two-way showdown after a third player raised (or called) and then folded
  counts that player as a folder whose range is the product of their actions on the way (the raise or call
  frequency, then the fold frequency), next to the players who only folded (since 2026-12-22, branch
  `theta-bunching-3way`). The hand weights there come from the three players' exact card removal; that player is no folder
  in the tilt.
- **Three-way showdowns** (since 2026-12-29) keep the plain three-way table and add what the folders shift. For each of the three
  players and each of their classes: a fixed set of deals (the two others' hands from their ranges, a board), each weighed by
  `prod_j P(folder j folds | the 11 cards seen are dead) / P(j folds)`, exact for each folder; a second factor per card counts that no
  two folders hold the same card. The orders of finish with and without the weight come from the same deals, and only their
  difference is added to the plain table's, so side pots, prizes and bounties are paid as ever. As many deals as the spread of
  the weights asks for (about 1,000 to 60,000 a player). Totals, best responses and exploitability use the same values; the
  totals take the mean of the three players' sides. Against an independent Monte Carlo that deals the folders the mean error is 0.0005
  of the pot over nine spots of 4 to 8 players, that of the plain table 0.004 and up to 0.03: `results/bunching_3way_2026-12-29/`.
  - **When:** measured again when a range moved by 5 % of itself, but not before the solve has half as many iterations again, and
    coarser (up to 5 times) before iteration 60; after a strategy was set by hand (a nodelock, a plot) at the next iteration.
  - **Kept plain:** a player's side where the two others together hold fewer than one deal in 100,000. With no folder nothing
    changes, to the last bit; so with `bunching: "none"`. More than three players are never in one pot of
    this engine.
  - The next hands of FGS are valued by their own simulation, which removes the live hands only.

Checks: `crates/theta-preflop/src/bunching.rs` tests (inclusion-exclusion against brute force, random folders change
nothing, the board table sums to zero), `crates/theta-preflop/tests/pushfold_bunching.rs` (heads-up unchanged,
the direction of the effect, off again gives the plain engine), `tests/dealt.rs` (seats' values and the last player's folds
against dealt cards), `nash/bunching_tests.rs` (the bookkeeping, the best response, every way to read a node), the example
`bunching_dealt` (many hands against dealt cards), the example `bunching_equity` (the model's all-in
equity against an independent Monte Carlo that deals every folder), and `results/pushfold_bunching_2026-12-22/`
(against the Monte Carlo and GTO Wizard's saved call-vs-jam spots; timings). Three-way: the tests of `bunching/three_way.rs`, the example
`bunching_three_way` and `results/bunching_3way_2026-12-29/`.

## theta data files (`.tdat`)

theta's format for the tables (`theta_preflop::native`): a header (magic `THETADAT`, version, kind,
a JSON description) and sections, each a count of fixed-width numbers stored as one zstd frame
after an optional filter (byte planes: all first bytes, then all second bytes, ...; or bit
packing). Everything is little-endian.

- **Equity tables** (`2wh.tdat`, `3wh.tdat`, kind 1): section `CNTS`, the 32-bit counts outcome
  by outcome (every record's first outcome, then every second, ...) as byte planes; then HRC's
  corrections, densely (`ULPS`: 2 bits per entry, the difference plus one) or sparsely (`ULPG`
  gaps between corrected entries, `ULPV` their sign), whichever is smaller. The description
  has `outcomes`, `records` and `total`.
- **Abstractions** (`<name>.<buckets>.<street>.<sha256>.tdat`, kind 2): section `BKTS`, the
  bucket of every combo that misses each canonical board, in HRC's order, 16-bit. The
  description has `name`, `street`, `buckets` and `id` (the SHA-256 of HRC's uncompressed
  layout, which settings name the abstraction by); zstd's checksum guards the data, so loading
  does not hash 300 MB again. Bit packing to the bucket count's width and byte planes were
  tried and compress worse under zstd; the reader accepts bit-packed data too.

Measured on the M3 Pro (`results/format_2026-12-14.md`):

| Table | HRC file | theta file | load (HRC → theta) |
|---|---|---|---|
| `3wh` | 85.2 MB raw, 47.7 MB brotli | 23.6 MB (counts 22.3 + corrections 1.3) | 350 ms → 120 ms |
| `2wh` | 345 KB raw | 117 KB | < 1 ms |
| abstractions (27) | 64.1 MB brotli | 67.8 MB | river 1.2-1.5 s → 0.36 s, turn 170-200 → 50 ms |

zstd (level 19, long window) beat brotli on the counts once they are in columns and byte planes
(brotli's own file of the raw doubles is twice the size); on the abstractions brotli's file is
6 % smaller overall, but zstd decodes several times faster and needs no digest on load.

    theta-data native crates/theta-data/tables/2wh.npy 2wh.tdat crates/theta-preflop/data/2wh.dat
    theta-data native crates/theta-preflop/data/3wh.dat 3wh.tdat         # level 19: about a minute
    theta-data verify 3wh.tdat crates/theta-preflop/data/3wh.dat           # every entry: HRC's doubles and theta's
    theta-data native-abs abstractions/<file>.dat.br abstractions/      # same name, .tdat
    theta-data verify-abs <file>.tdat <file>.dat.br

## Preflop tables shared between processes

The two big preflop tables are decoded once and then memory-mapped (stream W33,
`results/memory2_2026-12-15/README.md`): the three-way table's doubles (85 MB, `preflop3.rs`) and FGS's
range table (92 MB, `fgs.rs`, the running sums over the ranking). Before, every process decoded the
counts (zstd) into its own heap and built the FGS table (about 0.2 s and 250 MB per process).

- **Where:** `tables/` in theta's cache directory (`THETA_CACHE_DIR`, else `~/Library/Caches/theta`,
  `$XDG_CACHE_HOME/theta` or `~/.cache/theta`, `%LOCALAPPDATA%\theta\cache`), or `THETA_TABLE_CACHE_DIR`.
  Files `3wh-theta.tmap`, `fgs3-theta.tmap`.
  `THETA_TABLE_CACHE=off` keeps the old behaviour (decode into the heap).
- **Format** (`theta_preflop::native::mapped`): magic `THETAMAP`, format version, a byte-order tag, the value
  size, the count, a 64-bit key, the CRC-32 of the values and the table's name, padded to 4096 bytes;
  then the doubles in the machine's byte order, aligned for `f64` in the mapping.
- **Key:** what the numbers were made from: for the three-way table the source (a data-directory file
  by path, size and time; the data built into the program by its CRC-32); for FGS's table that key, the ranking (`necombined.range`) and the version of its
  construction. A file whose magic, format, byte order, size, key or checksum does not match is
  rebuilt; the checksum is verified on every open (about 10 ms for both tables).
- **Writing:** a temporary file in the same directory, renamed over the old one, so no process
  ever maps a half-written file and processes that map the old one keep it. Two processes that both
  find the file missing both build it, and the last rename wins (the contents are the same). Any
  failure to write or map (read-only or full disk, no cache directory) keeps the decoded numbers in
  the heap.
- **Same numbers:** the file holds the bits the decoder produced; tests
  `preflop3::tests::mapped_tables_are_bit_identical` and
  `fgs::tests::cached_triple_table_is_bit_identical`, and the preflop benchmarks' outputs are identical.
- **Effect** (M3 Pro, 4 processes at once): FGS depth 2 on a 9-handed final table 276 -> 32 MB private
  memory per process (one 177 MB copy of the tables shared by all), 9 % less wall time; enumerated
  6-max 25bb 158 -> 35 MB per process, 30 % less (no decoding, and the four read one copy of the
  table instead of four, which most likely helps the CPU's shared cache); loading the tables
  0.20 s -> 0.03 s.

## Monte Carlo engine

`theta_preflop::mc::McSolver` (`theta nash --engine mc`, `"engine": "monte_carlo"`) is a port of HRC's
second engine, MCCFR: every iteration deals hole cards and a board, walks the tree once and
updates the regrets of the hand classes that were dealt. It takes the same hands, equity models
and trees as the enumerated solver but is not limited to three players per pot (`--max-active`
defaults to everyone), at the price of sampling noise.

Ported: the sampling loop, nodes and regret stores for preflop and postflop decisions (HRC `mn`,
`mf`, `mh`, `ml`, `mE`, `mA`, `mv`, `lV`, `lu`, `me`), with the xoshiro256** generator HRC deals
with, and betting on all four streets: HRC's two postflop tree configurations, "Simple" and
"General" (ports of `postflop_basic.js` and `postflop_general.js`: pot-fraction and geometric bet
sizes, donk-bet rules, forced check-down by number of players, all-in thresholds), selected with
`--postflop basic|general --postflop-settings '{...}'`. Settings carry the scripts' names in
lower case, e.g. `{"postflop_geo":[[50,100],[75]],"postflop_force_checkdown_after":[3,2,1]}`;
each is a pair `[2-way, multiway]`.

HRC seeds each thread randomly, so the comparison runs its classes on one thread from a fixed
generator state (`re/harness/run_mc.sh`, `compare_mc.py`); the port then deals the same cards
and ends with the same strategy at every node, to the last bit, for 2 to 9 players, every
equity model, preflop tree and postflop configuration. `--threads 1 --rng-state a,b,c,d`
reproduces such a run; by default all cores share the regrets, as in HRC, and results vary
slightly from run to run.

After the flop a hand's strategy is kept per "bucket" of a card abstraction (next section).
`--abstraction` chooses it: `default` is HRC's choice (1024 buckets on the flop, 256 on the
turn and river), a number or `flop,turn,river` picks other sizes of HRC's precomputed
abstractions, and `classes` is a stand-in that needs no data files: the bucket is the preflop
hand class whatever the board, which is crude. Runs with HRC's abstractions are compared with
HRC in the same way and are identical too.

**Several runouts per showdown** (`runouts`, theta's own; `theta_preflop::mc::runouts`). A deal's value at a
showdown depends on board cards that no decision on the way saw: all five after an all-in before the flop, the turn
and river of a pot the tree checks down from the flop. Those cards are pure noise for every regret on the line (an
all-in call swings by about half the pot on the board alone). With `runouts: k` such a showdown is valued at the
mean over the dealt board and `k - 1` more boards that keep the cards seen so far and draw the rest from the cards
nobody holds (folded hands included, so card removal stays exact). That is the same expectation (unbiased: a
Rao-Blackwellised estimate of the showdown value with `k` samples instead of one) with the board's share of the
variance divided by `k`. The extra boards come from a generator of their own, once per deal and street, and are
shared by every showdown of that deal; a strength is evaluated only for the players of a showdown that needs it.
The main generator deals what it dealt before, so `threads: 1` with a seed stays repeatable, and one thread of the
parallel run is the sequential run (`crates/theta-preflop/tests/mc_runouts.rs`). Postflop
calculations (a given board, ranges) always play one runout, HRC's sampler. Default 8 (`nash` `runouts`, CLI `--runouts`). Measured
(`results/mc_cache_2026-12-14.md`): 6-max 10bb push/fold against the exact enumerated answer, 8 runouts at 3M deals
are as close as 1 runout at 10M (about 3x fewer deals, 2x less time); 6-max 20bb with Octopi's tree and postflop
betting against a 40M-deal reference, about 1.75x fewer deals (1.5x less time); the 8-max 20bb Octopi benchmark
against 100M-deal references (with 1 and with 8 runouts), 1.9x fewer deals at 10M and 1.45x at 30M (1.5x and 1.2x less
time), the key frequencies as stable across seeds at 10M deals as with 1 runout at 30M. A deal costs 15-50% more CPU (more where more pots are all-in before the flop).

Considered and not taken: action-dependent baselines (VR-MCCFR, Schmid et al. 2019; Davis et al. 2020) need a
baseline per node, bucket and action (as much memory again as the regrets, 1 GB on the 8-max tree) and HRC's update
already values every action of the updating player's decisions on the line, so the term they remove (sampled
opponent actions) is the smaller one here; stratified or antithetic hole-card deals help only the chance part of
one seat's hand while the regrets of all eight seats are updated from one deal; exact class equity tables
(`2wh`/`3wh`) would ignore the dead cards of folded hands that the sampled deal has.

**Locked actions.** `--lock 'DECISION|ACTION|RANGE'` works in this engine too (HRC `my`): the
action's frequency is fixed per hand class and regret matching shares out the rest. The range
`current` locks the action as it is played after `--lock-after` deals. Unlike the enumerated
engine's workflow nothing is forgotten on locking, as in HRC; `--lock-reset sums|all` applies
HRC's two reset commands (forget the average strategies, or those and the regrets). Save
files carry the locks. Verified like everything else here.

**Locks after the flop of a whole hand** are the port's own: HRC accepts such a lock and
samples with it, but its display throws (`UnsupportedOperationException`: the decision keeps
no strategy sums per bucket, `RangeLockedStore.m1974_a`). Here the node shows the locked
frequencies and shares out the rest by its regrets (what HRC's own sampling plays). A decision
after the flop keeps one strategy per bucket of the card abstraction, and a lock is per bucket:

- `"range": "current"` locks the action as it is played;
- `"buckets": [..]` gives the frequency of each bucket (1024 on HRC's default flop, 256 on turn
  and river; 169 hand classes before the flop);
- with the stand-in abstraction `classes` the buckets are the hand classes, and a range locks
  them as before the flop;
- otherwise a range (per combo, per class or both: `"AA, KK:0.5, AhKh"`) needs a `"board"` (the
  cards up to the decision's street): every bucket that combos of that board fall into is locked
  at the mean of their weights, the buckets no combo of the board reaches at the action's
  current frequency (`theta_preflop::mc::boardlock`). A bucket holds combos of other boards too, and
  the lock holds there as well.

This works in `locks` of `nash` (`--lock 'DECISION|ACTION|RANGE|BOARD'`), in the steps `lock`,
`unlock` and `set_strategy` (with `board`), and `frequency_lock` takes such decisions as it is.
In the GUI, Lock / Unlock locks the action as played; Edit Range opens a text of the action's
range per combo on the board shown (Choose board... first), which may be replaced by combos or
classes or edited by class on the grid ("Edit as grid..."), and Set Strategy takes one such
range per action.

**Range locks in a postflop calculation** are the port's own too (HRC's range editor works by
hand class; these nodes keep one strategy per hand). The same `range` (per combo, per class,
which stands for each of its combos, or both) is mapped the same way through the calculation's
board: each hand of the player's range takes its weight, a hand not named 0. A decision on a
later street needs the later cards: `board` is the whole board starting with the calculation's
(`As9c7h2c`) or only the later cards (`2c`); on the calculation's own street it may be left out.
The lock holds for that runout's buckets. `buckets` and `current` work as before. The same in
`locks` (`--lock 'DECISION|ACTION|RANGE[|BOARD]'`), `lock` and `set_strategy`; in the GUI Edit
Range (per combo, "Edit as grid..." by class) and Set Strategy on such a decision, on the board
shown (Choose board... adds the later cards). Checked: `crates/theta-api/tests/postflop_calc_locks.rs`
(the lock holds through sampling, the strategy shown per hand is the one locked, steps and
`set_strategy`, a turn decision through a runout, saving, loading and sampling on). Against
HRC: files the port saved with range locks on flop, turn and river decisions (`strict`, and
the default `strict,balanced,ir`) load in HRC's loader and sample on identically
(`compare_subtree.py --continue FILE`: every strategy, visit count, end equity and EV sum).

Checked: `crates/theta-api/tests/postflop_locks.rs` (the lock holds through sampling, the
strategy shown is the locked one, unlock lets the regrets play again, `current`,
`set_strategy`, a range mapped through a board compared bucket by bucket, saving and loading).
Against HRC (`McHarness` with a lock on a postflop node; where HRC's display throws the harness
records `strategy_error` and reads the locked store by its regrets): heads-up with postflop
betting and the `classes` abstraction, range and `current` locks on flop and river decisions:
every strategy, visit count and end equity identical, the EV sums to 1e-8; with HRC's
1024/256/256 abstractions and `current` locks the same. `compare_hrcz.py` on that hand: HRC's
file and the port's identical node for node (lock records included), and each loaded by HRC and
by the port and sampled further identically. A file the port saved with board-mapped locks on
the default abstraction (from the CLI and from the GUI) loads in HRC's loader and samples on
identically; HRC's display fails on each locked postflop decision with
`java.lang.UnsupportedOperationException`.

**Check-or-raise nodes.** Where a player may check or raise (a limped pot, equal blinds), HRC's
trees also offer a fold. Which kind is the tree's "check node" policy (`CheckNodeExtra`),
`--check-nodes` here: `check_down` (the fold ends the hand: everybody left checks to the
river), `fold_tree` (play goes on normally below the fold, which is offered only once and with
simplified postflop bet sizes), `fold` (a plain fold everywhere), `plain` (none). `auto`, the
default, is what HRC's hand setup picks: `check_down`, or `fold_tree` in bounty games. All four
are ported for both engines and verified.

**Postflop calculations.** HRC can take a decision of a solved hand, a board, and solve the rest
of the hand from that street on with the ranges that reach it, in more detail than a whole-hand
calculation allows. The port does the same from scratch (HRC `kq`, `mn` mode 1, `mg`, `lw`, `lq`):

    theta nash --stacks 3000,3000 --blinds 100,50,0 --engine mc --postflop basic \
        --board As9c7h --start 'R250, C' --range 'TT+, AKs, 87s' --range 'AdQd, 99, 77, KQs:0.5'

- `--board` has three, four or five cards; the calculation starts on that street.
- The hand is described as for any calculation (stacks before the hand, blinds, equity model);
  `--start` lists the actions before the board's street, each by the player to act (`F`, `X`, `C`,
  `R` with the total raised to). The pot and what is left behind follow from them, as in HRC,
  where the actions are those of the node the calculation was opened on. For a 6 bb pot with
  97 bb behind, give 100 bb stacks and `--start 'R3, C'`.
- `--range` once per seat in action order, as combos with weights (`AsKs, AhKh:0.5`), hand
  classes, or both. Players who folded get one too: HRC draws a hand for them as well, so their
  cards are missing from the deck. `''` stands for any two cards.
- `--abstraction` takes the kinds made for the board and the ranges, one for all streets or three:
  `perfect`, `strict`, `balanced`, `relaxed`, and `ir` (the precomputed 16384 buckets, for turn and
  river of a calculation from the flop; needs the abstraction files). The default is the one
  HRC's wizard preselects: `strict,balanced,ir` from the flop, `strict,balanced` from the turn,
  `strict` on the river.
- Every iteration draws each player's hand from its range (rejecting deals that share a card),
  keeps the given board cards and deals the rest. Nodes keep their regrets in HRC's stores 31
  (`mD`) and, on a street with a precomputed abstraction, 27 (`mB`); both have an average
  strategy per bucket, which is what is reported.
- Where a player may check or bet, HRC's trees offer the check-down fold on the streets whose
  buckets are numbered per player (all kinds but `ir`), and so does the port; the fold is never
  played.
- Decisions on the board's street are shown per hand: the range that reaches the decision and,
  for each action, how often each hand takes it. Later streets depend on cards not yet dealt and
  are shown as overall frequencies; `--runout '2c 5d'` shows them for those cards.

JSON: `"subtree": {"board": "As9c7h", "start": "R250, C", "ranges": ["..", ".."], "runout": "2c"}`.

Checked with `re/harness/compare_subtree.py`: HRC's own classes build the settings, abstractions,
tree and stores of such a calculation and run its sampling loop on one thread from a fixed
generator state (`SubtreeHarness.java`), and the port ends with the same strategy in every
bucket of every node. That holds for calculations from the flop, turn and river, two and three
players, every abstraction kind, chip EV and ICM, all three sampling modes, random ranges, and
with locked actions and resets. HRC draws hands with Commons RNG's guide-table sampler, which
`mc/ranges.rs` reproduces; one draw in 2^53 it returns the hand `2d2c` whatever the range, HRC
then fails; the port's sampler gives the first hand with a weight instead ("HRC bugs fixed").

**Frequency locks.** HRC's command of that name gives a decision target frequencies: over all
hands the player is to bet, say, 30% of the time, and the solver finds which hands. Such a node
(`mz`, store type 63) stops matching regrets: it plays the action with the highest mean value so
far plus an "edge" per action, and the edge of an action with a target moves up while the action
is played less often than wanted. `--frequency-lock 'DECISION|TARGETS[|EDGES]'` (`"frequency_locks"`)
sets one, with one number per action and -1 for no target; an action without a target can be
given a fixed edge. Ported with HRC's conversions (a preflop node keeps its strategy's shape
through single precision, as in HRC; locking an action to a range removes the frequency lock and
the other way round) and identical to HRC on preflop nodes and in postflop calculations,
including turn and river nodes on a precomputed abstraction (store type 27, which becomes 63
like the others; `subtree_hu_flop_ir_frequency_lock.json`).

On the enumerated engine (push/fold; theta's own, HRC has none there) the same argument and step nodelock the actions with a target to those shares of
the hands that get there. The hands are chosen by the rule of `postflop_lock`'s frequencies (`theta-study/src/preflop_lock.rs`): the range gives up as
little EV as it can. The actions without a target stay free, -1 everywhere takes the nodelocks away, and there is no edge. Another action's nodelock
stays while that leaves one free; else the answer's `warnings` say that it went. The EVs have to say which hands to choose first: nobody may gain more
than 1 % of the pot by playing better, over the whole hand and from that decision on. With `lock_after` 0 (the default) the call solves until then; fewer iterations
before it, or a step on a hand solved less, are refused.

**Postflop calculation from a solved hand.** HRC's "Create Postflop Calculation": pick a decision
after the flop of a solved hand and a board, and the wizard sets up the calculation by itself.
`theta subtree-from` (operation `subtree_from`) does that for a saved hand:

    theta nash --stacks 2000,2000 --blinds 100,50,0 --engine mc --tree simple \
        --tree-settings '{"preflop_sizes":["2.5bb","all-in"],"allowed_flats_per_raise":[1,1]}' --postflop basic --save hand.hrcz
    theta subtree-from hand.hrcz --node 'R250, C150, X' --board Ks9c7h --postflop basic --save flop.hrcz

- `--node` is the decision (its path, or its position among the decisions) and `--board` the board
  on that decision's street: three, four or five cards. The file may itself be a postflop
  calculation, whose board the new one must continue.
- The actions before the decision's street become the start of the new calculation; it covers
  the whole street, as in HRC, not only what follows the decision.
- Each player gets the range with which it reaches the decision on that board (`lq`): its range at
  the start, times the saved strategy of each of its actions on the way, read through the
  calculation's card abstraction after the flop. Players who folded keep the range they folded.
  Hands that share a card with the board are left out (HRC does so unevenly,
  "HRC bugs fixed").
- `--round N` is HRC's "Round Range Weights" (1 to 5 decimals, default 2): weights are written
  with that many decimals as Java formats them, and hands that round to nothing are dropped.
- As in HRC, a decision that a player never reaches with the rounded range is refused.
- The rest (`--postflop`, `--tree-script`, `--abstraction`, `--iterations`, ..) is as for `nash`;
  the result also lists the `ranges` and `start` actions used.

Checked with `re/harness/compare_branch.py` (`"reach"`): HRC's own `ReachRanges` and
`RangeFormatter` on the same saved hand give the same text for every player, hand for hand, from
flop, turn and river decisions of whole hands (limped and raised pots, the stand-in and HRC's
precomputed abstractions, three-handed with ICM, 1 to 5 decimals) and of postflop calculations.

**Sampling below a decision.** HRC's "Selected Subtree" scope (`mn` started on an inner node):
`--solve-branch 'DECISION|DEALS'` (`"solve_branch"`) samples only deals that reach one decision
and updates the tree from there down. Every player's hand is drawn from the range with which it
gets there. While all players who act below hold every hand with the same weight, a deal is one
walk as for the whole tree; otherwise HRC goes player by player: the player gets any two cards,
the others are drawn from their ranges, only that player's decisions learn, weighted by how
likely the player is to arrive with those cards (in the port every decision of the player
on the sampled line learns from every deal; see "HRC bugs fixed"). As in HRC this is for decisions of a whole-hand
calculation whose parent is a preflop decision, and the hand's sampled EVs stay those of the last
run over the whole tree.

How many rounds an answer needs, measured against GTO Wizard (`results/gtow_multiway_2026-12-29/`): 3-way rivers have their EVs after about 300
rounds and their action frequencies after 1,000 (`target_exploitability` 0.01); lines rarer than 0.01 % settle on no particular strategy. A spot the Monte
Carlo hardly ever deals wants deals aimed at it: a big blind behind four all-ins went from 48 % calls (nearly all hands unseen) to 0.1 % after 100,000
deals of `solve_branch`.

**Adding or replacing an action.** HRC's "Add or Replace Action" (`js`, `jt`):
`--add-branch 'DECISION|ACTION[|DEALS]'` (`"add_branch"`) gives a decision the action `F`, `X`,
`C` or `R450` (a raise is moved into the legal range) with a newly built tree below it, by the
calculation's own rules or by others (`--branch-tree`, `--branch-tree-settings`,
`--branch-postflop`, `--branch-postflop-settings`; in JSON `tree` and `postflop` inside
`add_branch`). An action the decision already has is replaced with everything below it. In HRC
the decision itself starts from nothing again (its number of actions may have changed, and its
locks are dropped); in the port only the new or rebuilt action
starts from zero ("HRC bugs fixed"). The new nodes are empty, and all other nodes keep what
they learned. HRC fails on a decision with a frequency lock;
here its lock is set again with the targets of the actions still there ("HRC bugs fixed").
HRC refuses an action that ends the hand, and so does the port. Works in postflop calculations
too.

**Convergence.** While sampling HRC shows "CI: 4.20", its convergence indicator (`mq`): how much
the strategies moved during the latest stretch of sampling, scaled so that most calculations
should end between 1 and 10. It compares the strategies of the watched decisions (the preflop
ones; in a postflop calculation those of its first street) with their state at the last
estimate: half the summed absolute difference per decision, averaged with the square root of
each decision's new updates as weight, per hundred million updates, square root. From the third
estimate on the value is blended with the previous one (5% more each time, up to 75%).
`--target-ci X` (`"target_ci"`) is HRC's "Until CI value is reached": sampling stops when the
indicator is below X, or after `--iterations` deals. HRC takes an estimate every 15 seconds;
`--ci-interval N` takes one every N deals instead, which makes a single-thread run repeatable.
The result has `ci`. With `--solve-branch` the target applies to that sampling too.

All three are checked against HRC's own `McRunner`, `CreateBranchJob` steps and `mq`
(`re/harness/compare_branch.py`): with one thread and the same generator state, identical
strategies at every node, the same number of deals until a target is reached, and the indicator
to 13 digits (HRC adds it up over a hash map, in no fixed order). That includes a new action
on a decision with locked actions (the locks go, as in HRC) and the indicator while one or two
of the watched decisions have a frequency lock.

**Until the hand has settled.** A hand before the flop that is given no number of deals (`nash` without `iterations`, `load` with
`"until_settled": true`, `theta load --until-settled`) is dealt until all three hold (`theta_preflop::mc::settled`, decided 2027-01-01):

1. enough hands are dealt (`MIN_DEALS`);
2. all seats together can gain little by playing otherwise (`SETTLED_GAIN_BB`, and `SETTLED_GAIN_PLAYED_ON_BB` for a hand with play after the flop). The gain is
   measured on new deals and lies between two bounds; the upper one, with a margin of three of its standard errors, must be small enough, since the lower one reads too small (up to a third without play
   after the flop, five times with it). Once the other two parts hold, and while the limit lies between the bounds, more and more new deals are taken, for each
   player up to 3 % of the hands dealt; a seat that is known well enough is not measured again. **With play after the flop this is
   only what can be won by playing otherwise before the flop**: the play after it stays as it is, and the rule says nothing of how good that is;
3. no decision the hand comes to at least 1 % of the time still moved (`SETTLED_MOVE_POINTS`) the last time the number of hands doubled: how often the whole
   range takes an action, the largest change. One that did still passes when the move is worth little there (`SETTLED_MOVE_WORTH_BB`): what its earlier play
   loses against the newer one by the newer EVs, a hand on average. A hand whose earlier play was the better one counts as 0, so gains make up for no loss.
   Where that EV is not known, the decision does not pass. (Weak offsuit hands of the BB against an open and a call stay between fold and call for a very long time, and it costs next to nothing.)

The numbers are in [`nash`, `iterations`](../operations.md), written there from the program.

It looks when enough hands are dealt and at every doubling (a hand out of its file also where its own hands have doubled), and **only there can a hand be settled**: between two looks nobody knows
how far the play moves over a whole doubling. An answer in between (69 million hands) is `settled: false` and says how far the play moved when the hands last doubled, and when that was.
A decision the hand comes to less than 1 % of the time has no say: it may still move in a settled hand, though above 0.1 % nothing marks it as rare. Its own `quality.moved` says how far it did. What is missing is in `quality.settled.missing`, by which part the play stands still in `quality.settled.still` (`frequencies` or `worth`); the text says both, and the progress what is missing
("At the look at 35 million: all seats together can still gain 0.02 to 0.06bb; LJ after U7 open to 2.3bb moved 2.7 points, worth 0.03bb there"). The time left is an estimate: a gain falls
about as the hands grow, a movement about as their square root. With play after
the flop the gain falls slowly (four times the hands halve it), which is why it has a limit of its own. There is no limit of hands or time; Stop, a cancelled job or a number of deals end it. On the command line Ctrl-C does: once, and what is solved so far
is shown and saved; twice, and the program ends at once. Under
prizes a big blind is what its chips are worth at the payouts' average. What a nodelock costs is no gain left to win. A hand that has settled is dealt
nothing more. A given number is dealt exactly and measured the same way (also below `MIN_DEALS`, once the play stands still), so a solve that stopped at 70 million on one thread has the answer of one asked for 70 million.
Counted (enumerated) solves, Fast mode, calculations that begin after the flop and the rounds that find the ranges for exact flop values keep their numbers.

**The same solve can stop one doubling earlier or later.** Several threads share what they learn and never deal alike, so a hand near a limit at a look passes it one time and not the next:
8 players with one seed stopped once at 560 million hands and once at 1,120 million. Both are answers of the same rule. With `threads: 1` and a seed the solve repeats exactly.

**How good is a settled chart?** Solve the hand again with as many hands from another seed, and see how far the two charts lie apart (how often a range takes an action, at
decisions the hand comes to at least 1 % of the time):

| Hand | Hands dealt | On average | At worst |
|---|---|---|---|
| 8 players 20bb, one bet size after the flop | 1,120 million | 0.3 points | 1.6 points |
| 6 players 30bb, checked down after the flop | 280 million | 0.4 | 2.5 |

One pair of solves each. It says how far chance moves a chart, not how far the chart is from the right play. Other tables, the decisions that differ most and the times:
`results/preflop_stop_2027-01-01`.

**Time left and progress.** While it samples towards a target HRC's job shows a status line, a
progress bar and, once it can, when it expects to arrive:

    CI: 4.20 [1.234mio h/s, 56.7 m] ETA: 12min

`mc::progress::TimeLeft` is that bookkeeping (`mq` with its samples `mr`, and the progress
listener of `bM`), to the last bit:

- Every estimate of the indicator is kept with its time and the deals so far. The list holds at
  least three; beyond that, estimates from the first quarter of the run go, and in a long run
  those more than two hours old.
- The speed is the deals since the last estimate over the time since the indicator was last
  looked at (before there are two estimates the status line shows deals over the whole run).
- The indicator `c` is taken to fall like `deals^(-1/1.7)`. The share of the way from an earlier
  estimate `c0` to the target `t` that is done is `1 - (t^-1.7 - c^-1.7) / (t^-1.7 - c0^-1.7)`:
  0 while `c` is above `c0`, 1 at the target.
- The progress bar is that share since the first estimate of the run, in parts of 100000, and
  never goes back.
- The time left takes the oldest estimate still in the list as `c0`: with `d` deals between it
  and the latest and the share `f` done, `d / f - d` deals remain, at the current speed. There is
  none before the list has three estimates, nor while the indicator is above that oldest one.
  It is written `ETA: <1min`, `ETA: 12min` (below 100 minutes) or `ETA: 2.5h`.

`McSolver::sample_until` is the port's loop around the sampling (HRC's progress monitors and
thread pools are not ported). Between chunks of deals (`ci_interval`, or 25,000) it looks at a
cancel flag and reports a `Progress`: deals, total, elapsed time, deals per second, the
indicator, the progress bar, the time left in milliseconds and as HRC's text, and HRC's status
line. Through the API: `theta_api::control::call_with(operation, arguments, Control { cancel,
progress })` runs an operation with an `Arc<AtomicBool>` that stops it and a function that
receives each progress as JSON (`phase`, `deals`, `total`, `elapsed_ms`, `deals_per_second`,
`fraction`, `ci`, `target_ci`, `time_left_ms`, `eta`, `status`, `done`, `cancelled`; `until_settled` where it is);
`control::start`, `status`, `cancel` and `forget` do the same for a job on a thread of its own,
which is what the HTTP server's `/api/jobs` offers. A stopped run returns everything as usual
for the deals it has sampled, with `"cancelled": true`. A run with a number of deals reports deals
and speed but no time left: HRC shows none there either. `theta nash --progress` prints the
reports.

Checked with `re/harness/compare_eta.py`: HRC's own `mq.a(long)` and the listener compiled out
of `bM` are called step by step (`EtaHarness.java`: between two calls a small tree is sampled
for real, and time is made to pass by moving back every time HRC has stored, since its clock
cannot be set), and the port is given the same times, deals and estimates of the indicator.
In 300 runs of 60 steps with gaps from a millisecond to hours, indicators that rise and
that reach the target, and looks that are not due, 17,361 of 18,000 steps give the same samples,
speed, progress bar, time of arrival and status line, bit for bit and character for character,
and none differs; the other 639 steps cannot be compared because HRC's clock ticked while it
ran (it reads the clock several times per step).

**Tree size.** The tree page of HRC's hand setup shows "Total Nodes" and "Total Tree Size"
while the rules are edited, with the decisions and bytes per street and the "Equity Caches"
(the end nodes) in a tooltip. The size is a formula, not a measurement (`mp`): per decision a
fixed part that grows with the number of actions and of players who have acted, plus its store
(8 bytes per value it keeps: by store type, actions and buckets), per end node a table of one
equity per player for each of the `3^(players left - 1)` showdown results; all in bytes of a
JVM. HRC walks the description of the tree for it and creates no node, so the number is there
before anything is allocated.

    theta nash --stacks 2000,2000 --blinds 100,50,0 --engine mc --tree simple --postflop basic --estimate-only

`--estimate-only` (`"estimate_only": true`) does that walk (`McSolver::tree_size`) and returns
`memory`: `decisions` and `bytes` in total and per street, the end nodes, and the sizes as HRC
writes them (`0.12GB`, `3.4GB`). It also works for postflop calculations (`--board ..`), where
the stores and bucket counts are those of the chosen abstractions. The walk fails where the
build would (a size setting that cannot be read, an abstraction without buckets for a player
who has a decision) and gives up above `--estimate-limit` nodes (`estimate_limit`, default a
hundred million; 0 for no limit). Every result of the Monte
Carlo engine has `memory` too, computed from the nodes as they are, as HRC's "Duplicate Hand"
does before it copies a hand (a decision with a frequency lock counts with its larger store).

**What this program needs.** HRC's figure describes HRC's Java process, not this program, and
it leaves out the lookup tables. Next to it, `memory` therefore has this program's own figures,
and they are what the command line and the GUI lead with:

| Field of `memory` | Whose | What |
|---|---|---|
| `decisions`, `bytes`, `size`, `streets.<street>.{decisions, bytes, size}`, `ends.{nodes, bytes, size}` | HRC's | the estimate above, unchanged and equal to HRC's to the byte |
| `own.{bytes, size}`, `own.streets.<street>.{bytes, size}`, `own.ends.{bytes, size}` | this program's | bytes it holds for the tree: the nodes, the actions of their edges and paths, the children, the stores, the locks, the frequency-lock targets and the end nodes' equity tables |
| `own.measured` | | `true` in a result (counted on the built tree, `McSolver::own_size`), `false` from `estimate_only` (predicted on the walk, `McSolver::tree_sizes`) |
| `own.path_bytes` | | of `own.bytes`, the part that is the nodes' stored paths |
| `tables.{bytes, size}`, `tables.parts[].{name, bytes, size}` | this program's | the lookup tables the run works with, by the size of the loaded structures: the hand evaluator, the hand combinations, the abstraction of each street and the canonical boards behind the precomputed ones, and with Future Game Simulation the two-way and three-way equity tables and FGS's range tables |
| `total.{bytes, size}` | this program's | `own` plus `tables` |
| `allocated_bytes` | this program's | results only; the same number as `own.bytes` |

The prediction is exact, not an approximation: the tree builder gives every vector of a node
exactly the length of its content, so the bytes follow from the shape of the tree alone, and
the walk that makes HRC's estimate adds them up from the same quantities (actions on the edge
and on the path, choices, buckets, store type, players left). `locks` and `frequency_locks`
given with the call are counted as the run will apply them (a frequency lock gives the node the
larger store of type 63 with its targets and edges, a locked action one frequency per bucket).
In 115 trees (the 16 fixtures and 99 random ones of `compare_memory.py`'s kinds: push or fold,
simple and advanced rules with and without postflop betting, the stand-in and the precomputed
abstractions, scripts, postflop calculations with every abstraction kind, with locked actions
and frequency locks, 2 to 6 players, 12.8 KB to 2.6 GB) the predicted bytes were the measured ones
on every street and in total. `own.bytes` lies between 0.92 and 1.09 times HRC's estimate: below
it for small preflop trees (HRC counts 360 bytes of objects per decision), above it for trees
with many end nodes (each node stores its whole path at 16 bytes per action: 0.8% of all the
bytes of those trees, up to 22% of a small one). The sizes under
`own`, `tables` and `total` are written in binary units (`1.84 MB`); HRC's keep HRC's form.

The tables are the fixed part of a run: 0.5 MB for a hand without betting after the flop; 388 MB
with HRC's default abstractions (flop 4.4 MB, turn 41.6 MB, river 340 MB, canonical boards
1.2 MB; a table has a 16-bit bucket for each of 1326 hands on every canonical board, so the
other bucket counts take the same), less than that for the abstractions a postflop calculation
builds for its board and ranges; 170 MB more with Future Game
Simulation (3wh 81 MB, FGS's range tables 88 MB). They are loaded once per process and shared
by its runs, and freed again when no calculation holds them (the abstractions) or kept (the
rest). What the figures do not contain: the program itself (about 5 MB), the allocator's
rounding, and what loading needs for a moment (a process that loads the default abstractions
peaks near 440 MB, one that builds the FGS tables near 280 MB).

Checked with `re/harness/compare_memory.py` against HRC's `mp`, run by `ml.a(mp, ..)` over the
tree's description as the tree page does and over the nodes of the built tree as "Duplicate
Hand" does: in 180 random cases (`--fuzz 60` with seeds 2001 to
2003) both programs count the same decisions and the same bytes on every street and for the end
nodes, to the byte. Those are 101 whole hands built by the preflop and postflop rules (2 to 6
players, the stand-in and precomputed abstractions of 64 to 16384 buckets, limits on the players
per pot, every check-node policy), 32 trees of scripts and 47 postflop calculations (flop, turn
and river, every abstraction kind, store types 27 and 31), from 2 to 55,647 decisions and from
14,808 bytes to 4.4 billion; 38 of them with frequency locks set after the tree was built (type 63). For the
153 trees small enough to build, the estimate over the built nodes is compared as well; the
other 27 only by the walk. `--files` does the same for the four saved hands among the fixtures,
loaded by HRC's own loader. `crates/theta-api/tests/progress.rs` keeps some of HRC's numbers.

## Save files (`.hrcz`)

(theta's own format, `.theta`, is described in "theta's save format".)

`theta nash --engine mc ... --save hand.hrcz` writes HRC's "complete save" of a Monte Carlo hand,
and `theta load hand.hrcz` opens one: it shows the strategies and, with `--iterations N`, samples
more deals (`--save` writes the result). `--raw` prints the file's contents as they are.
`crates/theta-hrc` does the work (HRC's side; the save model and theta's own `.theta` are `crates/theta-save`).

The file is a zip of five uncompressed entries (`bS`, `pZ`, `pY`, `qa`):

| Entry | Content |
|---|---|
| `settings.json` | `handdata` (stacks, `blinds` as `[bb, sb, ante]`, ante and straddle type, bounties), `eqmodel`, `treeconfig`, `engine` (`type`, `maxactive`, and for postflop play `configuration.abstractions`: bucket count and id per street). On its own this object is HRC's "hand config" `.json` export. |
| `state.json` | `eqpre` and `eqpost`: each player's equity before the hand and as sampled by the last run |
| `gametree.dat` | Node count, then per node: id, parent id, type (1 decision, 2 end), number of actions on the edge from the parent; for a decision the number of children, the street and the player; the actions (8 bytes each: kind, then street, all-in flag and player, then the amount); for a decision the ids of its children |
| `nodedata.dat` | Node count, then per node a 32-byte header (id, payload length, 0, data type, bucket count or rows, number of locked actions, 8 zero bytes) and the payload. A decision's payload is its regret store as floats, preceded by any locked frequencies: the update count, then for type 23 per bucket regrets, weight and strategy sums; 25 node-level strategy sums, then per-bucket regrets; 27 node-level strategy sums, then per bucket regrets and strategy sums; 31 node-level strategy sums, then per bucket regrets, weight and strategy sums; 63 (a frequency lock) the targets, lowest and highest action value seen, the edges and the previous type as an integer, then as 31. An end node's (type 1024) is its equity table: one row per showdown result, one value per seat |
| `idx.dat` | For every node id the offset and length of its record in the two files above, so HRC can show a node without reading everything |

Everything is little-endian. The solver's doubles are stored as floats, including the equities
at the end nodes, so a loaded hand is close to the saved one but not the same; HRC goes on from
the rounded values and so does the port. HRC loads the tree from the file and not from the
settings, so `McSolver::from_tree` exists to build a solver from an explicit tree.

Checked in both directions (`re/harness/compare_hrcz.py`): HRC and the port solve the same hand
with the same random numbers and save it, and the two files hold the same tree and the same
numbers at every node; then each file is loaded by HRC's own code and by the port and solved
further, again with the same random numbers, and the results are identical. This holds for
preflop and postflop trees, with the stand-in and with HRC's abstractions, for chip EV, ICM,
MTT ICM, bounties and straddles. `re/harness/fixtures/mc_hu_simple_tree.hrcz` is a file written
by HRC that `cargo test` reads.

A postflop calculation is saved the same way. Its settings have the hand it was taken from and
a `subtree` entry (street, board, the actions before, and for each player whether it is still to
act and its range), and each abstraction entry names its kind and carries the bucket counts HRC
found (`effective`, per player). On loading, the abstractions are rebuilt from board and ranges
and the counts are checked, as in HRC. (The port's own key `pieRiverSuits` in `subtree` says
which of two rules the "relaxed" river was built with; see "HRC bugs fixed".)
`re/harness/compare_subtree.py --hrcz` checks these files
in both directions like the others, also with locked actions and frequency locks;
`re/harness/fixtures/subtree_hu_river.hrcz` is one written by HRC.

**Viewer saves (`.hrcv`).** HRC's smaller save for looking at a hand (`bR`): the same container
with most of it left out. With F the street of the first decision, the tree has the nodes whose
parent decision is on street F or F + 1, so the first decisions of street F + 2 are still listed
but their children are not (ids of -1), and only the decisions of street F have a record in
`nodedata.dat`; later decisions and all ends of the hand have none (`idx.dat` gives them length
0). `--save-viewer FILE` (`"save_viewer"`) writes one and `theta load FILE` shows one: the
strategies of the first street and the lines one street further, with locked actions as HRC's
viewer shows them. `detail` and `display` add what HRC's viewer shows of a decision that has a
record, which is what it shows of that decision in a calculation, because the viewer's nodes
(`SavedDecisionNode`) answer from the `McDecisionNode` read from the record: before the flop
reach, EVs, combos and range texts per hand class, on the board of a postflop calculation the
hands with weight, strategy and EVs, and the lock markers, in the display unit, which is made
from the equities the file has (`eqpre`). Two things are not as in a calculation, in HRC and
here: after the flop only the viewer's first decision shows its locks
(`SavedDecisionNode.m1547_a`), and no decision has a `frequency_lock` (HRC's tree prints one for
a `McDecisionNode` only). `export` writes the HTML and CSV files of the viewer's range view
(`ViewerActionRange`, `bV`, which has the lines of `McActionRange`), and for a decision after
the flop the port's own export per combo. A decision without a record has none of this.
Such a file cannot be sampled further or changed (`iterations`, `steps`, `save` are refused; HRC's
viewer is read-only): the tree is cut off and no end has its
equities. It can be the source of a postflop calculation (`subtree_from`) at the first decision
of the next street, whose ranges need the first street's strategies only, and `bunching` reads
it; HRC offers both in its viewer (`PostflopSetupWizard`, `BunchingPanel` on the viewer's nodes).
For a later decision a range would need a strategy the file does not have: HRC ends in a
`NullPointerException` there and the port returns an error. Checked with
`re/harness/compare_viewer.py`: HRC's `ReachRanges` on the nodes of its viewer (`qf`), its
Bunching panel, and the views and range exports of its `ViewerHandEditorInput` against the port
on the same viewer saves, see "Ground truth harness".

`theta load FILE --node ID` reads one node through `idx.dat` without loading the rest, as HRC's
viewer does for either kind of file (`qf`; `theta_hrc::viewer::Viewer`). Files of older HRC
versions have `index.dat` instead: 16 bytes per node, the two offsets without the lengths
(`LegacyIndexedSaveReader`, `qj`). The viewer reads that layout too, taking the lengths from the
records. `re/harness/legacy_index.py IN OUT --check` rewrites a file into it and compares: for
three complete files HRC's reader shows every decision as through `idx.dat` (26 decisions, all
with their strategies), and the port every node (71).

Checked with `compare_branch.py` (`"saveViewer"`): for the same seeded run HRC's viewer save and
the port's hold the same nodes and numbers (preflop-only trees, postflop trees with the stand-in
and with HRC's abstractions, locked actions), every node read through the index equals the
node read from the whole file, HRC's own viewer class (`qf`) reads the port's file exactly as
it reads HRC's, and the strategies `theta load` shows are those HRC's viewer has.
`re/harness/fixtures/mc_hu_postflop_viewer.hrcv` is one written by HRC.

## theta's save format (`.theta`)

theta's own file for a solved hand (`theta_save::native`), with the same content as a `.hrcz` and
designed for postflop and multiway too. Every operation that reads a save opens it (the first
bytes tell it from a zip); writing picks it for a path ending in `.theta` or without an extension.
`theta convert` (operation `convert`) converts either way.

    header (64 bytes): the same for every kind of `.theta` file (saves.md, "The container")
    summary: one JSON text in plain letters
    chunks: zstd frames
    directory: one zstd frame: meta length u32 | meta (JSON) | tree | chunk table | node index

- **meta**: `format`, `version`, `precision` (`f32` or `strategy16`), node and chunk counts, the
  writer, and the `.hrcz`'s `settings.json` (hand, equity model, tree settings, engine,
  abstractions, postflop subtree) and `state.json` (equities before and after): the file
  describes itself.
- **tree**: per node its parent, type, street, player, the actions on the edge (8 bytes each, as in
  `.hrcz`) and its children. Small (2-4 % of the file), read whole on opening.
- **chunk table** (offset, stored and raw length per chunk) and **node index** (chunk, offset and
  length per node): a node is one chunk read and decompressed, so a viewer opens a big hand
  without reading the rest (`Viewer`, `load --node`, lazy views).
- **chunks**: consecutive nodes' records up to about 1 MB raw, as byte planes of 32-bit words,
  zstd (level 3 by default; `convert --level`), compressed and decompressed in parallel. A
  decision's record (`f32`) is its kind, bucket count, locked actions with their frequencies and
  the regret store as `.hrcz` has it (floats); an end node's is its equity rows. `strategy16`
  stores instead each bucket's average strategy (and the node-level one where HRC keeps one) in
  16 bits, zeros for a bucket that was never updated, and how often the decision was: reading it gives a regret store that plays those strategies with zero regrets, so it
  views like the original but sampling more starts afresh, and it cannot become a `.hrcz`.

`.hrcz -> .theta -> .hrcz` gives back the identical file (`crates/theta-hrc/tests/native.rs`).
A 6-max 20bb Monte Carlo hand (Octopi's tree, 42,585 nodes; `results/format_2026-12-14.md`):

| | `.hrcz` | `.theta` f32 | `.theta` strategy16 |
|---|---|---|---|
| size | 75.2 MB | 18.4 MB (level 3), 17.1 MB (19) | 7.0 MB |
| read / write (format only) | 28 / 39 ms | 28-36 / 75-79 ms | |
| one node (`load --node`) | 5 MB RSS | 19 MB RSS | 18 MB RSS |

The 8-max 20bb hand after 100M deals (149,929 nodes): 280.7 MB `.hrcz`, 119.4 MB `.theta`, 39.1 MB strategy16.

**Postflop games** (`theta_postflop::save`, flags 1): the caller's settings (the `postflop_solve`
arguments, iterations, results, locked lines) in the meta, then every decision of the built tree
in depth-first order with its path: regrets and strategy sums (or the 16-bit packed storage of a
compressed game, or `strategy16`), the whole-node lock flag and any strategy lock. An isomorphic
tree is stored as built (only the representative cards); loading builds the game from the
settings with the same isomorphism, checks every decision's shape and installs the numbers, so
`postflop_load` gives back exactly the solved spot. A 2-way turn
or flop saved with t^2 averages, before t^4 became the default there (2026-12-24), goes on with t^2 when it is solved on, and
`run.cfr_variant` says so (`dcfr`). The code for `.cfr` files is parked ([cfr-parked.md](cfr-parked.md)); its settings file names the weight since 2026-12-25, one
without it is solved again with the default.
The format did not change with the arena layout below (the version stays 1): a decision's record is
its row, written from and installed into the tree's arenas, so files from before load as they were.
Since 2026-12-23 an exact save of a predictive variant (`pcfr+` and its family) also holds what the variant keeps between
iterations (the predictions, and the adaptive step's sums), at the end of each decision's record: solving on after a load gives the
bits of a solve that was never saved. An older program ignores them; an older file loads and solves on as before.

## Postflop storage layout and the Pio boundary

theta's postflop engine (`theta_postflop`) has its own memory layout (stream W31, 2026-12-15,
`results/layout_2026-12-15/README.md`; theta is a separate product that should not look
like HRC or Pio; it only has to stay compatible with them).

- **One arena per tree.** All regrets live in one allocation and all strategy sums in another (with
  16-bit storage: one `i16` and one `u16` allocation), sized from the exact count of the tree
  before it is built. Each decision owns a row of `actions x hands` of the acting player,
  action-major. Rows are handed out in depth-first pre-order: a decision, then its subtree, so the
  subtree a rayon task walks is one contiguous stretch of each arena, and a decision's regret row
  and sum row sit at the same offset of the two. The allocator's per-vector rounding (+9.9 % of the
  storage on macOS for K72r) and per-node allocation are gone; peak memory of the K72r benchmark
  4.73 GB instead of 5.43 GB, same speed, the same bits.
- **16-bit rows** (`tree::build_16bit`, `"storage": "16bit"`): `i16` regrets and `u16` strategy sums with one scale
  per row (its largest magnitude). Since 2026-12-20 the sums are rounded stochastically by default (the regrets to
  the nearest step; `THETA_STOCHASTIC_ROUNDING`: `strategy` default, `0` off, `1` both), from a hash of the row's
  scale, first and last value and the entry's index (`dither_seed`, `dither`): reproducible on every run and thread
  count. Rounded to nearest, the sums stalled at 0.3-0.65 % of the pot (results/sr16_default_2026-12-20).
- **Rows as slices.** A row (`arena::Row`) is a slice handle into its arena that keeps the arena
  alive; every reader sees `&[f32]`, so the solve loop, best response, EVs, saves, locks and the
  CFR variants use it unchanged. Operations that replace storage (16-bit on and off, expanding an
  isomorphic tree, installing a save, low-memory mode) refill or rebuild whole arenas in the same
  order. Since 2026-12-18 (`results/arena_storage_2026-12-18/README.md`) a row is 16 bytes: the
  block it keeps alive, its offset in the block and its length, both 32-bit (24 before: a pointer,
  a `usize` length and the block); its address is the block's base plus the offset. A block holds
  at most 2^32 entries (`arena::MAX_BLOCK`), so an arena larger than that (the 8-bit river rows of
  a GTO Wizard-exact flop: 4.7 G words) takes further blocks, each the rest of the exact count up
  to that size; a row never crosses a block. The GPU wraps an arena without a copy when it is one
  block, and copies otherwise (as before for a short count).
- **Node metadata in an arena too** (stream W33, `results/memory2_2026-12-15/README.md`). The
  nodes themselves, their child lists, action lists and a chance node's cards are in one more
  allocation per tree (`arena::NodeArena`, mapped from the OS like the row arenas), sized from the
  builder's exact count (`TreeCount::meta_bytes`) and filled in depth-first order: a decision's
  body, its actions, its children's slots, then each child's subtree, so a subtree is one
  contiguous stretch here too. **Shared action lists** (2026-12-18): a decision's actions are an
  `arena::SharedSeq` (an `Arc<[Action]>`: immutable, any number of handles, safe code), one per
  distinct menu in the whole tree, made at the menu's first decision and held by every decision
  with that menu; they live on the heap, outside the node arena (a few kilobytes per tree), so
  the count no longer has them. A GTO Wizard flop tree's 13 M actions took 210 MB. Lists (`Seq`)
  are 16 bytes like rows (the chunk, a 32-bit byte offset, a 32-bit length; a chunk holds at most
  4 GB, `arena::MAX_CHUNK`), and so is a `SharedSeq`; a decision's body is 136 bytes instead of
  168 and a chance node's 64 instead of 88; K72r's metadata 172.1 MB -> 133.0 MB. A node's board is inline (five cards and a length), and a
  decision's Pio-compatibility state (combo lock, incentives, the v4 walks' rows) is one pointer,
  `ActionNode::pio`, empty for theta's own solves. Decisions carry an id, `ActionNode::id`, their
  depth-first number (a key for state kept beside the tree). The node types keep their shape
  (`Node::Action(a)`, `a.children`, `a.actions` deref to the same values and slices: `NodeBox`
  owns like a `Box`, `Seq` like a `Vec`), so every reader works unchanged. K72r: 1.58 M nodes'
  metadata 241.5 MB in 2.2 M allocations -> 172.1 MB in one; the tree builds in about half the
  time.
- **GPU.** On unified memory (Apple silicon) the Metal path wraps the two arenas as its regret and
  strategy-sum buffers without copying (the arena blocks are page-aligned and whole pages); a tree
  whose rows are not in one block each falls back to copies, with the same results.
- **Memory back to the OS.** An arena is mapped from the OS (`mmap` on Unix, the system heap on
  Windows) and unmapped when its tree is dropped, so a run of solves (a flop report, many sims)
  never holds a finished tree's memory: allocators keep freed large blocks, and the next tree's
  arena, of another size, could not reuse them (a 13-flop report peaked at 1.49 GB with mimalloc
  and 2.8 GB with macOS's malloc before this, vs 1.21 GB with the old per-node vectors). The same
  on x86_64 and aarch64, Linux, Windows and macOS; no dependence on any allocator's behaviour.
- **The Pio boundary.** PioSOLVER compatibility is the crate theta-pio (UPI commands, `.cfr` read and
  write, the Pio walks ported from hiros; refactor phase 3, 2026-12-16). It reads and writes each
  decision through the same row: a row's action-major shape is Pio's per-node layout, so the boundary
  needs no materialised copy, and UPI replies are byte-identical (`crates/theta-pio/tests/golden.rs`
  runs fixed scripts with solve, show_node, show_strategy, print_all_strats, calc_ev, calc_eq,
  locks, show_regrets and `.cfr` dump / load under all five algorithms). The engine's node types hold
  no Pio fields: theta-pio keeps Pio's per-decision state (combo-lock bytes, the v4 walks' rows) beside
  the tree in `PioGame`, keyed by `ActionNode::id` and stamped with `Game::tree_stamp`, and sets the
  engine's own frozen hands / incentives when a UPI command sets Pio's. HRC's `.hrcz` likewise
  converts at its edge (`theta_hrc`).

## Card abstractions

`theta_preflop::abstraction` maps a player's hole cards on a board to a bucket index, per street,
as HRC's Monte Carlo engine needs it after the flop (HRC `oi`..`oC`, `og`, `lo`). The
precomputed ones are what `McSolver` uses for a whole hand; the board-specific ones are for
postflop calculations (see "Monte Carlo engine").

- Preflop: the 169 hand classes.
- Precomputed ("Johanson13"): 64 to 16384 buckets for the flop, turn and river, for any
  board. This is what a calculation from preflop on uses.
- For a postflop calculation on a given board with given ranges (a "subtree"): "strict",
  "balanced", "relaxed" and "perfect" on each street, numbered per player over the hands of
  its range, and the 16384-bucket precomputed turn and river ("IR 16k") cut down to the flop.

`abstraction::build` takes the part of a calculation's settings that HRC reads
(`engine.configuration.abstractions` and `subtree`, as an `AbstractionConfig`) and returns an
`AbstractionSet`: bucket counts per street and player, the bucket of each player for a deal,
and the bucket of all 1326 combos on a board. `src/abstraction/config.rs` documents the JSON.

The precomputed tables are 27 Brotli-compressed files (61 MB) in HRC's plugin
`net.holdemresources.postflopabstractions.holdem_*.jar`. theta keeps them in
`crates/theta-preflop/data/abstractions/` both as shipped (`.dat.br`) and in its own format
(`.tdat`, 68 MB, built into the program; "theta data files"). From `$THETA_DATA_DIR/abstractions/`
or that directory, a `.tdat` is read in preference to a `.dat.br` of the same id; a `.dat.br` is
read as shipped and its SHA-256 checked on loading, as in HRC. Decompressed they would take
3 GB. A river table takes 0.36 s to load from a `.tdat` (1.2-1.5 s from HRC's file) and 357 MB
of memory.
To extract them:

    unzip -j "/Applications/HoldemResources Calculator.app/Contents/Eclipse/plugins/net.holdemresources.postflopabstractions.holdem_"*.jar \
      'abstractions/*.dat.br' -d crates/theta-preflop/data/abstractions/

Checked against HRC: `re/harness/compare_abstraction.py` builds random configurations (every
precomputed size, every subtree kind on random boards with random ranges), runs them through
HRC's classes (`run_abstraction.sh`, `AbstractionHarness.java`) and through the port
(`crates/theta-preflop/examples/abstraction_dump.rs`), and compares bucket counts, the buckets of
random deals and whole per-combo tables; all are equal. `--save` regenerates the sample in
`re/harness/fixtures/abstraction/` that `cargo test` replays
(`crates/theta-preflop/tests/abstraction_fixtures.rs`; the cases that need the data files are
skipped without them).

## Tree scripts

HRC builds every tree from rules written in JavaScript: its own four scripts behind the
configurations above, or a script the user loads. `crates/theta-script` runs such a script, with
HRC's script API (`qq`, `qp`, `qt`, `qr`) on top of the port's betting code.

    theta nash --stacks 1500,1200,900 --blinds 100,50,0 --engine mc --tree-script my_tree.js
    theta call nash '{"stacks":[1500,1200],"big_blind":100,"small_blind":50, "ante": 0,
      "tree":{"type":"script","source":"function getSizingsPreflop(ctx) { .. }","settings":{"OPEN":2.5}}}'

One script supplies the preflop and the postflop rules, as in HRC, so `--postflop` / `"postflop"`
is not given with it; the enumerated engine stops at the flop and calls the preflop functions
only. Settings are appended to the script text as `NAME = <json>;` lines, as HRC does, so they
replace the script's `var NAME = ..` defaults.

A script defines these functions; each gets a decision context:

| Function | Returns |
|---|---|
| `getSizingsPreflop(ctx)` | raise sizes before the flop: an array of amounts or one amount; `[]` for none |
| `canFlatCallPreflop(ctx)` | whether a call that is not all-in and leaves others to act is offered |
| `getSizingsPostflop(ctx)` | bet and raise sizes after the flop |
| `canFlatCallPostflop(ctx)` | optional; true if missing |
| `hasNextStreetBetting(ctx)` | asked when a street's betting is over: false means the hand is checked down |

Amounts are integers in hundredths of a chip and mean the total bet raised to. In a hand counted finer (a big blind of 1: USAGE.md, Conventions) a script still sees hundredths of your chips, then not always whole (12.5), and may return such sizes. The tree builder
moves each size into the legal range (minimum raise to all-in), sorts them and drops duplicates.
Seats are numbered in action order, the big blind last. Globals: `FOLD`, `CHECK`, `CALL`, `RAISE`
(compare with `==`), `PREFLOP`, `FLOP`, `TURN`, `RIVER` (0 to 3).

| `ctx.` (`IDecisionContext`) | |
|---|---|
| `getSizeBigBlind()`, `getSizeSmallBlind()`, `getSizeAnte()` | the blinds |
| `getStreet()`, `getNumberOfPlayers()`, `getActivePlayer()` | street 0 to 3; seat to act (-1 in `hasNextStreetBetting`) |
| `getBetCount()`, `getFlatCallCount()` | bets and raises on this street (preflop the blinds count as one); calls since the last raise |
| `getPlayerIndexSmallBlind()`, `..BigBlind()`, `..Button()` | seats; the small blind is -1 if it is dead |
| `isPlayerInBlinds(seat)`, `isPlayerInPosition(a, b)` | `a` acts after `b` after the flop |
| `sizingMinimum()`, `sizingAllIn()` | the legal range (all-in is capped by what an opponent can call) |
| `sizingBigBlinds(x)`, `sizingPot(fraction)` | that many big blinds; a raise by that fraction of the pot after calling |
| `sizingGeometric(bets)`, `sizingGeometricHint(fraction)` | the size that gets the stacks in with that many equal pot-fraction bets; the such size nearest to a pot fraction |
| `sizingsPreflop(text)`, `sizingsPostflop(text)` | arrays from sizing notation: `"2.5bb + 1bb, 3x, 90%, all-in"`; `"66%, 75g, 2e, 2.5x, 3bb, ai"` |
| `getStackPotRatio()` | effective stack behind over the pot, both after calling |
| `isDonkBet()`, `isClosingAction()` | betting into the last raiser who has yet to act; nobody acts after a call |
| `getLastRaiseAction()` | an action, or null |
| `getActionSequence()`, `getActionSequence(street)`, `getActionSequenceFull()` | arrays of actions: this street, a street, the hand |
| `getPotState()` | the pot state |

| `IPotState` | | `IPlayerAction` | |
|---|---|---|---|
| `getChipsActive(seat)` | bet on this street | `getPlayer()` | seat |
| `getChipsRemaining(seat)` | stack left; after an all-in the part nobody can call | `getStreet()` | 0 to 3 |
| `getChipsDead(seat)` | in the pot from antes, earlier streets, or before folding | `getAmount()` | chips added by a call; total bet of a raise |
| `getChipsTotalPot()` | everything in the middle, without what nobody can call of an all-in | `getActionType()` | `FOLD`, `CHECK`, `CALL` or `RAISE` |
| `hasPlayerFolded(seat)`, `isPlayerAllIn(seat)` | | | |
| `countPlayersFolded()`, `countPlayersLive()`, `countPlayersAllIn()`, `getStreet()` | live: neither folded nor all-in | | |

**An all-in** has the amount that can be called, in `sizingAllIn()`, `getAmount()` and the tree: with 1,100 against 900 it is 900. The player is all-in
(`isPlayerAllIn`), though he keeps 200. HRC gives the whole stack (`hrc-differences.md`, "All-ins for more than anybody can call").

**Sandbox.** The engine is QuickJS (the `rquickjs` crate; C compiled with the crate, about 1 MB
in the binary, ES2023). A script has the language's own library and the globals above, and
nothing else: no file, network, process, timer or module access exists in its context (QuickJS's
`std` and `os` modules are not compiled in and there is no module loader). `print` and
`console.log` write a line to standard error. One call into a script may take 10 seconds and the
context 256 MB; beyond that the script is stopped with an error. A script error (syntax,
missing function, exception, a result that is not a whole number or a boolean) is returned as
the operation's error and names the function: `tree script: getSizingsPreflop: ..`.

**Checked against HRC.** `re/harness/run_script.sh` builds a tree from any script with HRC's own
GraalJS bridge and tree builder and prints every decision; `compare_script.py` compares that with
the port, and `gen_script_fixtures.py` records HRC's side for `cargo test`
(`crates/theta-script/tests`). Identical trees for HRC's four scripts under random hands and
settings and for three test scripts that cover the API; equal values for every API method, with
ordinary and odd arguments, at each decision of sample trees; and for 89 broken or unusual
scripts the same verdict (a tree, or an error). The same four scripts run through this engine
also build exactly the trees of the native ports in `tree.rs`, or fail where those fail on a
size setting that is null (`compare_script.py --native`: 5,300 random cases, no difference).
HRC's rules for arguments and results are kept: a method wants its exact number of arguments, an
integer parameter refuses 1.5 and "1", a size must be a number without a fraction.

Differences: lists reach the script as ordinary arrays (in HRC they are Java arrays, whose
`push` fails); `Math.pow`, `Math.exp` and `Math.log` give Java's results, the `**` operator and
the other `Math` functions the platform's, which can differ from HRC's in the last bit; HRC's
`load` and `Graal` globals do not exist; HRC has no time or memory limit.

## Cash games with bet caps

Not in HRC; nothing changes unless one of these settings is given. Live card rooms cap
what a player may bet: in Washington state no single bet or raise may be over $300, a betting
round has a bet and at most three raises (WAC 230-15-135: "no more than four wagers in any
betting round"), and chips go in whole steps. The port can build such trees, for either
engine and for any tree rules (HRC's simple and general configurations or a tree script); the
caps are applied after the rules have chosen their sizes (`crates/theta-preflop/src/tree/caps.rs`).

| setting (`tree`; `postflop` with `postflop_`) | meaning |
|---|---|
| `max_bet` | the largest bet, and the largest raise *over* the street's largest bet, in chips: with $300, bet 300, raise to 600, re-raise to 900. This is what "max bet $300" means in Washington rooms. |
| `max_bet_total` | the most one player may put in on one street, in chips (a raise *to* at most this; preflop the posted blind counts). With `max_bet` too, the tighter one applies. |
| `max_raises_per_street` | raises allowed after the opening bet; then only calls and folds. Preflop the blinds (and a straddle) are the opening bet, so 3 allows the open, the 3-bet and the 4-bet. Every raise counts, an all-in for less than a full raise too. |
| `bet_increment` | every bet and raise total is a multiple of this many chips: the nearest one (halves up), but at least the smallest legal raise rounded up and at most the cap rounded down. |
| `min_bet` | the smallest bet, and the smallest raise over the largest bet, in chips, where that is more than the usual minimum (the largest blind or straddle, a full raise). |

A size above the cap becomes the cap and sizes that end up equal are kept once; all-in is
offered only where the player's whole stack is within the cap (it is then the exact stack,
not rounded to a step). Where no raise is left, calling is always offered (the `allowed_flats`
settings no longer apply), so a capped 4-bet can be called and the hand goes on to the flop.
A script tree takes the postflop settings (`postflop_max_bet`, ..) in `tree` itself.

    theta nash --cash wa-1-3 --stacks 300,300,300,300,300,300 --tree simple \
        --tree-settings '{"preflop_sizes":["3bb","3x","2.5x","all-in"],"allowed_flats_per_raise":[0,1,1,0,0]}' \
        --engine mc --postflop basic
    theta nash --cash wa-3-5-10 --cash-straddle --stacks 1500,1500,1500,1500 --tree general --engine mc --postflop basic
    theta nash --stacks 500,500 --blinds 2,1,0 --tree general --max-bet 100 --max-raises 3 --bet-increment 1
    theta call nash '{"stacks":[300,300],"big_blind":3,"small_blind":1, "ante": 0,"engine":"monte_carlo",
                    "tree":{"type":"simple","max_bet":300,"max_raises_per_street":3,"bet_increment":1},
                    "postflop":{"type":"basic","postflop_max_bet":300,"postflop_max_raises_per_street":3}}'

`--max-bet`, `--max-bet-total`, `--max-raises`, `--bet-increment` and `--min-bet` set a value
for every street; `--tree-settings` and `--postflop-settings` set one street kind and win over
them. A push-or-fold tree has no caps (give `--tree simple|general` or a script).

**Presets.** `--cash GAME` fills in the blinds, the straddle, the caps, the steps and the
rake; anything given on the command line wins (`--blinds`, `--straddle`, `--rake`, `--icm`,
the cap flags and settings). `--cash-straddle` turns on the game's optional straddle.

| `--cash` | blinds | steps | `--cash-straddle` | caps | rake |
|---|---|---|---|---|---|
| `wa-1-3` | $1-$3 | $1, at least $3 | $6 (the engine's single straddle) | $300 max bet, bet + 3 raises, every street | 10% up to $5, no flop no drop |
| `wa-3-5-10` | $3-$5 and a third blind of $10 | $5, at least $10 | $20 (the engine's double straddle) | $300 max bet, bet + 3 raises, every street | 10% up to $6, no flop no drop |

$3-$5-$10 is played with three blinds. The engine's single straddle is exactly that: the first
seat posts two big blinds ($10) before the cards are dealt, and the largest blind sets the
smallest bet and raise ($10, also after the flop) and is what `x` sizings multiply before the
first raise. `bb` in a sizing still counts in $5 there, so give opens as `3x` ($30) rather
than `6bb`. The optional $20 straddle is the engine's double straddle (the next seat posts four
big blinds). The engine's straddles have these fixed sizes, so other straddle sizes cannot be
modelled. The rake of the presets is a typical Washington one, not any room's: check yours.
The $300 is the single-wager limit of the house-banked rooms (WAC 230-15-140 in its 2021
text; later texts allow more).

**Adding a game in a fork.** The presets are one table, `PRESETS` in
`crates/theta-api/src/cash.rs`: copy an entry, give it a name (what `--cash` takes) and the
amounts in chips (`small_blind`, `big_blind`, `straddle` and `with_straddle` as the `straddle`
argument spells them, `max_bet`, `max_raises_per_street`, `bet_increment`, `min_bet`, and the
rake: `fraction`, `cap`, `kind` = `no_flop_no_drop`, `gg_network` or `full`). The test
`presets_are_valid` builds a tree for every entry. Caps that differ before and after the flop
are not a preset field: give them with `--tree-settings`/`--postflop-settings`.

**Rake.** The chip-EV rake fits these games as it is: a share of each pot, capped per hand
(the cap in chips, so `--rake 0.1,5` is 10% up to $5); "no flop no drop" (`--rake-type nfnd`)
takes nothing from a hand that ends before the flop and rakes one that saw a flop like a
showdown, also when it ends in a fold. The rake is rounded to the cent, not to whole dollars
as most rooms take it, and a jackpot drop is not modelled (add it to the rake if you want it
counted). A bet nobody called is not raked ("HRC bugs fixed").

**Saved hands.** A hand's settings (`.hrcz`, `.hrcv`, `hand_config`) keep the caps with the
other settings of the betting setup pages, in upper case (`MAX_BET`, `MAX_RAISES_PER_STREET`,
`BET_INCREMENT`, `MIN_BET`, `POSTFLOP_MAX_BET`, ..), and `hand_config` reads them back. HRC
hands every setting to its configuration script as `NAME = value;`
(`ScriptConfigBase.a(JsonObject)`, `ScriptSources.a(JsonObject)`), where names its scripts do
not use change nothing: HRC opens such a file, without the caps. A tree built by a script, or
push-or-fold, keeps no settings and so no caps. Caps belong to the hand: `add_branch` refuses
them (the branch is built with the hand's).

**Size and speed.** A 6-max $1-$3 hand at 100 big blinds (`--cash wa-1-3`, simple preflop
with opens to 3bb, 3-bets 3x, 4-bets 2.5x, one flat per open and per 3-bet; basic postflop at
its defaults; the default abstraction) has 128,824 decisions (1,162 preflop, 21,778 flop, 42,164
turn, 63,720 river) and 149,368 end nodes, a 1.0 GB tree, 2.4 GB of memory in all. On 11 cores
it built and sampled a million deals in 9 seconds, ten million in 19 seconds and 300 million in
7 minutes (convergence indicator 32 then, estimated every 5 million deals). The same tree without
caps has 14,417 decisions: the raise limit makes it larger, not smaller, because a capped 4-bet
may be called and played after the flop, where without the limit only fold or a 5-bet all-in
was offered (the flats setting allows no call of a 4-bet).

**Limits.** Every raise counts towards the limit, including an all-in for less than a full
raise (most rooms do not count those). The opening bet after the flop may be any size from
`min_bet`; there is no separate limit on a bet's size relative to the pot. Caps apply to the
whole hand; HRC's own tree settings (`postflop_max_bets_per_street`, which allows only all-in
after that many bets) still work alongside them.

## Postflop trees: raise sizes by raise level

theta's postflop trees (`theta_postflop::tree`, the `postflop_solve` operation, `theta postflop solve`, UPI's
`set_bet_sizes`; `theta_postflop::multiway::tree`, `postflop_solve_multiway`) take per player and street a bet list, a donk list and raise sizes **by raise level** (2026-12-17).
Level 1 is the first raise of the street (facing its opening bet), level 2 the re-raise, level 3 the raise after
that, ...; the deepest level given repeats for every level below it in the tree. One list (the only form before) is
every level.

| Where | Form | Example |
|---|---|---|
| `bets` (API, `--bets`, `--raise`, the app's Raise % pot fields) | levels split by `\|`, or an array of lists | `"raise": "33,55 \| a"`, `[[33, 55], ["a"]]` |
| UPI `set_bet_sizes` (theta's extension; Pio's UPI has none) | `raise` = level 1, `raise2` ... `raise16` | `set_bet_sizes oop,turn,raise2,a` |
| engine `StreetSizes` | `raise` (level 1) + `reraise: Vec<Vec<f64>>` (levels 2, 3, ...; empty = `raise` everywhere) | `raise_sizes(level)`, `set_raise_level(level, sizes)` |

- Sizes are % of the pot after calling, at every level, as a plain raise list. The level of a decision facing a bet is
  the number of bets and raises made on the street so far (the same count `cap` limits).
- An empty level (`"60 | | 25"`, `set_bet_sizes ip,river,raise2,`) has no sized raise; the all-in is still offered
  where the street's `allin` is on. `"a"` in any level turns that street's all-in on for bets and every level, as a
  plain list does.
- UPI: a level set without the ones above it (`raise3` before `raise2`) gives the skipped levels the sizes they had
  at that moment; set the levels in order. The API always sends them in order.
- **Unchanged trees.** A plain list, or the same list at every level, builds exactly the tree of before (tests
  `tree::raise_level_tests`, golden `postflop_raise_levels`); every existing golden and benchmark answer is unchanged
  (`results/raise_levels_2026-12-17/`).
- Pio has no per-level setting: a Pio tree with other re-raise sizes is a list of `add_line` lines, which theta-upi
  reads as Pio does. The `.cfr` theta writes stores the tree itself, so a per-level tree saves and loads like any
  other.
- **Any number of players.** One type holds the sizes (`street_sizes::StreetSizes`), one function says what of them a decision offers
  (`betting_rules::Turn::plays`) and one reader takes them from a call (theta-study `spots/bets.rs`), so the same text is the same game with two players and with
  more (`theta-api/tests/one_bet_menu.rs`). A donk bet is one into the last aggressor of the street before, who still has to act on this one; the last to act has none, and sizes for one under that player's name are refused.
- `allin_commit` (`TreeConfig::allin_commit`, per street; API number or `{"flop", "turn", "river"}`): a bet or raise
  that puts in at least that share of the actor's chips behind becomes all-in, kept once, last. GTO Wizard's
  all-in threshold (its trees' `allin_threshold` 65): on the six library turns of `fixtures/gtow/` every size GTOW kept
  puts in at most 63.6 % of the stack behind and every one it dropped at least 65.5 %; its river menus keep a 90 %
  re-raise, so the comparison leaves the river at 0. Off (0) builds the tree of before; it is applied after the caps,
  and not where `max_bet` / `max_bet_total` keep the all-in out of the menu (until 2026-12-26 nowhere under such a cap). `allin_threshold`, 2-way and 3-way, likewise: a size that leaves little behind
  stays that size where the cap allows no all-in (it became the cap). Since 2026-12-30 the threshold looks at the size that is really played, after the smallest raise
  and the caps: a raise lifted to 200 of 230 is all-in at 0.1. Where the smallest raise is more than the stack, a raise of the menu is all-in for less, as the TDA
  rules allow (2-way there was none). `max_bet` and `max_bet_total` are rounded down to a whole `chip_unit` for a size (42 in steps of 5: 40), not for an all-in
  (42 behind are all-in under a limit of 42); one below a unit is refused. `min_bet` is rounded up to one (5 in steps of 2: 6), whatever `bet_increment` is. A file solved with the sizes of before is refused when it is opened.
  Before the flop the all-in threshold of the simple and general trees does the same.
- **A raise goes up by at least the last bet or raise of the street**, as in no-limit hold'em, for any number of players, whether the blinds are named or not and with every
  algorithm. Only an all-in may be less. A size below it is played as the smallest legal raise. PioSolver's own trees have smaller raises (100 into 100, raise to 130), which
  poker does not allow: Theta's tree of the same sizes raises to 200 there, so its numbers and PioSolver's are of two games.
- **The smallest bet after the flop is one big blind** (with two players and with more, in reports, packs, Play and the training data). A size of the menu below it is lifted to it, several become one bet; the
  answer says it (`tree.smallest_bet`, with 3+ players `smallest_bet`) and the file keeps it (`tree.caps.min_bet`). It goes by `big_blind` or the cash game's blinds;
  a cash game with a larger smallest bet keeps that. `caps.min_bet`: a larger one, or `"none"`; less than the big blind is refused.
  There is no smallest bet where the call names no big blind (Theta cannot know what a chip is worth: name it), with PioSolver's algorithms and commands,
  and with `caps: {"min_bet": "none"}`. The flops that a preflop solve
  with `realization` values follow the same rule by the hand's big blind (`postflop.caps.min_bet`, a larger one or `"none"`; the file keeps it in `flop_values.min_bet`): it
  counts in pots under about 3bb, where 33 % is less than a big blind (results/realize_min_bet_2026-12-30). A file solved before opens and goes on with the tree it has,
  and is solved again so with `resolve`; its settings solved as a new spot play by the rule, and the answer says in `warnings` that sizes were lifted to it, where they
  were (looked for on each street as it starts with nobody having bet before). A file that says `"none"` gives the word back. A `max_bet` or `max_bet_total` below the big
  blind is refused: nobody could bet.
- GTO Wizard builds its trees with the same smallest raise: that, with raises by level
  and `allin_commit` 0.65 on the turn, rebuilds GTO Wizard's library turn trees exactly (`results/raise_levels_2026-12-17/`).

## Postflop trees: menus by runout and line

GTO Wizard's library trees choose one bet size per player for each runout and line, and raise sizes per runout too
(`fixtures/gtow/k72_exact/menus_turn.json`: on Ks7d2c4h after turn X-X the BB leads b20 on 16 rivers, b75 on 25, b100
on the three sevens; the BTN bets b51 or b100). `TreeConfig::runout` (`tree::RunoutSizes`, API `runout_bets`) holds
rules: a street (turn or river), the runout cards dealt after the tree's board (each one a card or any), the line
(the node path's action tokens since the root, cards left out; any line when absent) and each player's `StreetSizes`
for that street (absent: `sizes`). The first matching rule wins (`RunoutIndex`: rules naming the line and every card
in a hash map, the rest scanned in order, the lower index winning); no rule: `sizes`.

- **Lines.** `State::line` is an FNV-1a hash of the path tokens so far (`c`, `b<chips since the root>`, the tokens
  `tree::child_id` writes) and `State::street_line` the hash when the street began; rules hash their tokens the same
  way. Without rules nothing is hashed (`line_after` returns the old value) and every menu is `sizes`, so the tree is
  the tree of before.
- **Suit isomorphism.** A card is built as the mirror of its representative only when `mirror_ok` holds: at a river
  deal, the line's river menus of both cards are equal; at a turn deal, for every line a rule names (and one no rule
  names) the turn menus of both cards and the river menus of every river below them under the suit swap. Otherwise the
  card is built itself (`tests/runout_menus.rs`: on Qs8s3s a turn rule for 9c only keeps 9c apart, and the reduced tree
  solves like the full one).
- **Shared rivers.** The compact storage shares a river deal's subtrees only when every card has the same shape; with
  rules, each river card's subtree is built on its own (`Builder::share_on` is off).
- **Counting.** With rules, `Builder::count` counts every card's subtree (no "one card times the cards") and the
  compact storage's kept river entries and words decision by decision on its own board, so `Game::estimate`, the
  arenas and the metadata stay exact (`tree::runout_tests`, the build's `meta_bytes` assertion).
- **Safety layer.** `tests/runout_menus.rs`: rules that give every runout and line the fixed menus solve bit for bit
  like no rules (turn and flop roots, every regret and strategy sum); a rule changes exactly its runout and line; the
  count matches the built tree with and without isomorphism; rules naming a street the board already has, or more cards
  than the street deals, are refused.

## Hand views and node commands

What HRC's hand editor shows of a decision besides the strategy, and what its context menu does
to one, for both engines (`crates/theta-api/src/nash/detail.rs`, `session.rs`, `plots.rs`; `theta_study::plots`, `theta_study::rangeev`;
`theta_preflop::nash::view`, `theta_preflop::mc::prune`).

**`detail`** (`nash`, `load`; a list, default empty, so results stay the size they were):

- `evs`: per action `ev`, the EV of the action for each hand minus that of the decision's first
  action (the range view's "EVs, compared to folding", `EvRangeGrid.m932_a`), and `ev_vs_best`, minus
  the best other action (`m937_b`); `null` where there is none (a hand never dealt at a Monte
  Carlo decision). Enumerated engine: `NashDecisionNode.m1554_d`; Monte Carlo: the node's sampled
  values (`Decision::action_values`), for preflop decisions and for the decisions of a postflop
  calculation on the board shown.
- `reach`: the decision's `reach`, the weight each hand arrives with after the player's own
  earlier actions (`TreeNode.m1709_f`; 0 is HRC's grey cell), and per action `combos` (hand
  combinations in the range, as the tooltip of HRC's frequency bar counts them), `range_reached`
  and `frequency_reached` (range and share of all hands counting reach) and `range_text` (the
  Range column of HRC's tree: `ClassRange.toString`, the hands played more than half the time).
- `locks`: per action `locked`; on a decision with a frequency lock `frequency_lock` with
  `targets` (null: none), `actual` and `edge`, the three numbers of HRC's "[Freq. Target: ..,
  Freq. Actual: .., Edge: ..]" (the edge negated and in the display unit, as HRC prints it).

Arrays are per hand class in the order of `strategy`. At a decision of a postflop calculation
shown on a board they are per hand of the decision's `hands` list (the hands with a bucket there),
each action also has `played`, and `reached: false` is HRC's "Line not reached".

**`display`** (`nash`, `load`): `table_equity` (HRC's default: big blinds for chip EV, percent
of the players' equity before the hand for tournaments), `regular_prizes` (HRC's other "Equity
Display" preference) or `base` (chips or $). `start_equity`, `ev`, `exploitability`, the EVs of
`detail` and the edges of frequency locks are then in that unit, and the result has `unit`
(`kind`, `symbol`, `title`, `factor`, `diff`, `columns` with HRC's column titles, and `base`, the
next unit of HRC's tooltips) and `stack_info` (per seat `chips`, `blinds`, `adj_blinds`,
`m_factor`: the tooltip of the stack column). For a loaded hand the table equity is that of the
file's `eqpre`, as in HRC.

**`icm_units`** (`nash`, `load`; every model with a payout ladder): what writes the answer's EVs as chip-scaled tournament equity (CSTE), by the
definition `postflop_node` uses: `chips_in_play` (this table's and the other tables'), `prizes_left` (places 1 to the players left, without
bounties) and `cste_bb_per_ev`: an EV of the answer, in its unit, times this is big blinds. The EVs of a bounty tournament hold the bounties. None
for a satellite with a target stack.

**`steps`** (`nash`, `load`): what is done to a hand after its first run, in order. The
operations keep no hand between calls, so a session is replayed; the enumerated engine and a
seeded Monte Carlo run on one thread repeat exactly.

| Step | HRC | |
|---|---|---|
| `{"iterate": {"iterations", "reset", "algorithm", "seed"}}` | Run Nash Calculation again | enumerated: `reset` false goes on from where the algorithm is (HRC's unchecked "Reset"), true takes large steps again; another `algorithm` is a new one. Monte Carlo: `reset` `"sums"` (Reset Strategies) or `"all"` (Reset Regret), then deals over the whole tree |
| `{"lock": {"node", "action", "range", "of"}}` | range editor, Paste Strategy, Paste Range | sets the action's strategy and locks it; `of: "range"` divides each weight by the hand's reach first (`PasteHandler`); Monte Carlo: `"current"` locks it as it is |
| `{"unlock": {"node", "action"}}` | Lock/Unlock Range | |
| `{"set_strategy": {"node", "ranges", "lock"}}` | | one range per action (null: leave), each set and locked in turn; `lock: false` releases them again |
| `{"best_response": {"node", "action"}}` | Best Response (Alt+B) | the hands whose EV is not below the first action's (`RangeWithEv.m2241_a(0)`), locked |
| `{"frequency_lock": {..}}` | Frequency Lock | on the enumerated engine theta's own: shares of the hands that get there, nodelocked |
| `{"reset": "sums"\|"all"}` | the two resets | Monte Carlo |
| `{"prune": {"node", "action"}}` | Prune Action | Monte Carlo: the action and everything below it go. A decision left with one action disappears (the other action's node takes its place, at the root it becomes the root); otherwise the decision goes on with nothing learned, as in HRC |
| `{"prune_children": {"node", "action"}}` | Prune Children | Monte Carlo, preflop: what follows the action is replaced by the end of the hand that the first action of every decision below leads to, and the action is locked as it is played |

`load` also takes `reset` (`sums`, `all`: before any sampling, on every decision), and
`solve_branch` of both takes `reset` (from the decision down, as HRC's dialog does for a run on
the selected subtree). `solve_branch` on a line some player hardly ever takes (none of his hands
gets there more than 0.5% of the time) returns `warnings: [{"code": "rarely_reached",
"players", "message"}]` where HRC asks whether to go on; if a player's reach over all hands is
below 0.0001 it is refused with HRC's "never reached" text. Ranges that never fit together, such as three
players on only AA, are refused too, by `line_stats` and `hand_histories` as well: 2 million trial deals with random
numbers of their own come first, and the error names the fewest players whose ranges collide (HRC, and Theta until
2026-12-30, looks for a deal without end). Ranges that fit seldom (fewer than one draw in 100) are dealt looking ahead: up to
five players with the tightest ranges get each hand as often as the others can still be dealt beside it. The deals come in
the same shares as drawing until no two players share a card, only sooner (`theta-preflop/src/mc/lookahead.rs`; proof and times:
`results/rare_dealing_2026-12-31`). So three players on AA with a trace of other hands are dealt, and the answer rests on
those traces. The deals of such ranges are not the ones HRC draws. With six or more very
tight ranges a run can still be slow; it can be stopped at any time.

**`filter_by_edge`** (`ev`, `edge`, `factor`): the range editor's "Filter by Edge" on the `ev` of
an action: the hands whose EV is at least the edge (`RangeWithEv.m2241_a`), as `notation`,
`hands`, `strategy`, and the dialog's `slider` (`min`, `step`, `steps`, `start`). **`ev_graph`**
(`ev`, `reach`, `factor`): the Quick Graph: `points` in order of EV, each with `hand`, `class`,
`x` (share of all hands so far), `y` (its EV) and `cumulative`, with HRC's axis ranges.
`factor` is `unit.factor` when the EVs came with `display`.

**`plots`** (`nash`, enumerated engine): HRC's node plots as data. They are computed last, on the
solved tree itself as in HRC, and returned as `plots`: per plot `type`, `node`, `action` and
`series`, each with `points` as `[x, y]` pairs.

- `{"type": "hot_cold", "node", "action"}`: "Hot/Cold Equity Distribution"
  (`HandClassDistributionView`) of the spot after the action, which needs two or more players
  in the pot. One series per player (`player`, `seat`, `range`, the share of hands he is there
  with): the hands of his range from the best down, x the share of the range so far, y the
  preflop all-in equity of the hand against the ranges of the first two other players.
- `{"type": "range_vs_players", "node", "action"}`: "Range vs Player Equities" (`PlayerEquitiesPlot`). One
  series of 170 points per player: the hands that get to the action are added in order of their
  EV, x is their share so far and y the player's equity with only those hands taking the action,
  relative to the decision as it is played, in the display unit. It reads how one player's hand
  moves another's EV (`Solver::hand_evs_of`, HRC's `m2310_a` with two different players).
- `{"type": "range_vs_hands", "node", "action", "equity_node", "equity_action", "hands"}`:
  "Range vs Hand Equities" (`HandEquitiesPlot`). The action's range is rebuilt from nothing, the hands with
  the highest EV first (`order`), by setting the decision's strategy hand by hand
  (`Solver::set_class_strategy`, HRC's `m2329_b`); after each hand, x is the share of all hands
  the action is taken with and y the EV of each of `hands` (up to 20) at the other action
  against that decision's first. The strategy is put back afterwards, hand by hand as HRC does,
  so the tree ends a few last bits away from where it was.

- `{"type": "range_vs_best_response", "node", "action", "response_node", "response_action"}`:
  "Range vs Best Response" (`BestResponsePlot`). The range is rebuilt as for `range_vs_hands`; the responding
  decision may be the range's own, one above it or one below it, and its locks are lifted while
  the plot is made. Five series of 169 points, x the share of all hands the action is taken
  with: the EV of the range's player and of the responding player with the response as it is
  played, the same two with the best response (`best_response: true`; `Solver::response_evs`,
  HRC's `m2311_a`), each relative to the hand as solved and in the display unit, and with
  `axis: "range"` the share of hands in the best response range (the hands of the responding
  action whose EV is not below the first action's).

Checked with `re/harness/compare_session.py` (`SessionHarness.java`: sessions of the enumerated
engine by HRC's `NashCalculation`, the node's own accessors and the lines of `PasteHandler`,
`BestResponseCommand`, `NodeRangeGridBase`, `FilterByEdgeDialog` and `QuickGraphView`) and `compare_mc_session.py`
(`McSessionHarness.java`, called by `McHarness` for `"steps"` and `"detail"`: the Monte Carlo
steps on HRC's nodes and stores, and the lines of the jobs `PruneActionJob` and `PruneChildrenJob` behind the two
prune commands); `PlotHarness.java` repeats the lines that fill the series of the four plots,
whose classes are editor inputs and do not load without the workbench.

- 40 random hands of the enumerated engine (`compare_session.py --fuzz 40 1`) with up to six
  random steps each (re-runs with and without reset, change of algorithm, locks of both kinds,
  unlock, best response, whole strategies): 39 with EV, exploitability, every strategy, reach,
  per-hand EV in both modes, lock flags, combos and range texts identical, 1 refused by both
  (Best Response on a first action); 1,125 filtered ranges with their slider and 375 graphs
  identical; of the plots asked for, 132 identical (23 hot/cold, 42 player equities, 39 hand
  equities, 28 best response) and 102 refused by both (a spot with one player, a first action,
  a best response at a decision that is neither above nor below the range's).
- The same sessions done as live sessions of the server (`compare_session.py --live --fuzz 30 5`:
  the hand is created with its first run on `theta-website`, every step is one request on the
  solver the server keeps, the result is read after each step and at the end, with the plots
  asked twice): 116 live sessions with 467 steps, each equal to `nash` with the same steps value
  for value (a refused step or plot refused with the same message), and compared with HRC as
  above: 29 hands with everything identical, 1 refused by both, 102 plots identical and 72
  refused by both. `run_all.sh` runs `--live --fuzz 20 1` as `session-live`.
- 100 random Monte Carlo sessions (`compare_mc_session.py --fuzz 40 7` and `--fuzz 60 11`; 29
  prunes, 32 times Prune Children, resets, locks, frequency locks, best responses, deals before
  and after): 96 with trees, visit counts, every strategy, end equities, reach, EVs and lock
  displays identical, 4 refused by both; the sampled EV sums agree to 1e-6 (see "Known bugs and
  differences"). The same after HRC saved a hand and both loaded it with each reset and steps
  (`--load`), and with a reset before a run on a selected subtree. A tree the port pruned and
  saved is read by HRC as the port reads it.
- The same Monte Carlo sessions on live sessions of the server against HRC through its file
  (`compare_mc_session.py --live --fuzz 30 11`: 30 hands, 80 steps one run each, 1 refused by both, prunes, Prune Children, frequency locks, best responses, locks, iterations with resets): every step's tree, visits,
  strategies, end equities, start equity, reach, EVs, lock and frequency-lock displays
  identical, and the session at the end as `load` reads HRC's last file. `run_all.sh` runs
  `--live --fuzz 12 7` as `mc-session-live`.

## Continuation values (`equity.model` `continuation`)

theta only (experiment E1, `results/experiments_2026-12-14.md`), after "ICM Out!" (Li & Huang, arXiv 2608.09586).
`theta_preflop::continuation` values a stack vector by what the players win when the rest of the tournament is
played out, solved, instead of the Malmuth-Harville formula:

- **Model:** the last `players` (2-4) play push/fold hands at the current blinds and ante for ever, until one is
  left; positions rotate as in `equity::next_hand`. A state is the stacks in next-hand seat order; its value is the
  equilibrium value of its hand whose ends pay the busted players their prizes plus the value of the next state.
- **Solve:** value iteration from ICM, each state's hand solved by `nash::Solver` (Fictitious Play, warm-started:
  `Solver::revalue` puts the new end values in, `Solver::reheat` lets it move again), then policy evaluation with
  the strategies fixed until the values move by less than the tolerance (modified policy iteration; 10-12 outer
  sweeps). Fewer players first; one player left takes the first prize. Tolerances 1e-4 of the prize pool for the
  values, 2.5e-4 for each hand's exploitability.
- **Grid:** states are the stack vectors in multiples of `total / steps` (each at least one step): `steps` 60 for 3
  players by default (1,711 states), 8/3 as many heads-up, 24 for 4 players. End stacks off the grid are
  interpolated linearly on Kuhn's triangulation of the simplex; stacks under one step count as one step.
- **`max_active`:** players in a pot in the solved future hands, 2 by default (a third player folds after a jam
  and a call; about 10x faster) or 3. The hand being solved always allows 3.
- **Cost:** a 3-player table at 60 steps takes about 15 s on 4 threads with `max_active` 2; tables are kept per
  spec (payouts, chips in play, blinds, ante, options) for the process.
- **Postflop:** `postflop_solve` takes the same `equity`. The model depends on the seats as FGS does: with three or more
  players at the table it needs `table.table_stacks` and `table.seats`, with two IP is the small blind and OOP the big blind.
- **Seats in later hands:** a dead small blind (the big blind busted, three or more left) is a hand of its own: after it comes a
  normal hand or one with fewer players, so its values are one solve of each state against the finished table
  (`Table::value_dead`), made only when a hand can lead there. With at most three players at the table none can. Until 2026-12-24 it was played as a posted small blind,
  0.15 of a 100 prize pool off in the hands measured (`results/continuation_seating_2026-12-24/README.md`). The table uses the dead
  button rule; `moving_button` counts for the hand being solved only.
- **Measured** (E1): reproduces the paper's 3-player experiment (ICM's mean value error $8,924 vs their $9,036 on a
  $1M pool; jam/call frequencies change 15.9 % vs 14.1 %). On 3-handed final-table spots, evaluated in the full
  model, the continuation policy loses less than ICM's and FGS's (tables in the results).

## Preflop trees: sizes that follow the action

theta's `general` tree is HRC's general configuration (`crates/theta-preflop/src/tree.rs`). It already had sizes per
caller in HRC's notation (`"2.3bb + 1bb"`: one big blind more per limper or caller; `"2.5x + 1x"`: a whole raise
more per caller), out-of-position 3-bets (`sizes_3bet_oop`, and the blinds' own `sizes_3bet_sb_vs_*` /
`sizes_3bet_bb_vs_*`), 4-bets and 5-bets (`sizes_4bet_oop`, `sizes_5bet_oop`), and own sizes for the button, the
small blind and the big blind's opens. Two settings that are not in HRC extend it (after GTOpen's "sizes that follow
the action", github.com/MatthewPDingle/GTOpen, Apache-2.0):

- `caller_extra` (`GeneralRules::caller_extra`, default 0): a 3-bet or later raise adds this share of what the callers
  of the raise it faces have put in on the street (`callers_money`: the bets of the seats that called after the last
  raise). 3x an open of 3 is 9; over two callers and 1 here 9 + 3 + 3 = 15; the small blind's 4x out of position
  over the same two callers is 12 + 6 = 18. A call all-in for less counts for what it put in (a 2 bb all-in call adds
  2, where `"3x + 1x"` adds a whole 3); limpers who did not call the raise are not callers; a 4-bet over the callers
  of a 3-bet works the same way. The size is added before the clamps (legal range, all-in threshold, all-in added
  by SPR), so the tree keeps its number of sizes; a bigger raise can only reach the all-in threshold sooner.
- `seat_sizes` (`SeatSizes`): a seat's own opens, 3-bets and 4-bets (also 5-bets), which win over every setting above
  in and out of position (seat 0 acts first preflop; the big blind is the last seat). A missing entry keeps the
  defaults.

Tests: `tree::tests::sizes_follow_the_action` (the raise amounts, card by card through the betting) and
`crates/theta-api/tests/reports.rs` (`tree_preview`: the 9 / 15 / 18 lines and equal node counts with and without).

## Preflop: hands that are not solved

The Monte Carlo engine learns a hand at a decision only when a deal brings it there. One it never updated has no strategy sums, and dividing
nothing by nothing gave every action equally often (HRC shows that). `Decision::shown` (`theta-preflop/src/mc/view.rs`) is
the one place that says so: NaN for a hand without a strategy, null in JSON. A hand dealt once shows nothing either: the first time it
plays every action equally often, and as long as its sums are equal to the last bit it has never played what it learnt (until 2027-01-01 it stood there as an exact
even mix, in up to 17 % of a common decision's range after 300,000 deals). That is the only line drawn: no count is kept of a hand's deals, so
a hand dealt three times is shown, noise and all. After the flop of a whole hand, where no sums are kept, regrets that are all 0 say it. Hands a nodelock decides are solved. The averages of a decision leave such hands
out; `unsolved` says which they are (`hands`, a range) and how much of the player's range (`share`).

The solve itself is not changed: a deal that brings the hand plays every action equally often there, so `reach` (how the solver deals the
ranges, for `solve_branch` and the postflop calculations too) has it with that weight. What leaves the program as a range (exports, the
export to Pio, a flop studied from the page) leaves it out.

## Preflop: lines the solution never plays

Every preflop decision of a `nash` result (enumerated engine, and the Monte Carlo engine's preflop decisions by hand
class) has `reached`: how often the hand gets there, the product over the players of the share of their hands (169
classes weighted by combos) that take each of their actions on the way; card removal between the players is left
out. Under 0.1 % (`reached_text` `"<0.1%"`) the decision has a `mark`, one of two:

- `"not_solved_yet"`: fewer than 100,000 deals came by (`visits`; 10,000 until 2027-01-01). The Monte Carlo solve works on a spot in proportion to
  how often it is reached, so its numbers are noise and two solves can disagree completely.
- `"rare_line"`: it is solved, against ranges that hardly ever get there. Those ranges are what is left of hands that
  almost never take these actions and rest on few deals, so another solve can have others, and then other frequencies
  (`results/rare_spots_2026-12-31`: how far apart). The note says both.

The enumerated engine counts every deal at every decision, so its rare decisions are always `"rare_line"`; so is a
decision whose whole strategy is locked. Where nobody gets at all (`reached` 0: a lock or the strategies leave the line before it out)
there is nothing to solve a decision against: `"not_solved_yet"` in either engine. A spot dealt to and stopped counts by the same
100,000 visits as any other. The choice is in one place
(`theta_study::rarespots::lines`: `RARE`, `LineReach::mark`; `SOLVED_VISITS` is `theta_preflop::mc::aimed`'s); a decision that is not rare has no mark, however few deals.

**Why 100,000.** Against the exact engine, three players, chip EV and ICM, seeds 1 to 3: of the decisions with 10,000 to 30,000 visits 61 % and 39 % lose over
0.05 big blinds a hand, with 30,000 to 100,000 25 % and 15 %, with 100,000 to 300,000 2 % and 6 %. Measured with three players only.

`gain` of a marked decision of a sampled hand (in the unit of its EVs): what the player would win a hand there by always taking the best action, by the EVs the decision
learnt (`Decision::gain`). After the pass it follows the truth (three players, chip EV: rank correlation about 0.9), and is on average two thirds to five sixths of it. It is an estimate and no bound: of 164 solved
spots it was above the true loss at 53 (at 36 by more than a tenth), and of 228 solved spots 17 lost over 20 chips where it read low. `gain_text` has it in words; neither is there when it is next to nothing (`NEXT_TO_NOTHING` in `detail.rs`). Of a
decision that did not learn together with the others it says little: 3 chips where the exact engine has 0.4, or 1 where it has 170.

`led_off`
is the step where the line fell under 0.1 %: the seat, the action (as the edge prints, `R2500`), the decision it was
taken at (`at`, a path) and how often the hands that got there took it. `mark_text` says what the mark means and `study.how` how to study the line (give that
seat a player model that takes the action and solve again); the pages show both, so these words are written once. `study.hook` (`{"flow": "player_model", "seat", "seat_name", "action", "path"}`) is what the
player-model flow takes. `crates/theta-study/src/rarespots/lines.rs` (the JSON in `crates/theta-api/src/nash/detail.rs`); the GUI raises a `theta:player-model` window event with
the hook (cancelable: a handler that takes it calls `preventDefault`).

**Solving a rare spot** (`rare_spots`; which decisions: `crates/theta-study/src/rarespots.rs`, the deals: `crates/theta-preflop/src/mc/aimed.rs`). More deals of the whole hand hardly help: one in
thousands gets there. Deals aimed at the decision do: 400,000 of them (`rare::AIMED_DEALS`).

A rare decision is not solved alone. Say SB re-raises BTN's raise, BTN goes all in, and SB's answer to that has too few deals. If only SB gets them, against the range
BTN has there on average, SB finds the best answer to that one range, and may fold far too much. BTN should then go all in with everything, and is not
asked. More deals for SB make it worse. So the rare decisions of a line take turns, 20 rounds of them: each is dealt from what the decisions above it play *by then*, and a deal
counts as often as they bring it there. Those solved before learn on with them, and their old visits count as at most 30,000: what 800,000 visits learnt
outweighs 400,000 new deals, and BTN could not change when SB calls better. Opening a spot does this for the rare decisions on the way to it and below it; the pass for
every family of rare decisions with an unsolved one. The code and the reasons: `mc/together.rs`; what was measured: `results/rare_spots_2026-12-31`.

Below a rare decision everything is rare, so no common decision
is touched: its strategy stays the same to the last bit (`theta-api/tests/rare_spots.rs` compares them). Only when `node` itself is a
common decision with hands no deal has reached (`unsolved`) is it dealt to, because somebody asked for just that; the app has the button,
and does not do it by itself. Each decision draws
cards of its own from the call's `seed`.

`"all"` is the pass over every such decision. It is off by default. It takes one family of rare decisions after the other, each whole or not at all: stopped, the one it was at
is put back to the last bit (in the middle of the rounds a decision that was solved before knows less than it did, against others who are half solved). Started again
it does the rest, and on one thread comes to the same as never having stopped (`mc/aimed.rs`, tests). In the middle of a family the hand is half learnt
(`McSolver::is_half_learnt`): no file is written of it. A live session holds a save back until the family is done (`save_waits` in its status; up to half a minute), stops the pass when the program closes, and writes the hand before the pass begins, as `--save` does. `rare_pass` counts what all passes over the hand finished.
It can take many times as long as the solve, so it first times a few families (about a second; taken back) and says how long it will take; `"time"` says only that. `McSolver::rare_pass` (the answer's and the file's `rare_pass`) says that it ran; resetting the
regrets of the whole hand takes it back. Spots solved one by one leave no note there: the visits each decision keeps in the file say it, and
the marks read those.

A lock "as played" (`range: "current"`) on a decision with hands no deal has reached leaves those hands open: they stay unsolved and are learnt by
later deals. In a `.theta` file their locked frequency is not a number; an `.hrcz` has no room for that and gets what the hand plays when the file is written.

## Preflop: memory before a build

`preflop_memory` (prices in `crates/theta-preflop/src/memory.rs`, the operation in `crates/theta-api/src/nash/preview.rs`) answers before anything is built: the RAM the game needs
(`ram.needed_bytes` = tree + tables + program), the machine's RAM, the memory limit and `fits`; the GPU and its memory;
and `solve_on`. The Monte Carlo tree is counted exactly (`estimate_only`, above: `memory.own` + `memory.tables`). The
enumerated tree is counted with `tree_preview` (decisions, actions, ends) and priced per node: 4 rows of 169 doubles
per action (strategy, CFR+ regrets, the action's EV and weight), per end the reach row of each player in it and, at a
showdown, the outcome rows (2 players: 3 outcomes; 3 players: 7), plus 2wh (and 3wh with three or more seats). The
prices were checked against the peak resident memory of real builds (`results/reports_2026-12-15/README.md`).

**GPU.** theta's Metal path is the postflop DCFR kernel (`theta-postflop` `gpu`, `postflop_solve device`); neither
preflop engine has one. So `solve_on` is always `"cpu"`, `gpu.needed_bytes` 0 and `gpu.large_game_mode` false, and
`why_cpu` says why. GTOpen's large-game mode (a game too big for the GPU solved on it a part at a time, with the same
answer) needs a GPU preflop solver to split; building one is a project of its own, and by the rule for GPU work it
could ship only with agreement tests against the CPU and a measured speed-up. On Apple silicon the GPU has no memory of
its own (`gpu.unified_memory`: it shares the RAM, `gpu.memory_bytes`).

## Not ported

The upload of the JSON export to the Pairrd
trainer (`ah`, `ai`, `ez`: deliberately left out, it sends the user's licence key to a web
service; the archive itself is ported, see "The JSON export and bubble factors"),
the wizard's import of a link of
the old web calculator (it carries only stacks, blinds and ante, which `nash` takes directly),
and everything
about licences and updates. Tracker database import is ported but has never run against a
database. "What each remaining class does" at the end lists every class.
The range parser is a faithful port and,
like HRC's, ignores much of what it cannot read instead of rejecting it; what it ignored or
misread comes back with every operation that reads a range as `range_warnings`
(`[{"range", "warning"}]`, `theta_preflop::range_warn`; the text output has a line `warning: range
".."` each): a token that is not a hand, a weight outside 0..1 or not written `0.x`/`1`, a
weight above 1 that is cut to 1, a hand given twice, a group whose closing weight differs, a
percentage inside a longer text (a text that is just a percentage is
that share of hands, see [HRC differences](hrc-differences.md), "The range parser and percentages"), characters dropped by the clean-up, text after
`"100.0%"`. A solve does not go on without a hand it was given (2026-12-24): a range, a folded player's range, a locked range or
strategy with a part that cannot be read (a token that is no hand, a weight that is none, a dropped character) is refused, naming
the part. The key is there only when there is something to say (`warnings` is taken by other
remarks of some operations). The live sessions put them in `last` (steps and runs); the GUI
shows them under each range input (range editor, saved ranges, Range Equity, the postflop
wizard's ranges, the tracker filter) and as a toast after a lock or a paste.

## Dead-card rivers (on by default since 2026-12-23)

`tree::Builder::dead_rivers`, in the suit-isomorphic build: at a river deal, cards of one rank in suits that cannot
make a flush on that board and that no hand of either range holds are built once; the others are mirrors with the
identity permutation (`tree::IDENTITY_PAIR`; the kernels' permutation tables have a 7th row for it,
`subtree_plan::PERM_ROWS`). Lossless on the CPU bit for bit, within f32 on CubeCL and Metal. On by default on
every device (`dead_rivers.rs`); one constant, `dead_rivers::METAL_SOLVES_DEAD_RIVERS`, takes native Metal out again:
`postflop_solve` then estimates and builds the unmerged tree where a solve may run there, and `GpuRun::start` unmerges a
game that arrives merged (a save from another machine), keeping its numbers. `THETA_DEAD_RIVERS=0` / `1` turns it off / on for every device;
`Game::with_dead_rivers` forces it for one build. Features that make the
merged rivers differ build them one by one first (`Game::unmerge_dead_rivers`): the bunching effect, a nodelock on a
river, player models. The memory estimate (`estimate::estimate`) counts the merged tree exactly as the build walks
it (`count_isomorphic`; `count_isomorphic_unmerged` is the tree without the merge, used for the compact storage and
for bunching). Native saves record `"dead_rivers": true` in their meta and install only into a game built the same
way; theta-study builds the game as saved. `Game::is_isomorphic` is true for a tree reduced by this merge alone (a
rainbow board). Code that walks two trees of one spot together (`Game::attach_from`, the warm starts of `warm.rs`)
reads a left-out card through its mirror with `fast::twin_child`, so either tree may be merged; `attach_from` refuses
another tree (board, ranges, pots, menus, cards) whichever side is merged. Details and measurements:
results/dead_rivers_gpu_2026-12-23.

## Linear averaging runs without pruning (2026-12-28)

`cfr_variant` `linear` never prunes, whatever the call says (decided by the owner 2026-12-28). A call that asks for `prune` with it is solved without, its
`warnings` say so, and the spot's settings say `prune` false. A file solved with both before that day opens as it is, says so in `file_info.notes`, and
solves on without (`changes` in its next file). One rule decides it, where options enter a game: `KernelOptions::as_run`; tests and measurements of the mix
ask for it by name (`Game::prune_all_the_same`). `iro-prm+` never skipped an action; since that day it says so the same way.

Why: a skipped action's regret stands still until the tree is walked in full (every 10th iteration), and linear averaging keeps negative regrets
whole, so such an action comes back late. Accuracy in % of the pot, f32, CPU, pot 1000, 2500 behind (no ante or blinds: the pot is dead money), one
bet of 75 % a street and all in on the river:

| Turn, ranges | Iterations | with prune | without |
|---|---|---|---|
| Ks8s4d7d, narrow | 1,500 / 6,000 | 0.40 / 0.81 | 0.0054 / 0.0017 |
| Ks8s4d7d, wide | 1,500 / 6,000 | 0.0072 / 0.0098 | 0.0043 / 0.0010 |
| KsKh4d7c, narrow | 1,500 / 6,000 | 4.2 / 3.2 | 0.057 / 0.014 |
| KsKh4d7c, wide | 1,500 / 6,000 | 0.030 / 0.0049 | 0.011 / 0.0025 |

Narrow: AA,AKs,QJs,99 against KK,AQs,JTs,88; wide: 22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+ against 33+,A5s+,KTs+,QJs,AJo+,KQo. On KsKh4d7c, narrow, the tree with every suit written out gives the
same figures: matching suits are not the cause.

## Suit twins (2026-12-24)

A suit-isomorphic tree reads a left-out card through its twin with the hands' suits swapped, which is exact only while
suit twins play alike at the decisions above the deal. The compact storage's 8-bit river rows round by hand index, so
twins get different noise, and the solve amplified it: the strategies drifted to a worse answer and the reported
exploitability did not show it (worst found: 0.66 % of the pot reported, 2.28 % on the full tree). Every step of the
kernel (`Game::iterate`, `iterate_with`) now gives twins the mean of their regrets and
sums at the flop and turn decisions of such a tree (`Game::tie_suit_twins`, no measurable time), in every
`cfr_variant`, with and without the memory levers, and in `compact_avg`. 16-bit storage had the same fault only with its
regrets rounded at random (`THETA_STOCHASTIC_ROUNDING=1`, not the default) and is tied there too. The GPU kernels already
did this in every storage. Later the same day the CPU took it over for every storage: separable bunching weights part f32 twins
often, and without bunching or with marginal weights they part rarely, with the same result (`Game::reads_through_twins`;
`results/2way_bunching_baseline_2026-12-24`; `tests/suit_twins_2way.rs` and `tests/bunching_baseline_2way.rs` judge the storages
on the full tree).

**Measuring does not rely on the tie** (2-way, results/suit_check_2026-12-24). A walk that measures (exploitability, best
responses, EVs, node EVs) compares the opponent's reach with itself under the swap at every deal that leaves cards out
(`twins::left_out`). Equal to the bit: the twin's row is read, as before. Different: the left-out card is walked on its
own, so the number is the one the strategy has with every suit written out, whoever wrote it: a solve, a GPU after its
read-back, an old file. A compact save made before the tie, or one with separable bunching, now opens with its true
exploitability (solve it again to improve it). `Gains::apart` says how many such cards a check walked ("trust the read":
`TrustReadout::apart`); more than 0 means matching hands were played differently. The swap tables, the cards of every deal and the bunching weights of twin
boards are checked when a game is built, before a file goes into it and when bunching is set (`Game::verify_twins`); a
mismatch is an error. Since 2026-12-25 pots with three and four players are measured this way too, since 2026-12-27 "trust the read" (the read's
and the free villain's reach each on its own) and WHY's batched pieces.
