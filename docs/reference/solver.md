> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Solver

`theta_core::nash::Solver` is a port of HRC's "enumerated" engine, the one behind its push/fold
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

**Also**: all three ante types, dead small blind, moving button, straddles (single, double,
button), and locking a range at a decision so the other players adapt (`Solver::lock`).

## How it is checked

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

Two HRC behaviours the port reproduces on purpose, and one it fixes:

- With full rake HRC counts an uncalled bet towards the raked pot: a 1000 shove into a fold pays
  rake on 1100, not on the 200 contested. In HRC mode the port does the same; otherwise only
  the contested pot is raked ("HRC bugs fixed").
- A caller always pays up to a full big blind even when the big blind is all-in for less.
- FGS reports as "start equity" the value of the stacks one hand later.

**FGS depth** is 0 to 20, as HRC's depth rules allow (its wizard's field takes 1 to 19). At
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
in parallel; the cancel flag of the calculation reaches them, `theta_core::interrupt::flag`).

## Data files

The engine needs five files from the HRC installation. They are proprietary, live in
`crates/theta-core/data/` and are git-ignored, so a fresh clone does not build until they are there.

| File | Size | What it is | From |
|---|---|---|---|
| `lookup7card.dat` | 512 KB | 7-card hand evaluator table | main jar, `gamerules/handeval/data/lookup7card.dat.gz`, gunzipped |
| `2wh.dat` | 345 KB | heads-up all-in results for every pair of hand classes | preflop data jar |
| `3wh.dat` | 85 MB | three-way all-in results (see below) | preflop data jar |
| `sklansky.range` | 1 KB | hand ranking; breaks ties in Fictitious Play | main jar, `sngnash/data/handranking/` |
| `necombined.range` | 1 KB | hand ranking; defines the ranges FGS plays | main jar, `sngnash/data/handranking/` |

The jars are in `/Applications/HoldemResources Calculator.app/Contents/Eclipse/plugins/`: the main
one is `net.holdemresources.calculator_*.jar`, the preflop data one
`net.holdemresources.preflopdata.holdem_*.jar` (the `.dat` files are under
`net/holdemresources/handevaluation/preflop/hands/data/`).

**`3wh.dat`** holds, for every unordered triple of the 169 hand classes (818,805 of them), 13
numbers: how often each possible showdown outcome occurs when those three hands are all-in
preflop (first player wins outright, first and second tie for the pot, and so on; the order is
`betting::OUTCOMES_3WAY`). The 13 numbers of a triple add up to the probability of those three
classes being dealt together, so card removal is built in. `preflop3.rs` reads it.

- Needed for: any pot with three players, the card-removal bookkeeping when a third player put
  chips in and folded, and FGS. Heads-up push/fold works without it.
- The other four files are compiled into the binary. This one is too large for that, so it is
  read on first use, from `$THETA_DATA_DIR/3wh.dat` if the variable is set and otherwise from
  `crates/theta-core/data/` of the source tree the binary was built in. A binary moved elsewhere
  therefore needs `THETA_DATA_DIR`.
- If it cannot be found, a solve that needs it fails with an error naming the places it looked.
  The engine and API tests that need it are skipped; one `theta-server` test runs a six-handed
  solve and expects it. Loading takes a moment and about 85 MB of memory.
- Optional, in `crates/theta-core/data/abstractions/`: the precomputed postflop abstractions
  (see "Card abstractions").
- Optional, read at run time from `$THETA_DATA_DIR` or `crates/theta-core/data/`: `structures.json`
  (HRC's built-in tournament structures; main jar, `net/holdemresources/calculator/structuredata/`)
  and `htmlexport.template` (the page of the HTML export; main jar, `net/holdemresources/misc/`).
  Without them `theta structures` and `--export-html` say where they looked; everything else works.

      unzip -j "/Applications/HoldemResources Calculator.app/Contents/Eclipse/plugins/net.holdemresources.calculator_"*.jar \
        net/holdemresources/calculator/structuredata/structures.json net/holdemresources/misc/htmlexport.template \
        -d crates/theta-core/data/

To extract it:

    unzip -j "/Applications/HoldemResources Calculator.app/Contents/Eclipse/plugins/net.holdemresources.preflopdata.holdem_"*.jar \
      'net/holdemresources/handevaluation/preflop/hands/data/3wh.dat' -d crates/theta-core/data/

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

The engine still reads HRC's `.dat` files. HRC's doubles are not always the double nearest to
count / total (about one entry in ten of `2wh.dat` is off by one unit in the last place, more
in `3wh.dat`), so an engine fed from the counts would differ from HRC in the last digit, and
the bit-for-bit comparison in `re/harness` would no longer hold.

## Monte Carlo engine

`theta_core::mc::McSolver` (`theta nash --engine mc`, `"engine": "monte_carlo"`) is a port of HRC's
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
each is a pair `[heads-up, multiway]`.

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
  current frequency (`theta_core::mc::boardlock`). A bucket holds combos of other boards too, and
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

    theta nash --stacks 3000,3000 --blinds 100,50 --engine mc --postflop basic \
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
then fails, and the port draws again (outside HRC mode the sampler gives the first hand with a
weight instead, "HRC bugs fixed").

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

**Postflop calculation from a solved hand.** HRC's "Create Postflop Calculation": pick a decision
after the flop of a solved hand and a board, and the wizard sets up the calculation by itself.
`theta subtree-from` (operation `subtree_from`) does that for a saved hand:

    theta nash --stacks 2000,2000 --blinds 100,50 --engine mc --tree simple --postflop basic --save hand.hrcz
    theta subtree-from hand.hrcz --node 'R250, C150' --board Ks9c7h --postflop basic --save flop.hrcz

- `--node` is the decision (its path, or its position among the decisions) and `--board` the board
  on that decision's street: three, four or five cards. The file may itself be a postflop
  calculation, whose board the new one must continue.
- The actions before the decision's street become the start of the new calculation; it covers
  the whole street, as in HRC, not only what follows the decision.
- Each player gets the range with which it reaches the decision on that board (`lq`): its range at
  the start, times the saved strategy of each of its actions on the way, read through the
  calculation's card abstraction after the flop. Players who folded keep the range they folded.
  Hands that share a card with the board are left out (in HRC mode only as unevenly as HRC does,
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
likely the player is to arrive with those cards (outside HRC mode every decision of the player
on the sampled line learns from every deal; see "HRC bugs fixed"). As in HRC this is for decisions of a whole-hand
calculation whose parent is a preflop decision, and the hand's sampled EVs stay those of the last
run over the whole tree.

**Adding or replacing an action.** HRC's "Add or Replace Action" (`js`, `jt`):
`--add-branch 'DECISION|ACTION[|DEALS]'` (`"add_branch"`) gives a decision the action `F`, `X`,
`C` or `R450` (a raise is moved into the legal range) with a newly built tree below it, by the
calculation's own rules or by others (`--branch-tree`, `--branch-tree-settings`,
`--branch-postflop`, `--branch-postflop-settings`; in JSON `tree` and `postflop` inside
`add_branch`). An action the decision already has is replaced with everything below it. In HRC
the decision itself starts from nothing again (its number of actions may have changed, and its
locks are dropped); the port does so in HRC mode, and otherwise only the new or rebuilt action
starts from zero ("HRC bugs fixed"). The new nodes are empty, and all other nodes keep what
they learned. A decision with a frequency lock is refused in HRC mode (HRC fails on it);
otherwise its lock is set again with the targets of the actions still there ("HRC bugs fixed").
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
`fraction`, `ci`, `target_ci`, `time_left_ms`, `eta`, `status`, `done`, `cancelled`);
`control::start`, `status`, `cancel` and `forget` do the same for a job on a thread of its own,
which is what the HTTP server's `/api/jobs` offers. A stopped run returns everything as usual
for the deals it has sampled, with `"cancelled": true`. A run without a target reports deals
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

    theta nash --stacks 2000,2000 --blinds 100,50 --engine mc --tree simple --postflop basic --estimate-only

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

`theta nash --engine mc ... --save hand.hrcz` writes HRC's "complete save" of a Monte Carlo hand,
and `theta load hand.hrcz` opens one: it shows the strategies and, with `--iterations N`, samples
more deals (`--save` writes the result). `--raw` prints the file's contents as they are.
`crates/theta-save` does the work.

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
viewer does for either kind of file (`qf`; `theta_save::viewer::Viewer`). Files of older HRC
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

## Card abstractions

`theta_core::abstraction` maps a player's hole cards on a board to a bucket index, per street,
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
`net.holdemresources.postflopabstractions.holdem_*.jar`. They are read as shipped, from
`$THETA_DATA_DIR/abstractions/` or `crates/theta-core/data/abstractions/` (git-ignored), and
their SHA-256 is checked on loading, as in HRC. Decompressed they would take 3 GB, hence the
`brotli-decompressor` dependency. A river table takes a second or two to load and 357 MB of memory.
To extract them:

    unzip -j "/Applications/HoldemResources Calculator.app/Contents/Eclipse/plugins/net.holdemresources.postflopabstractions.holdem_"*.jar \
      'abstractions/*.dat.br' -d crates/theta-core/data/abstractions/

Checked against HRC: `re/harness/compare_abstraction.py` builds random configurations (every
precomputed size, every subtree kind on random boards with random ranges), runs them through
HRC's classes (`run_abstraction.sh`, `AbstractionHarness.java`) and through the port
(`crates/theta-core/examples/abstraction_dump.rs`), and compares bucket counts, the buckets of
random deals and whole per-combo tables; all are equal. `--save` regenerates the sample in
`re/harness/fixtures/abstraction/` that `cargo test` replays
(`crates/theta-core/tests/abstraction_fixtures.rs`; the cases that need the data files are
skipped without them).

## Tree scripts

HRC builds every tree from rules written in JavaScript: its own four scripts behind the
configurations above, or a script the user loads. `crates/theta-script` runs such a script, with
HRC's script API (`qq`, `qp`, `qt`, `qr`) on top of the port's betting code.

    theta nash --stacks 1500,1200,900 --blinds 100,50 --engine mc --tree-script my_tree.js
    theta call nash '{"stacks":[1500,1200],"big_blind":100,"small_blind":50,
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

Amounts are integers in hundredths of a chip and mean the total bet raised to. The tree builder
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
| `getChipsRemaining(seat)` | stack left | `getStreet()` | 0 to 3 |
| `getChipsDead(seat)` | in the pot from antes, earlier streets, or before folding | `getAmount()` | chips added by a call; total bet of a raise |
| `getChipsTotalPot()` | everything in the middle | `getActionType()` | `FOLD`, `CHECK`, `CALL` or `RAISE` |
| `hasPlayerFolded(seat)`, `isPlayerAllIn(seat)` | | | |
| `countPlayersFolded()`, `countPlayersLive()`, `countPlayersAllIn()`, `getStreet()` | live: not folded, chips left | | |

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
caps are applied after the rules have chosen their sizes (`crates/theta-core/src/tree/caps.rs`).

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
    theta nash --cash wa-3-5-10 --cash-straddle --stacks 1500,1500,1500 --tree general --engine mc --postflop basic
    theta nash --stacks 500,500 --blinds 2,1 --tree general --max-bet 100 --max-raises 3 --bet-increment 1
    theta call nash '{"stacks":[300,300],"big_blind":3,"small_blind":1,"engine":"monte_carlo",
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
counted). Without HRC mode a bet nobody called is not raked ("HRC bugs fixed").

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

## Hand views and node commands

What HRC's hand editor shows of a decision besides the strategy, and what its context menu does
to one, for both engines (`crates/theta-api/src/nash/detail.rs`, `session.rs`, `plots.rs`, `rangeev.rs`;
`theta_core::nash::view`, `theta_core::mc::prune`).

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
| `{"frequency_lock": {..}}`, `{"reset": "sums"\|"all"}` | Frequency Lock, the two resets | Monte Carlo |
| `{"prune": {"node", "action"}}` | Prune Action | Monte Carlo: the action and everything below it go. A decision left with one action disappears (the other action's node takes its place, at the root it becomes the root); otherwise the decision goes on with nothing learned, as in HRC |
| `{"prune_children": {"node", "action"}}` | Prune Children | Monte Carlo, preflop: what follows the action is replaced by the end of the hand that the first action of every decision below leads to, and the action is locked as it is played |

`load` also takes `reset` (`sums`, `all`: before any sampling, on every decision), and
`solve_branch` of both takes `reset` (from the decision down, as HRC's dialog does for a run on
the selected subtree). `solve_branch` on a line some player hardly ever takes (none of his hands
gets there more than 0.5% of the time) returns `warnings: [{"code": "rarely_reached",
"players", "message"}]` where HRC asks whether to go on; if a player's reach over all hands is
below 0.0001 it is refused with HRC's "never reached" text.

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
  the hand is created with its first run on `theta-server`, every step is one request on the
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
(`[{"range", "warning"}]`, `theta_core::range_warn`; the text output has a line `warning: range
".."` each): a token that is not a hand, a weight outside 0..1 or not written `0.x`/`1`, a
weight above 1 that is cut to 1, a hand given twice, a group whose closing weight differs, a
percentage HRC reads as nothing (`"100%"`; outside HRC mode a text that is just a percentage is
that share of hands, see "HRC bugs fixed"), characters dropped by the clean-up, text after
`"100.0%"`. The key is there only when there is something to say (`warnings` is taken by other
remarks of some operations). The live sessions put them in `last` (steps and runs); the GUI
shows them under each range input (range editor, saved ranges, Range Equity, the postflop
wizard's ranges, the tracker filter) and as a toast after a lock or a paste.
