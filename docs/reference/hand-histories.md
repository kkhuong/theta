> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Hand histories

`theta import FILE` (operation `import_hands`, text in, or `path` for a file the server reads:
Latin-1 where it is not UTF-8) reads no-limit hold'em tournament hands
as HRC's import does and lists, per hand: site, hand and tournament number, date, buy-in,
players in action order with stacks (and bounties), blinds and ante, the hero and his cards,
all actions and boards, and under `nash` the arguments for the `nash` operation.

    theta import hands.txt --json | jq '.hands[0].nash'      # {"stacks":[..],"big_blind":.., "ante": 0,..}

`theta_history` (crate theta-history, refactor phase 4; was `theta_preflop::history`) is a port of HRC's parsers, one per format, tried in HRC's order:

| Format | HRC class | | Format | HRC class |
|---|---|---|---|---|
| PokerStars | `nI` | | Winamax | `nL` |
| Full Tilt | `nh` | | Bovada / Ignition / Bodog | `na` |
| PartyPoker ("Tourney Texas Holdem") | `nH` | | Winning, "Game Hand #" | `nO` |
| PartyPoker ("Trny:") | `nF` | | Winning, "Game started at:" | `nR` |
| GGPoker | `nk` | | "Winning Poker Network Game #" | `nU` |
| Ongame | `nz` | | PKR | `nC` |
| iPoker XML | `nl` (`np`, `nq`, `no`) | | iPoker text ("GAME #", cards suit first) | `nr` |
| Cake | `nd` | | CoinPoker | `nJ` |
| Merge XML | `nu` (`nv`) | | PokerStars format without a level | `ng` |
| 888 | `mY` | | | |

The classes do not name their sites: Cake and CoinPoker are assigned by elimination against
HRC's own list of supported sites, and which site writes the `ng` format is not known.

The parsers are regular expressions run through Java library classes, and both decide what
is accepted. So the port keeps HRC's patterns as they are and reproduces the Java side:
`jregex` (pattern syntax and `Matcher` on top of the `regex` crate), `jtext` (amounts,
`DecimalFormat`, `Math.round`), `jdate` (`SimpleDateFormat`, lenient, and
`DateTimeFormatter`, strict) and `xml` (what the JDK's SAX parser reports, text cut into the
same pieces).

**How it is checked.** `re/harness/history.sh` runs HRC's own import (`C_kk`, the wizard's
worker, with its parsers) headlessly and prints everything it extracts as JSON.
`crates/theta-preflop/tests/data/history/samples/` holds one file per format (hand-written:
antes, all-ins, side pots, heads-up, dead small blind, bounties, other currencies, rejected
hands) plus 40 damaged copies; `tests/history_fixtures.rs` compares every field of every hand,
which parser took each piece of text and which hands were rejected, and 246 date strings
against the JDK, plus 397 dates with a zone name (`re/harness/compare_zones.py --save`).
`re/harness/history_fixtures.sh` regenerates HRC's side.
`re/harness/history_fuzz.py [count] [seed]` damages the samples at random (cut off, lines
dropped or swapped, digits and punctuation changed, hands of other sites spliced in) and
compares the port with HRC on each: 1,800 damaged files, 5,167 hands accepted by both with
identical contents, 2,812 rejected by both, no difference.

HRC's own bugs, fixed by default and reproduced in HRC mode (`THETA_COMPAT=hrc`, which the
fixtures are compared in; see "HRC bugs fixed"):

- Action amounts of the two XML formats are 100 times too large (HRC converts them twice).
- Full Tilt antes are read as their last digit, and its all-in flag is set on every action with
  an amount; iPoker text times of 12:xx become 00:xx.
- PokerStars-format hands never have `skip_sb` set, and with a dead small blind the players
  are ordered as if the last occupied seat before the button's were the button. Fixed: when a
  big blind is posted and no small blind (three players or more), `skip_sb` is set and the big
  blind acts last.
- A hand is rejected when any line looks like an action of an unknown player (chat does).
  Fixed: such a line is skipped.
- An iPoker XML hand that is well-formed but unexpected (an unknown player, say) aborts the
  import of the whole file; `import_hands` then returns an error. Fixed: that hand is rejected
  with the reason (`unexpected hand, skipped: ..`) and the rest of the file is read.
- 888 ("raises [x]") and PartyPoker's "Trny:" format ("raises [x]", "is all-In  [x]") print the
  chips a player adds, but a raise's amount is a street total everywhere else. Fixed: those
  raises are street totals (blind posts included), and an all-in for no more than the bet faced
  is a call.
- PartyPoker's "Trny:" format is always ordered from the button. Fixed: with a big blind posted
  and no small blind (three players or more), `skip_sb` is set and the big blind acts last.
- The all-in words of GGPoker ("and is all-in"), CoinPoker ("and is all-in") and iPoker text
  ("Call Allin", "Raise (NF) Allin") are never read, so no action of those sites is all-in.
  Fixed: the flag is read.
- An all-in line that does not say whether it calls or raises is taken for one of them:
  Bovada's "All-in X" (chips added) is always a call, the older Winning text's "allin (X)" and
  Cake's "is all in X" (street totals) always a raise. Fixed: an all-in above the largest street
  total so far is a raise to that total, and one to no more is a call of the difference (also
  for CoinPoker and iPoker text).
- In PokerStars format the last "Dealt to" line names the hero; Theta's own Play histories deal
  "Hero" then "theta", so theta became the hero. Fixed: the first "Dealt to" line is the hero.
- CoinPoker gives an action of a name nobody at the table has (a chat line) to the first player.
  Fixed: the line is skipped.

`crates/theta-preflop/tests/history_fixed.rs` checks the fixed readers on the samples, with
expectations read off the hand histories' text, next to HRC mode's output.

Where the port differs from HRC:

- HRC lets ICU guess a file's character set; `theta import` reads UTF-8, UTF-16 with a byte
  order mark, and otherwise Windows-1252. The operation itself takes text.
- Dates are what HRC shows when its JVM runs in UTC (a time without a zone is kept as
  written). A zone name (Ongame) is read as `SimpleDateFormat` reads it: the first row of the
  JDK's table of names that has it, long name or abbreviation, and that zone's offset at the
  date. `history/zones.rs` carries the table and the zones' whole histories as the JDK's
  calendar has them, 1900 to 2100 (39,308 clock changes of 321 histories in 46 kB of text: a
  change that comes a year after the one before last takes two bits;
  `re/harness/gen_zones.py` regenerates it). Before 1900 the JDK gives a zone its present raw
  offset and so does the port; after 2100 the JDK asks the zone's last rule, which the port
  need not have (it cannot change a date, see `offsets_by_wall` in `history/jdate.rs`; the
  generator checks the two facts this rests on).
- An 888 hand without a date has none; HRC gives it the time of the import.
- The JDK reads XML through an 8192-character buffer and also cuts text nodes there; the
  port does not, which could only matter for text nodes containing line breaks.

## Review against Nash ranges

`theta review FILE --icm 50,30,20` (operation `review_hands`, `text` or `path` as for
`import_hands`) is HRC's "Quick Analyze" of imported
hands (`bW`, run by `cr`/`ct` from `QuickanalyzeHandler`): for every hand in which the hero's
first decision is push or fold, call or fold facing a push, or overcall or fold, it gives the
Nash range for that decision, whether the hero's hand is in it, and "EQDiff": the equity of
what the hero did minus the equity of the alternative, so a negative number is a mistake.

    theta review hands.txt --icm 50,30,20 [--bounty 5] [--max-bb 10] [--loose] [--absolute]
                         [--warning 0.1] [--mistake -0.2] [--json --full]

- The hand is solved with the threshold solver of Future Game Simulation (`fgs.rs`) under ICM,
  or ICM with a knockout bounty (`--bounty`, in the unit of the prizes). As in HRC, progressive
  bounties are not supported here.
- Hands are skipped, with HRC's messages, when the hero is unknown or has no decision, when his
  cards are unknown, when the effective stack is above `--max-bb` big blinds (HRC's default 10),
  when the first player in before him did not raise, when more than three players are involved,
  and, unless `--loose` is given (HRC's "Strict all-in filter" off), when anybody acted twice
  before the flop or there was action after it.
- EQDiff is a share of the prizes in play (HRC's "Table Equity" display; `--absolute` gives it
  in the unit of the prizes). Below `--mistake` percent a play is a mistake, below `--warning`
  a warning; HRC's defaults are -0.2 and 0.1.
- HRC works in stages and so does the port (`"stage"` in the JSON): 50 iterations and ranges
  that are the top of one hand ranking; 100 more if EQDiff is within 1.5 tolerances of the
  warning limit; and if it is still within one tolerance, 350 more, after which the ranges of the
  decision and of the decisions behind it are replaced by the hands that gain from playing, with
  exact card removal (`qJ`, `qK`). Tolerances: 0.15%, 0.4% and 0.8% for push, call and overcall.
- `--json --full` adds the range and the equity difference of all 169 hand classes.

`theta_preflop::fgs::review` holds the port. Checked with `re/harness/compare_review.py`, which runs
HRC's `bW` on the same files (`review.sh`, `ReviewHarness.java`) and compares bit for bit:
whether each hand is reviewed and the message if not, EQDiff, the verdict, and the range and the
value of every hand class. Identical for the parser samples (48 hands reviewed, 115 skipped)
and for 900 random short-stacked hands (`gen_review_hands.py`: 2 to 9 players, antes, blinds
all-in, all three decisions and all three stages) under plain ICM, with a knockout bounty, with
the strict filter off, in absolute units and with other limits: about 600 hands reviewed per
setting, no difference. `crates/theta-preflop/tests/review_fixtures.rs` replays a sample.

## Tracker databases

HRC also imports hands from the PostgreSQL databases of Hold'em Manager 2 (`pQ`) and PokerTracker 4
(`pR`): one query selects the stored hand histories, each is parsed with the parsers that belong
to the tracker's site number, and a tournament record is attached. The port has this in two
halves that need no database (`theta_history::tracker`, operation `tracker_import`):

    theta call tracker_import '{"tracker":"pt4","since":"2024-01-01","limit":500,"range":"22+, ATs+"}'   # the SQL
    theta call tracker_import '{"tracker":"hem2","rows":[{"handhistory":"PokerStars Hand #..","pokersite_id":2}]}'

- The query: HRC's text for a filter (days, time offset in hours, limit; for PT4 also the hero's
  hand classes, big blind, buy-in, hero id, effective stack, players, marked hands). HEM2's has no
  hero or stake filter. Unlike HRC's dialog, which starts at "since today, 5000 hands, buy-in 0
  to 100", nothing is restricted unless asked for.
- The rows: `{handhistory, pokersite_id}` for HEM2; `{history, id_site, id_tourney, tourney_no,
  date_start, date_end, amt_buyin, amt_fee, tourneysize}` for PT4, dates in milliseconds. The
  result lists the hands as `import_hands` does, plus HRC's log of what it could not read;
  with `include_text` each hand carries the text it was read from, which `review_hands` takes.
- `crates/theta-tracker` runs the query. It is not part of the workspace (like the desktop shell),
  so the default build gains no dependency; its PostgreSQL client is the optional feature
  `postgres`:

      cd crates/theta-tracker && cargo build --release --features postgres
      target/release/theta-tracker query pt4 '{"limit":100}'
      target/release/theta-tracker import pt4 "host=localhost user=postgres dbname=PT4 DB" '{"limit":100}'

**What is and is not verified.** `re/harness/compare_tracker.py` drives HRC's two classes with a
stand-in JDBC connection (`run_tracker.sh`, `TrackerHarness.java`) that records the SQL and
answers with given rows: for 14 filters the port's query text equals HRC's, and for rows built
from the parser samples (right and wrong site numbers, damaged texts, three time offsets) the
hands, their dates, the tournament records and the log are equal in HRC mode
(`crates/theta-api/tests/tracker.rs` replays this; by default PT4 tournament dates are shifted
once and a HEM2 hand is logged once, see "HRC bugs fixed"). **No tracker database was available**, so nothing is known about whether the
queries match the schemas of current HEM2 and PT4 versions, what PostgreSQL returns for them, or
whether `theta-tracker import` works at all: that code compiles and has never run.

HRC's preference page "Tracker Database" is in the same program (`src/settings.rs`):

    theta-tracker settings '{"type":"PT4","host":"localhost","port":5432,"username":"postgres","password":"..","database":"PT4 DB"}'
    theta-tracker databases '{..}'     # "Select Database": needs the cargo feature postgres
    theta-tracker test '{..}'          # "Test Settings": needs the cargo feature postgres

`settings` connects to nothing: it prints the settings with HRC's defaults filled in (PT4,
localhost, 5432, postgres), the URLs HRC would open and the texts it would send (the database
list is `select datname from pg_database ..` on the database `postgres`; the test is the
tracker's probe query on the selected database). `import` takes the same JSON in place of a
connection string. None of this has been run against a database.

## Writing hand histories

`theta histories hand.hrcz` (operation `hand_histories`) is HRC's "Create hand histories" (`et`,
`CreatehandhistoriesHandler`): hands are dealt, every player follows the strategy the solved tree
shows for his cards, and the hands are written in PokerStars format (`nX`; `nY` for cash games).

    theta nash --stacks 1500,1200,490 --blinds 100,50,10 --ante-type regular --icm 50,30,20 --engine mc --save hand.hrcz
    theta histories hand.hrcz --hands 100000 --batch 5000 --out hands.zip
    theta histories hand.hrcz --hands 3 --format cash --prefix 'bot_' --postfix ''

- Without `--out` the text is printed; with it a zip of `1.txt`, `2.txt`, .. is written, `--batch`
  hands per file, as HRC does (HRC's dialog: 100000 hands, 5000 per file).
- Players are named after their positions between `--prefix` (HRC's default `HRC|`) and
  `--postfix`, and seat 1 is the first to act. `--format` is `tournament` or `cash`; the default
  is HRC's: cash for a raked chip-EV hand.
- Pots, side pots, rake, uncalled bets, the showdown and bounty payments ("wins $7.50 for the
  elimination of ..") are worked out as HRC does (`history/writer.rs`); sampling is
  `mc/playout.rs`. HRC's slips in the text are fixed by default and kept in HRC mode (see
  "HRC bugs fixed"): the pots are named as PokerStars names them, the odd chips of a split pot
  are shown where the stacks put them (one each, from the worst position on), a short ante is all the player posts (his empty "calls 0"
  is not written), bounty lines follow any elimination, and an all-in raise is the whole stack
  going in, the part nobody can call coming back as an uncalled bet. Hands with a straddle, and
  hands in which a seat never acts, are refused in both modes.
- HRC numbers hands from the clock and stamps them with the current time; `--first-hand`,
  `--tournament` and `--date` fix those, and `--rng-state a,b,c,d` the generator of the first
  file, which makes a run repeatable.
- `--from DECISION` (its path, or its position among the decisions) is HRC's filter "Before /
  After Selected Sequence": only hands that get to that decision. Every hand is written from its
  beginning, with the actions that lead there; the hole cards are drawn from the ranges with
  which the players arrive (`McRunner.m1950_a`: by hand class, from the strategies on the way).
  As in HRC's dialog the decision must be on the first street of the calculation or directly
  follow a decision of that street. HRC's "before the selected action" starts at the decision
  the action belongs to and "after" at the decision behind it; `--from` names the decision
  either way.
- `--board As9c7h` (three to five cards) is the dialog's "Board": every hand has these cards and
  the rest is dealt. The hole cards then come from the ranges per combo that reach the starting
  decision on that board (`ReachRanges`, `McRunner.m1955_b`), also when the hands start at the
  first decision, where that only removes the hands the board blocks.
- A postflop calculation is always played on its own board with its ranges; `--board` may add
  the turn or river. The histories begin with the actions before the calculation's street.
- `--threads N` (`threads`; default 0 = all cores): every file has its own generator
  (`Rng::for_worker(seed, file)`) and its hand numbers follow from its position, so the threads
  play, write and compress whole files, and the archive holds the same files with the same text
  for every number of threads. Hands that fit one file gain nothing.

Checked with `re/harness/compare_selfplay.py`: HRC's own classes load the same `.hrcz`, deal from
the same generator state (through the `McRunner` and range sampler `C_et` makes for the node and
the board) and write with `nX`/`nY` (`run_selfplay.sh`, `SelfPlayHarness.java`), and
the text must be equal character for character. It is for 96 random calculations (`--fuzz`: 2 to
6 players, chip EV with and without rake, ICM, knockout and progressive bounties, all ante types,
dead small blind, all tree kinds with and without postflop play), 300 hands each, 28,800 in all,
and for hands with HRC's precomputed abstractions and with a locked range. In 8 further
calculations a player is all-in from the ante and never acts; HRC's writer fails on the first
such hand and so does the port. Hands from a later decision, on a board and from postflop
calculations (`--fuzz-from`: random whole hands and calculations from flop, turn and river,
a random eligible decision, a random board or none): 165 calculations, 33,000 hands, all equal;
in 10 more both sides refuse (a board too short for the decision, a seat that never acts).
The same for hands with HRC's precomputed abstractions, with frequency-locked decisions and
with 8 and 9 players. `crates/theta-api/tests/selfplay.rs` replays six samples, two from files
HRC saved. `crates/theta-preflop/tests/writer_fixed.rs` writes one made-up hand per fixed slip in both
modes, and `crates/theta-api/tests/selfplay_fixed.rs` reads 900 fixed-mode hands back with the
port's PokerStars reader (stacks and actions) and checks their books: what each player puts in
adds up to the pot, the pots of the showdown are those of the summary, and what is collected is
the pot less the rake.

## Line statistics

`theta line-stats hand.hrcz --node DECISION` (operation `line_stats`) is the "Line EV Sampling" tab
of HRC's node dialog (`C_V_`): hands that reach a decision are dealt and played out by the solved
strategies, and the panel shows, for each action of the decision, how often it is taken and what
a player ends with (mean, lowest, highest, standard deviation), and below that statistics of the
lines played.

    theta line-stats hand.hrcz --node 'R250, C' --board As9c7h --hands 200000 [--player 1] [--scope 2]

- The decision's player takes each action as often as the strategy says; from there everybody
  follows the tree. The hole cards come from the ranges that reach the decision: by hand class
  for a decision before the flop, per combo on the board for one after it, which therefore needs
  `--board` with at least the cards of its street (a postflop calculation has its own). A board
  given for a decision before the flop only restricts the run-outs.
- Results are in the hand's display unit (big blinds; percent of table equity, or with
  `--display regular_prizes` of the prizes; `--display base` for chips or prize money).
- The text is HRC's panel for one player (`--player`, a seat counted from 0; default: the one to
  act) and one scope (`--scope N`: only hands in which action N was taken). The JSON has
  everything at once: `results` per player, and per action its share, results and `stats`.
- PFR counts hands with a raise by the player before the flop and VPIP those with a raise or
  call before the flop, both over the hands in which he had a decision before the flop (NaN in
  a postflop calculation). WTSD is "went to showdown when he saw the flop": a player saw the
  flop when he did not fold before it and at least two players were left (all-in players and
  players without a decision count), and went to showdown when he never folded and at least two
  players were left at the end. Every action, the sampled decision's too, is drawn by the running
  sum of the strategy. These are the usual definitions; HRC's own (it labels the statistics
  experimental) are kept in HRC mode, see "HRC bugs fixed". AF is raises over calls after the
  flop and AFq the share of streets seen with a raise. CBet, Fold CBet, Check-Raise, Donk and Probe are counted per street by the rules in
  `mc/linestats.rs` (`LineStatsCollector`, `PlayerLineStats`, `FrequencyCounter`). Mean and
  deviation follow Commons Math's `SummaryStatistics` step for step.
- HRC samples on all cores until stopped. `--threads N` (`threads`; 0 = all cores, default 1)
  samples on N threads, each with its own random stream derived from the seed
  (`Rng::for_worker(seed, thread)`): hand `i` belongs to stream `i mod N` and the counters are
  summed, so a seed and a number of threads give one result, however the run is cut into parts.
  One thread is the run that is compared with HRC. `"hands": 0` samples until stopped.
- As a job (`/api/jobs/line_stats`, `theta_api::control`) it reports progress with the result so far
  (`partial`) and stops on cancel with what it has (`cancelled: true`); `bunching` does the same.
  Started with a `session` name it can be paused and resumed like HRC's panel:
  `line_stats_control` with `{"session", "action": "pause" | "resume" | "stop" | "ping"}`. The
  paused job keeps its counters and generators, reports them (`paused: true`, `partial`), and
  goes on from there: paused and resumed, a run deals the hands of an uninterrupted one. A
  sampling that is paused or has no end stops by itself when its session is not heard from for
  five minutes (the GUI pings), so that a closed browser window leaves nothing running.

Checked with `re/harness/compare_linestats.py`: `LineStatsHarness.java` repeats the panel's
set-up, worker loop and text on HRC's own counters, range sampler, `ReachRanges` and nodes, on one
thread from a fixed generator state, and the text must be equal for every player and every scope.
60 random cases (`--fuzz`: whole hands with 2 to 4 players and postflop calculations from flop, turn and river, chip EV with and without rake, ICM and knockouts, a random decision anywhere in the tree, with and without board cards, both display units), 1500 hands each, 569 texts: all equal. So are hands with HRC's precomputed abstractions and with frequency-locked decisions.
`crates/theta-api/tests/linestats.rs` replays two samples, one on a file HRC saved;
`crates/theta-preflop/tests/linestats_fixed.rs` checks the fixed definitions on made-up lines.

## Bunching

(For the bunching effect inside postflop solves, see `postflop_solve`'s `bunching` argument: docs/USAGE.md section 9
and crates/theta-postflop/README.md.)

`theta bunching hand.hrcz --node DECISION [--action N]` (operation `bunching`) is the "Bunching" tab of
HRC's node dialog (`BunchingPanel`, `S`): what the actions before the flop say about the cards
left in the deck. For the line of actions that leads to a node, hands are dealt to the players in
the order they act, and a sample goes on only while each action is one the solved strategy takes
with the hand dealt (with the strategy's frequency). Per action the table shows the range (the
share of hands the player continues with), how many of the samples that got there matched, how
many of all samples passed, and the number of unknown cards; for the samples that passed, the
unknown cards are counted by rank. The unknown cards are the deck left after every player is
dealt a hand (`52 - 2 x players` at every row; the hands of players who have not acted yet are
random), as the real deck is dealt. HRC deals a player's hand only when he first acts, so its
unknown cards are those not held by a player who has acted, which includes the cards of the
players still to act; HRC mode does the same ("HRC bugs fixed").

    theta bunching hand.hrcz --node 3 --action 1 --samples 1000000 [--seed 1]

- `--node` names a decision and `--action` one of its actions; HRC opens the panel on an action,
  which is the node below it. As in HRC the node must be below a decision before the flop.
- The JSON has per action `tested`, `passed`, `remaining` (average unknown cards per rank, deuce
  first), `density` (`[k][rank]`: how often at least `k` cards of the rank are unknown, HRC's
  second chart) and the same for a deck without bunching (`baseline_remaining`,
  `baseline_density`). The text is the panel's table, and the ranks after the last action.
- HRC's button draws 9,999,999 samples per press on the calling thread; the port draws
  `--samples`, with `--threads N` (0 = all cores, default 1) on N threads as `line-stats` does:
  a random stream per thread, sample `i` to stream `i mod N`, the counters summed. HRC's sample counter ("Samples Passed" of the first row) ends one above the
  samples drawn, and so does the port's in HRC mode; fixed, it is the number of samples drawn.

Checked with `re/harness/compare_bunching.py`: `BunchingHarness.java` repeats the panel's set-up
and loop on HRC's dealer, counters (`BunchingCounters`) and label provider (`BunchingLabelProvider`) from a fixed generator
state, and the table's text, the counters and every chart value must be equal bit for bit. 72
random hands (2 to 6 players, all equity models and tree kinds of `compare_selfplay.py`), four
nodes each, 1 to 20,000 samples: 252 panels identical, 24 refused by both (the root, or a node
below a decision after the flop). The reference for a deck without bunching uses logarithms that
HRC takes from Commons Math's `FastMath` and the port from Java's `Math.log`; no difference was
seen. `crates/theta-api/tests/bunching.rs` replays six panels; `bunching_fixed.rs` checks the fixed
deal and counter.

## Several threads

HRC seeds its worker threads randomly, so nothing that runs on several threads can be compared
with it number for number. What runs on several threads here is compared with the port's own
one-thread run, which is the one that is compared with HRC.

**Monte Carlo solves** (`nash`, `load`, `subtree_from` with `threads` other than 1). The threads
update the same regrets without a lock, as HRC's do, each from its own generator
(`Rng::for_worker(seed, thread)`), so a run depends on how they interleave and is not
repeatable. `re/harness/compare_threads.py [--threads N] [--runs K] [--scale S]` solves each of
three hands K times with one thread and K times with N, every run from its own seed and for the
same number of deals, and compares between the two groups every player's EV and the frequency
of every action at the decisions that at least 2% of the deals reach. Two solves from different
seeds differ by sampling noise whatever the number of threads (at six million deals a push
frequency of the push-or-fold hand still moves by about one percentage point from seed to
seed); the spread within a group measures that noise. Per quantity the difference of the group
means is divided by its standard error (Welch's t); a hand is summed up by the largest |t| (one
quantity far off) and by the mean of t squared (many a little off), and each gets a p-value that
assumes nothing about the quantities: the share of 2000 random splits of the 2K runs into two
groups that give a statistic at least as large. **Tolerance: a hand is within noise when both
p-values are at least 0.01.**

Measured with 11 threads against 1 (differences are 11 threads minus 1; frequencies in
percentage points):

| Hand | Runs per group, deals | Quantities | EV: largest difference over the players | Action frequencies: root mean square difference (standard error of one difference) | Largest frequency difference (its standard error) | Largest \|t\|, p | Mean t squared, p |
|---|---|---|---|---|---|---|---|
| Push or fold, 4 players, ICM | 24, 6,000,000 | 22 | +0.0021 ± 0.0015 % of the prizes | 0.28 (0.21) | 0.79 (0.42) | 1.88, 0.51 | 1.00, 0.45 |
| Simple tree with betting after the flop, heads-up, 1024 buckets | 8, 3,000,000 | 249 | 0.0014 ± 0.0021 big blinds | 0.95 (0.94) | 3.23 (1.66) | 2.98, 0.90 | 1.21, 0.38 |
| Postflop calculation on a flop, heads-up | 8, 3,000,000 | 117 | 0.0019 ± 0.0027 big blinds | 0.38 (0.38) | 1.57 (1.08) | 2.36, 0.93 | 1.05, 0.58 |

All three are within noise. One thing came close and is told here because it shows what eight
runs can do: with 8 runs per group the push-or-fold hand had a largest |t| of 3.45, at the
small blind's push after two folds (1.3 points lower with 11 threads; p = 0.06, and 0.21 for
the mean of t squared), twice in a row with the same eight one-thread seeds. With 24 runs per
group the difference at that action is 0.02 ± 0.31 points: the first eight one-thread seeds
lie high by chance (50.5% against 49.1% for the next sixteen). The table has the 24-run
comparison for that hand.

**Line EV Sampling and Bunching** (`threads` of `line_stats`, `bunching`): every thread has its
own random stream, sample `i` belongs to stream `i mod threads` and the counters are summed, so
a seed and a number of threads give one result. `crates/theta-api/tests/threads.rs` compares 2
and 5 threads with 1 (300,000 hands at four decisions, 3,000,000 bunching samples): every
action's share and every player's mean result per action within 4.5 standard errors (largest
seen: 1.80), the matched share of every action of a bunching line likewise (largest 1.74), the
cards left per rank within 0.004. **Hand histories** are the same text for every number of
threads (same test).

Speed, by `cargo test --release -p theta-api --test threads -- --ignored --nocapture speed` (the
sampling alone, best of three; an 11-core machine, 5 fast cores and 6 slow ones, that was doing
other work at the time, so the factors are a lower bound):

| | 1 thread | 2 | 4 | 11 |
|---|---|---|---|---|
| `line_stats`, 3 players, decision before the flop (hands per second) | 2.9 million | 4.0 million (x1.4) | 11.2 million (x3.8) | 18.5 million (x6.4) |
| `line_stats`, heads-up tree with betting after the flop | 5.6 million | 11.1 million (x2.0) | 22.2 million (x4.0) | 40.1 million (x7.2) |
| `bunching` (samples per second) | 52.6 million | 105 million (x2.0) | 210 million (x4.0) | 348 million (x6.6) |
| `hand_histories`, 160,000 hands in files of 5000 into an archive | 2.41 s | 1.61 s (x1.5) | 0.75 s (x3.2) | 0.44 s (x5.5) |

The threads share nothing they write (the processor time of a run is the same for every number
of threads). They are started anew for every part of a watched sampling, so with several
threads a part lasts about a twentieth of a second; how a run is cut into parts changes nothing
in what it samples. Hand histories gain only across files: hands that fit one file are played
on one thread.
