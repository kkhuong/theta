> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Known bugs and differences

What is known to be wrong or missing ("Bugs and gaps in the port"), what differs from HRC on
purpose, where theta copes with what HRC cannot, and what was not verified. "HRC" below is version
4.1.0 as decompiled.

Where HRC 4.1.0 has a bug of its own, Theta does it right ("HRC bugs fixed"). HRC's files are read and written all the same, and a file made by HRC
goes on. A recorded result that differs from HRC's names its entry here (`differs_from_hrc`).

## Bugs and gaps in the port

What theta does wrong or lacks. The rest of this section is differences from HRC that do no harm, and cases where theta gives a clear answer or error where HRC fails.

- **`tree_preview`** has no memory figures and none of the page's messages about them or
  about the node limit of HRC Classic. Its `counts` are HRC's "Tree Statistics", the nodes of
  the tree the engine builds; its `decisions` are the nodes of the preview, of which there can
  be more (`preview_decisions`): see "Operations behind the interface". Run as a job and cancelled, it stops a Future Game
  Simulation that is under way (`theta_preflop::fgs::stop_for_now`) and fails with "the equity
  calculation was stopped"; HRC's "Calculating Equity Model" job is cancelled the same way.
  No other operation stops its equity model.
- **`change_abstraction` and `add_postflop_data`** work on a file and report numbers of
  stored values, not HRC's memory estimates; HRC's memory checks before them are not ported.
  `rename_hand` renames the file (in HRC the name belongs to the editor tab and the file
  keeps its name until saved elsewhere).
- **Stopping a run** takes effect between chunks of deals (25,000, or `ci_interval`), not at
  once. A run without a target that is watched (a progress function or a cancel flag) is sampled
  in such chunks instead of in one go: on one thread the strategies are the same with `runouts` 1 and the summed
  EVs can differ in their last digits; the extra boards of more `runouts` are drawn anew for every chunk, and on several threads every chunk seeds its workers anew.
  Without a watcher nothing changes. Stopped while a tree is built, the equity tables are made
  or a file is read, an operation fails with `stopped before there was a result` (see "Server
  and GUI"); the checks are every few hundred nodes, and between the end nodes of a tree, so one
  valuation of an end node (the ICM of a large field) is finished first; a Future Game
  Simulation stops at its next simulated hand, on every thread. Not stopped: the loading of the precomputed abstractions and of the three-way equity
  table (once per process), the writing of a save file, and the making of the result after a
  sampling or after iterations, which is all there is of them. `tree_preview`, `hand_config` and
  the exports do not look at the flag while they build their trees.
- **Tree size.** `estimate_only` gives up on a tree of more than `estimate_limit` nodes, a
  hundred million unless the call says otherwise; HRC keeps counting, which is
  `"estimate_limit": 0` (`--estimate-limit 0`; a million nodes take about a second, and a job
  that is cancelled stops the walk). The estimate is in bytes of HRC's JVM, not of this program
  (`allocated_bytes`). What HRC does with it is not ported: the "HRC available" figure and the
  warnings of the tree page (they compare with the JVM's heap), the same check before a hand is
  duplicated, and the previews of the dialogs that change a solved hand's abstractions
  (`i`) or convert its postflop stores (`eE`). With the stand-in abstraction `classes` every
  street counts 169 buckets, which no HRC abstraction has.
- **Plots return the series only**, not the ranges HRC shows when a marker line is moved over a
  plot (the range at that width, the best response to it). `range_vs_hands` lists the hands in
  the order given (HRC: pairs, then suited, then offsuit hands). A plot that cannot be made
  (the first action of a decision, a spot with one player, a best response at a decision off
  the range's line, where HRC's job dies of a null pointer) fails the call.
- **A complete save is always read as HRC's editor reads it.** HRC can also open a `.hrcz` in
  its viewer ("View hand"), and its JSON export then behaves as on a viewer save (the node
  filter lets decisions pass where the editor's fails). The port has no such mode.
- **Tree scripts:** `Math.pow`, `Math.exp` and `Math.log` give Java's results, but the `**`
  operator and the other `Math` functions use the platform's maths library and may differ
  from HRC in the last bit. Lists reach the script as ordinary arrays (HRC: Java arrays whose
  `push` fails). There are no `load` and `Graal` globals. Scripts are limited to 10 s per call
  and 256 MB; HRC has no limit.
- **Hand histories, character set.** HRC detects the encoding with ICU; `theta import` reads
  UTF-8, UTF-16 with a byte-order mark, and otherwise Windows-1252.
- **The range parser** is a faithful port and so ignores much of what it cannot read instead of
  rejecting it; what it ignored is reported as `range_warnings` (see "Not ported" above the hand
  histories), not refused. A solve refuses such a range (`range_warn::unread`): solving without the hand would answer another question without a word.
- **Structures and saved ranges, JSON reading.** HRC reads these files with Gson in lenient
  mode; the port wants strict JSON. A number given as a string must be plain decimal (`"NaN"`,
  hexadecimal and the like are refused), a name given as a number is rewritten (`1.50` becomes
  `1.5`), a `null` list of folders, structures or ranges is an empty list (HRC fails later), and
  of two equal keys the last one counts (Gson refuses a place given twice in `prizes`).
- **Last-bit dependence on the maths library.** MTT ICM and FGS decide ties on the last bit of
  `exp`, `pow` and `ln`. The port pins `libm` 0.2.16 and carries its own `ln` to match Java;
  another `libm` version would silently change a few results.

## Differences from HRC

Deliberate or harmless: other formats, orders, rounding in the last digits, or what theta returns where HRC shows nothing.

- **A run of a live Monte Carlo session that fails leaves nothing behind.** A run with parts after
  its first sampling (locks, an added or solved branch, steps) keeps the hand as its save file
  would hold it, in memory, before it starts; if a later part fails, the hand goes back to that,
  is not counted as changed, and a working file written during the run is written again from
  it. That copy costs as much memory as the hand while the run lasts; a plain run (the GUI's
  Run, iterations or a target only) takes none, and can fail only after it was stopped (its deals
  stay, as with Stop) or in its report. `load` with `save` writes nothing when it fails, as before.
- **Tree settings given as null.** A size text that is null (`sizes_open_sb`, an entry of
  `postflop_flop_bet`, ..) is handled as in HRC's scripts: `preflop_sizes` entries mean all-in,
  the 3-bet and street sizes fall back, and where a script would pass null on to
  `sizingsPreflop`/`sizingsPostflop` the tree build fails once a decision needs that size, with
  an error naming the setting (HRC: "Sizing format issue for: null", or a `TypeError`). The
  other settings differ: a number, flag or list given as null is refused when the arguments
  are read, also where HRC would build a tree (its scripts take a null number for 0 and a
  null flag for false, and fail on a null list only when a decision indexes it).
- **Range filling: the share is a single-precision number**, as in HRC, so "6 of 1326 combos"
  can come out a hair above AA and HRC's percent field then gives KK a weight around 1e-7 (Theta's snaps such a
  share to the whole classes, "Range sampler and percent field").
- **Sampled EV with `lock_after` or `steps`.** The port adds the EV sums of the deals before and
  after the locks, and of each `iterate` step, in parts; the total differs from HRC's in the last
  digits (about 1e-7 relative at most). Strategies are identical.
- **Save files written by the port** carry HRC's `treeconfig` for the `simple` and `general`
  trees with the postflop configuration (and `"basic"` for push/fold), but `"scripted"` for a
  tree script and for push/fold before the flop with betting after it, which HRC's pages
  cannot describe; HRC's setup dialog does not come up pre-filled for those. The prizes of
  the equity model are written one per place, not as the steps HRC's wizard writes, and the
  members of an object are not in the order of HRC's hash maps; HRC reads either.
- **`hand_config`.** A postflop configuration in the file of an enumerated hand is left out
  (HRC writes the one its page last had). A preflop sizing of blanks only is an error (HRC
  builds a tree without that size). Settings HRC's dialog would refuse (an all-in threshold
  above 100, a negative low SPR, ..) are accepted as the scripts accept them; the schema only
  states the dialog's rule.
- **`mtt_stacks`.** The stacks can differ from HRC's in the last bits (see "Operations behind
  the interface"). "Randomize" draws from the port's own seeded generator; HRC's is seeded
  from the clock. Giving both `total_chips` and `average` is an error (in the dialog the one
  typed last wins).
- **Ranges of a postflop calculation given by hand** (`nash` with `subtree`) are written to the
  settings with 5 decimals and solved from that text. `subtree_from` writes them as HRC's
  wizard does, rounded to 1 to 5 digits (default 2).
- **Weights in `subtree_from` ranges** are formatted like Java's `%.2f`: the shortest decimal
  form of the number, rounded half up. Java takes its digits from an older routine that in rare
  cases is not the shortest form; a weight exactly on such a case could differ in its last digit.
- **`target_ci` is checked by deal count or by the clock, never both.** HRC estimates its
  indicator when 15 seconds have passed (or 50 times what the last estimate took, if that is
  more) and a worker happens to report; with `ci_interval` 0 the port estimates after the first
  chunk of 25,000 deals that ends that long after the last estimate, so the two stop at slightly
  different moments. HRC has no upper limit on the deals; here `iterations` is one.
- **Time left.** The formula is HRC's; what goes into it is the port's own run, so the two
  programs would not show the same times for the same hand. With `ci_interval` the estimates
  come every so many deals instead of every 15 seconds, which the formula takes as it comes.
  `time_left_ms` is 0 when the expected moment has passed (HRC then shows `<1min`, as does
  `eta`). The port reads the clock once per look at the indicator, HRC several times: a
  millisecond passing in between shifts HRC's numbers by that much. A run without a target has
  no time left, as in HRC.
- **Each estimate of the convergence indicator alters the run a little**, in HRC and here: it
  brings the nodes' stored update counters up to date, which the next deals read. A run with
  estimates is therefore not the run without them.
- **`solve_branch`** on a line that is hardly taken: where HRC's dialog asks whether to go on (a
  player reaches the decision with less than 0.5% of every hand) the port samples and returns
  the question as a warning; where HRC says "never reached" and does nothing (a player's reach
  over all hands is below 0.0001) the port returns that text as an error. The seats in both are
  named as the operations name them.
- **`steps` replays a session.** `steps` repeats what was done to a hand from its first
  run on in every call; HRC keeps the hand in memory, and so does a live session of the server
  (`/api/live`), which does further steps to the solver it keeps (a Monte Carlo session as if
  through its working file: see "Server and GUI"). The enumerated engine and a seeded Monte
  Carlo run on one thread repeat exactly; a run on several threads does not.
- **`detail` gives the first action of a decision EVs too** (`ev` all 0, `ev_vs_best` against the
  other actions); HRC's range view has no EV modes for the first action of a decision of the
  enumerated engine. At a decision with a single action `ev_vs_best` is HRC's
  `Double.MAX_VALUE` (there is no other action), or `null` once a display unit scales it.
- **`ev_graph` returns its series also where HRC's Quick Graph stays empty.** HRC starts the
  upper limit of the value axis at `Double.MIN_VALUE`, the smallest positive number, so when no
  hand and no cumulative value is above zero nothing sets it and HRC clears the graph;
  `hrc_shows` is then false and the axis range is that of the values.
- **`filter_by_edge` and `ev_graph` with a display unit** divide the EVs by `factor` to get back
  the engine's values, which can differ from them in the last bit; an EV exactly at the edge
  could then fall on the other side. Without `display` they are exact.
- **Prune and the check that may be folded.** HRC decides when a decision is first sampled
  whether its second action is a check that leads to another decision (it then tries the fold
  once in a hundred deals), and keeps the answer when a prune puts another node behind that
  action. The port keeps it if the call sampled deals before the prune and looks again
  otherwise, which is what HRC does after saving and loading; HRC's own answer depends on
  whether that one decision was sampled since the hand was opened. Pruning one of two actions
  of the first decision when the other ends the hand is refused (HRC does nothing, silently).
- **Operations on a saved hand** take it from its file, or from the hand a live session holds
  (`"path": "live:<id>"`, see "Server and GUI"). `hand_histories` and `line_stats` need a complete file (`.hrcz`); HRC does not offer them on
  a hand opened in its viewer either (`CreatehandhistoriesHandler` wants the editor of a
  calculation, the "Line EV Sampling" tab a node of one). `subtree_from`, `bunching`,
  `json_export`, `pio_export` and the range export (`export` of `load`) also run on a viewer
  save, as HRC's wizard, "Bunching" tab, export dialogs and range view do.
- **Viewer saves of the port** number the nodes as HRC does but write them in id order; HRC
  writes them in hash-map order. Each program reads the other's files.
- **JSON export.** The node filter needs the overall action frequencies of a decision after the
  flop; for a node whose store keeps none HRC fails (a null array) and the port returns an error
  naming the cure (`threshold` 0). A preflop node whose store keeps no EVs (types 25 and 27)
  fails in HRC and is an error here. The equities before the hand are those of the save file
  (`eqpre`), as in HRC after loading. In a viewer save, wherever HRC ends in a
  `NullPointerException` for want of a strategy the port returns an error. For a hand of the
  enumerated engine the `treeconfig` of `settings.json` holds the mode only (`basic` for push
  or fold, else `scripted`), where HRC keeps its tree page's settings, and `maxactive` is the
  number given to `nash` (HRC: always 3).
- **Bunching runs for a given number of samples** from a seed, on one thread unless `threads`
  says otherwise; HRC's button draws 9,999,999 per
  press with a randomly seeded generator on one thread. The reference values for a deck without bunching take
  logarithms from Java's `Math.log`, HRC's from Commons Math's `FastMath`, which may differ in
  the last bit (not seen in 252 panels).
- **Hand histories, dates.** 888 hands without a date have none (HRC stamps them with the
  import time).
- **Hand histories, XML.** The JDK cuts text nodes at its 8192-character buffer and the port
  does not; this could only matter for very long multi-line text nodes.
- **Line statistics on several threads** (`threads` other than 1) cannot be compared with HRC,
  whose threads are seeded randomly; they are compared with the one-thread run, which is (see
  "Several threads"). The sums of the threads are combined, not replayed in order, so mean and
  deviation are not Commons Math's to the last bit there. A hand in which a player acts again
  after checking before the flop would
  make HRC's counter fail (index -1); the port skips that one count. No tree here has such a line.
- **Export, frequencies in HRC's locale.** The percentages in the HTML table come from a
  `DecimalFormat` without a locale, so HRC writes them in the system's; the port writes them
  as an English system does. The harness runs HRC with `-Duser.language=en`.
- **`%.2f` far from everyday numbers.** Java rounds the digits of its older
  double-to-decimal routine; the port rounds the shortest digits, which are the same except
  for rare doubles where that routine gives one digit more. No such case in 127,600 compared.
- **Seat names.** The operations name seats `UTG, UTG+1, .., LJ, HJ, CO, BU, SB, BB`; HRC's
  names (`UTG, EP1, EP2, MP1, MP2, HJ, ..`) are in `theta_cards::positions::hrc_names` and
  not used by the operations.

## Where theta handles what HRC cannot, and additions

Inputs on which HRC crashes, hangs or silently goes wrong and theta returns a result or an error that names the cause, and features HRC does not have. Not bugs; listed so that a comparison with HRC knows to expect them.

- **Bet caps (port only).** `max_bet`, `max_bet_total`, `max_raises_per_street`,
  `bet_increment` and `min_bet` ("Cash games with bet caps") are not in HRC. A hand's settings
  keep them among the betting setup settings, which HRC reads without them; nothing changes
  where they are not given.
- **Amounts finer than a hundredth of a chip.** HRC counts whole hundredths. Theta counts a hand whose amounts need more (big
  blind 1, ante 0.125), or whose big blind needs it (every hand typed in big blinds: USAGE.md, Conventions), in 100 or 10,000 times finer units and keeps every answer in the caller's chips; its saves hold the
  same hand in larger chips with the theta-only key `handdata.chipScale`. HRC does not know the key: it opens such an `.hrcz` as the hand in the larger chips
  (big blind 100 for 1), with every amount and chip EV that many times larger; strategies and prize values are the same.
- **Odd chips of a split pot.** HRC gives all that a pot does not divide into to one of the tied players, the one who put in least. Theta gives one unit each
  (what the hand is counted in, at most 0.001bb), from the worst position on: small blind first, button last, heads-up the big blind first.
- **Pio export.** HRC asks before it exports an FGS hand with ICM values or a raked hand with
  unraked ones; the port does it and reports `replaced_model`. Selecting the root is an error
  (HRC selects actions, never the root; its code would fail there). A pot below a tenth of a
  chip is an error (HRC's loop over bet sizes would not end). Should two different final
  states leave the first player the same stack, the port lists them in the order found and
  HRC in hash order; no such case in 1,453 exports. On a postflop calculation HRC's handler
  fails with a `NullPointerException` before it gets to its message; the port returns the message.
- **`equity` ignores negative range weights** (HRC's test is "above zero") and, for ranges
  that cannot be dealt against each other, returns an error where HRC shows NaN.
- **Locks after the flop in a whole-hand Monte Carlo solve** are the port's own (see "Monte
  Carlo engine", "Locks after the flop of a whole hand"): HRC accepts the lock and samples with
  it but throws when it displays the node. The strategy the port shows there has no
  counterpart in HRC; a file with such locks loads in HRC, which cannot display those nodes.
- **Range locks in a postflop calculation** are the port's own (see "Monte Carlo engine",
  "Range locks in a postflop calculation"): HRC's range editor locks by hand class, which these per-hand nodes do not have.
  Its loader reads a file with them and samples on identically.
- **`library_edit`.** A drop whose target is itself among the dragged nodes, with other
  nodes after it, is refused: HRC replaces the target by its copy and then fails on the next
  node, half way through. Pasting text that is not JSON is an error (HRC ignores it). A
  structure without a name cannot be moved or imported (HRC throws). HRC's "Export Selected
  Structures" writes the first selected node only, and so does `export` without `name`; with
  a `name` every selected structure is put under a folder of that name, as its range export
  does (an addition).
- **A player without a range** in a postflop calculation gets any two cards; HRC requires a
  non-empty range for every player, folded ones included, and fails otherwise.
- **Ranges that can never be dealt together:** the port reports an error at setup; HRC retries
  until cancelled.
- **Bubble factors.** The text table of `theta bubble` is the port's own (HRC shows a grid,
  `BubbleFactorsDialog`); the dialog's CSV and JSON texts are `bubble_export`. Where a factor
  or a stack in big blinds is not finite, HRC's JSON copy fails and the port returns an error.
- **Card abstractions:** an unknown abstraction id is an error when the abstractions are
  built (HRC fails later); HRC's licence gate on abstractions above 256 buckets is not ported.
- **A board of more than five cards** in the settings of a postflop calculation is refused.
  HRC's board parser (`Cards.m1766_a`) reads it, one more entry per card, but HRC cannot run
  such a calculation either: its dealing takes flop, turn and river and ignores the rest, the
  ranges lose every hand that holds any of the cards, and then loading fails with
  `IllegalStateException: Unexpected number of buckets` when that changed a stored bucket
  count, or else the first deal fails in the abstraction's lookup (`IllegalArgumentException`;
  both seen with HRC's loader on a river calculation given a sixth card, `strict` abstraction).
  For boards of up to five cards the two parsers agree (`compare_parse.py`, below).
- **The older save layout** (`index.dat`, see "Save files"): files in it are made by rewriting
  the index of current ones, as HRC 4.1.0 does not write it. HRC's reader of this layout
  (`LegacyIndexedSaveReader`) casts every node to a decision and so fails on each end of a hand
  (`ClassCastException`), and reads whatever is at a node's data offset; the port reads ends too
  and gives a node data only when the record at its offset names it.
- **Hand histories, missing fields.** A hand without tournament or date keeps the field empty
  (HRC's import dies); a Merge player without a nickname is rejected (HRC carries a null name).
- **Structures, where HRC throws.** A structure whose first entry is a prize of 0, places that
  start below 1 or after the first, a folder without a name on the way of a save, a name with
  no part of two characters: HRC throws (often a `NullPointerException`); the port returns an
  error naming the cause.
- **Export.** For a hand of the enumerated engine the first action of a decision cannot be
  exported: HRC gives such a range no EVs (`NashActionRange.m221_a`), and both of its exports
  then fail with a `NullPointerException` (run on such a range: `ExportHarness`,
  `{"op":"firstaction"}`). The port returns an error.
- **Export of a decision after the flop** (Monte Carlo hands) is the port's own, per combo on
  the board, see "Structures, ranges and exports". HRC's export writes the first 169 buckets of
  such a node under the names of the 169 hand classes, or fails if the node has fewer; that is
  not reproduced. A preflop node whose store keeps no weights (types 25 and 27) has no EVs: HRC
  fails with a `NullPointerException`, the port returns an error.
- **Hand histories from a decision some player never reaches.** With a board given, HRC finds no
  range sampler and silently deals any two cards to everybody; without a board it fails. The
  port refuses both. A board with fewer cards than the starting decision's street needs fails in
  HRC (array index) and is refused here.

## Not verified against HRC

- The zip container of the JSON export (HRC writes it with Commons Compress on several threads;
  the entries' names, order and texts are compared), and the export's `settings.json` for a
  hand that was changed after loading (HRC writes the settings in memory, the port the file's).

- `PioexportHandler`, `JsonExportDialog` and the range editor's listeners cannot be loaded
  headlessly; the harness repeats their lines on HRC's classes. The classes they run on are
  HRC's own (`McDecisionNode`, `NashCalculation`, `ViewerHandEditorInput` with its
  `SavedDecisionNode`s).
- The range export of a decision after the flop: it is the port's own layout and has no
  counterpart in HRC; its numbers are checked against the JSON export.
- The JSON and Pio exports of a viewer save without abstraction settings (a hand solved with
  the port's stand-in abstraction, which HRC does not write): HRC's viewer would have no
  abstraction at all there; harness and port take the hand classes, as for the complete save.
- The `settings.json` of the JSON export of an enumerated hand as HRC's wizard fills it (its
  pages do not run headlessly): the harness builds the hand from the port's settings, so that
  `handdata` and `eqmodel` are checked by what HRC solves from them, `treeconfig` is not.
- `detail` at the decisions of a postflop calculation: the per-hand reach, frequencies and EVs
  come from the code the JSON export is verified with, but `combos` and `reached` were not
  compared. `display` with `regular_prizes` or `base`, `stack_info` (the lines of the stack
  tooltip in `PlayersOutlinePage` were not run) and the edge of a frequency lock in a display unit: the unit
  factors are the verified ones of `theta_library::units`, the conversions themselves were
  compared for big blinds and table equity only.
- Runs on more than one thread (HRC seeds its threads randomly; only single-thread runs from a
  fixed generator state can be compared). They are compared with the port's own one-thread
  runs, statistically: see "Several threads".
- The per-hand presentation of a postflop calculation's results and `Decision::node_average`;
  the stored numbers they read are verified.
- A custom `check_nodes` policy inside a postflop calculation.
- `solve_branch` from a decision after the flop whose parent is preflop (HRC allows it only
  while every acting player still has all hands, which no real line has), and `solve_branch`
  and `add_branch` on several threads.
- `add_branch` with a tree script.
- **Tracker database import**: everything on the database side. The query texts and the
  conversion of rows equal HRC's, but no query has been run against a HEM2 or PT4 database,
  and `theta-tracker import` (the PostgreSQL client, the column types it expects, the wrapped
  query that casts HRC's columns) has only been compiled. Days in the queries are UTC days; HRC
  uses the zone of the machine. iPoker and Merge hands from a tracker go through the XML
  parsers' single-hand entry; it agrees with HRC on one whole sample file each, which is not
  how a tracker stores them.
- Written hand histories: the zip archive itself (HRC uses Commons Compress on several threads;
  only the text of the files is compared) and runs with more than one file (each file has its own
  randomly seeded generator in HRC).
- Line statistics: the JSON numbers of `line_stats` are the ones its text prints, and only the
  text is compared with HRC (to the printed digits); `--display base`; more than three players
  after the flop.
- The web GUI was used in Chrome only; the flows at 1280 px, the layout also at 1024, 800 and
  500 px. "Server and GUI" lists the flows that were
  run end to end in the browser on the last pass and what was not checked then; earlier passes
  covered the three wizard pages with every equity model, the structure picker, the stack
  generator, all four kinds of preflop betting and both kinds of postflop betting, Monte Carlo
  runs (fixed samples, CI target, subtree, both resets, cancel), enumerated runs, save in the
  three formats, rename, duplicate, the libraries and the tools. Not looked at: the desktop
  shell with a real mouse and keyboard and its bundle (a script drove it, see "Server and
  GUI"), Firefox and Safari, uploading through the browser's own file chooser (the endpoint
  is tested), hands with more than six players, and very large trees, where the tree view
  draws every open row.
- Where HRC keeps `structuredata/` and `rangesdata/` and when it writes them (`fr`, `fq` cannot
  be loaded without the Eclipse workspace); the file contents are verified.
- The `html_many` page, which HRC does not have.
- `theta-tracker databases` and `test` (HRC's "Select Database" and "Test Settings"): the texts
  sent are HRC's, the client code has only been compiled.
- `mtt_stacks` with `randomize` (HRC's sample cannot be repeated), and `rename_hand`.
- Which site writes two of the hand-history formats: Cake and CoinPoker are assigned by
  elimination, and the PokerStars-like format without a level line is unattributed.

## HRC bugs reproduced on purpose

These are HRC's own, kept so that results match.

- **Card abstractions:** a "perfect" river from a flop calculation fails with "Not implemented
  yet".
- **Tracker import** (HRC's, kept): HRC's only PT4 player lookup and site list are provided as
  query texts (`PT4_PLAYER_SEARCH`, `PT4_SITES`), without code around them.
- **Written hand histories** (HRC's, kept): hands with a straddle are refused ("Straddle HHs
  not supported yet"), as in HRC, and so is a hand in which a seat has no action at all: HRC's
  writer dies on it and no archive is written. (Writing these needs the betting engine to skip a
  player with no chips; the engine gives such a player a decision, which the trees follow.)
- **JSON export, text format** (HRC's, kept): a fold before the flop does not count as a level,
  so an open after a fold is written as far left as the first open, and its line under no
  printed parent (folds are not printed). This is how HRC's depth counts everywhere (the
  `depth` scope too), not a slip of the indentation, whose levels are otherwise one tab apart.
- **Save files keep single precision**, so a loaded hand is not exactly the hand that was
  saved, end-node equities included.

## HRC bugs fixed

HRC's own bugs that Theta does not have: what HRC does, and what Theta ("the port") does.

- **Rake on uncalled chips.** HRC rakes a bet nobody called as part of the pot (a 1000 shove
  into a fold pays rake on 1100; a shove called by a shorter stack and won pays rake on the
  whole shove). The port gives the uncalled chips back first and rakes only the contested pot
  (`betting::end_state`).
- **A new branch resets its parent decision.** HRC's "Add or Replace Action" drops the regrets,
  strategy sums and locks of the decision, although only one action changed. The port keeps
  the update counter, the bucket weights and the regrets and strategy sums (of the node and of
  every bucket) of every other action; only the new or rebuilt action starts from zero. Every
  action still there keeps its lock, the rebuilt one too: a lock says how often the decision
  takes the action, which has not changed.
- **`add_branch` on a decision with a frequency lock.** HRC builds such a node anew without its
  targets and fails at the next deal. The port does what HRC's own commands
  would (remove the frequency lock, add the action, set the lock again): every action still
  there keeps its target and edge, the rebuilt one too (how often the decision takes it has not
  changed), and an inserted action gets neither; setting the lock starts the node over, as the
  Frequency Lock command does. If the remaining targets add up to 100%, the new action is
  never taken until the lock is changed (that is what the lock asks for). Dropping the lock or
  rescaling the targets was rejected: either would silently change a constraint the user set.
  `crates/theta-api/tests/branch_frequency_lock.rs`.
- **Reach ranges remove board cards unevenly** (`lq`): HRC removes only the flop below a
  preflop decision and only the cards of the street of the player's own last decision below
  it, so the ranges of a new postflop calculation could contain hands the board blocks. The
  port removes every card of the board at the node's street from every range (of a solver and
  of a saved hand alike), so those ranges never hold a blocked hand.
- **Monte Carlo stores.** "Reset Strategies" on a full store (type 31, and the frequency-lock
  store) set its exact update counter back to the value last written into its array, losing
  the updates made since (and the edges of a frequency lock went back as far). The port brings
  the store up to date first, so the counter carries on from where it is, as for every other
  store. It does not restart from zero: the store keeps its regrets, which are weighted by that
  counter ("Reset Regret" restarts it from zero, in HRC too). Where folding is offered although
  checking is free, HRC never plays a locked fold unless nothing else is left; the port plays it
  at its locked frequency.
- **Geometric bet sizing hints.** HRC turns any hint into a size: a hint below -50% (or not a
  number) gives the minimum raise through Java's `Math.max(1.0, NaN)`, exactly -50% the all-in,
  0 and the hints in between the minimum raise. Only a positive pot fraction has a geometric
  bet, so the port refuses any other hint as an error of the tree settings ("a geometric sizing
  hint must be a positive pot fraction, not -60%"), from the basic postflop settings and from a
  script's `sizingGeometricHint` alike, and the tree is not built. Refused rather than clamped:
  a clamp would pick a size nobody asked for.
- **FGS, two players left with a moving button.** When a hand leaves only its two blinds (three-handed, the button busts), HRC
  seats them as they were, so the big blind posts the big blind twice in a row. The rules of play move the button so
  that this does not happen; the port swaps the two (`equity::next_hand_played`; also for continuation values). With a dead
  button, HRC's default, there is no difference.
- **FGS, players all-in from the blinds or the ante.** In a future hand HRC lets an all-in blind call a push with
  everything, but searches a threshold for an all-in small blind who is first in and for a player whose whole stack went
  into the ante, as if he could fold. The search mostly ends at "everything" by itself, not where folding costs nothing
  (a prize for everyone left). The port has him in with everything (`ThresholdSolver::never_fold_all_in`); equities moved by at
  most 0.05 of a 100 prize pool in the hands tried (`results/fgs_postflop_seating_2026-12-24/README.md`).
  In HRC and here, at most three players are all-in in a future hand: the all-in blinds keep their places, and a
  fourth player, put all-in by the ante, is left out and loses it.
- **Review of imported hands.** HRC reads the value of folding to a push from the wrong seat
  when the pusher is not first to act (it skips as many seats as the caller's seat number, not
  the distance between them; the same for an overcall), so the players in between count as
  absent; the port takes the seat after the hero. HRC reviews a bounty game with a moving
  button whatever the hand history says; the port follows the history. A hand in which a player
  before the hero acts again after him made HRC's review die (array index error); the port
  reviews the hero's first decision from the actions up to it, which is the decision the review
  is about.
- **Enumerated engine failures.** About 9 random hands in 100 made HRC's engine fail with
  "children outweigh the node": hands with a small blind as big as the big blind, where the
  small blind may check. HRC starts each showdown with every hand of a player who only checked
  on the way, as if his checks were forced (a walk, a closing check), but the small blind's
  check is a choice: the showdown after it held all his hands while the fold beside it held
  none, and the first pass failed. The port starts a player who checked by choice before the
  last decision like any player who chose (the first pass brings in his range). HRC has no
  answer for these hands; the results add up, converge with both algorithms to the same
  equities, and agree with the Monte Carlo engine on the same tree (`equal_blinds.rs`).
  Hands with four players all-in from the antes still fail, in HRC too ("Unsupported end node
  configuration"; the port: "a hand ending with 4 players left .. is not supported").
- **Free checks, short all-ins and check nodes `plain`** (enumerated engine; random search of 2026-12-24,
  `results/preflop_fuzz_2026-12-24`, regression tests `fuzz_findings.rs`).
  Three players all-in for a big blind or less fill a pot of three, and the big blind, who has nothing to pay, had to
  fold: now the third short stack folds instead, as with calls that are not all-in. A straddler all-in for less than
  the big blind was folded out of a pot that is checked down. Behind the button straddle of a short stack a "raise" below
  the bet was offered. With `check_nodes` `plain`, where the check is the first action, a checked pot was valued against
  every hand of the checker instead of the hands that check, and hands with equal blinds failed as below. A nodelock
  on a closing check set before the first iteration counted its hands twice.
- **Short all-ins** (both preflop engines, since 2026-12-24): by the TDA rules a player who has acted may raise again only when facing at
  least the last full raise, and the next raise is by at least that much over the largest bet. By HRC's rule an all-in is measured against the last
  full raise, so a player who called a first short all-in may raise over a second one that completes it. Trees HRC saved, with raises only its
  rule allows, open and go on as they are. `results/tda_raises_2026-12-24` says how to undo it.
- **All-ins for more than anybody can call** (both preflop engines, tree scripts, results). With 1,100 behind against 900, HRC's all-in is the whole 1,100: the 200 nobody can call are
  in the pot, in the stack-to-pot ratio and in the sizes a script works out from them, and the player has nothing left. Theta's all-in is 900: the pot is what is
  played for, and he keeps 200. He is all-in all the same (`isPlayerAllIn`, `countPlayersAllIn`, `all_in` of a result's `table`). HRC has one case where it
  says the opposite: a raise typed as just 900 is the same all-in, and HRC counts him as live. Trees, decisions and money at the end are the same under both. A
  name with any amount from 900 to 1,100 finds the action. `BettingState::is_all_in`, `Position::max_raise`.
- **A hand whose every action is nodelocked** (Monte Carlo, since 2026-12-22). HRC explores it: now and then the hand takes a random action
  (0.6 % of the deals at 20,000 visits), and the others learn against that. Now it plays its nodelock.
- **The last bit of the equity tables.** HRC's all-in tables are not always the correctly rounded quotient of the counted boards: 42 % of the three-way
  entries are one unit in the last place off. Theta's are. EVs move in their last digits. Fictitious play moves only the hands that gain most in each
  iteration; where many gain the same (everybody folds to the raise) the last bit decides which go first, and the strategies differ until they are solved
  (`fixtures/tree_3way_general_icm.json`, 15 iterations; after 10,000 the EVs are within 0.0007 of 100: results/drop_hrc_mode_2027-01-01).
- **Range sampler and percent field.** Commons RNG's guide-table sampler returns index 0
  (`2d2c`) when the generator gives exactly 0.0, whatever its weight; the port's sampler then
  gives the first index with a weight, using no other number, so every other draw is HRC's.
  The range editor's percent field means to snap a share that is a whole number of classes to
  those classes but tests `Math.abs(..) < 0`, never true; the port snaps a share within a
  millionth of all hands of a class boundary (`theta-cards/src/ranked.rs`).
- **Pio export.** From a decision where the player may check, HRC follows the fold its trees
  offer beside the check, so a limped or checked pot is refused from its last decision; the
  port follows the check. A raked chip-EV hand is exported with unraked values ("chip EV
  without rake"), but HRC computes the final stacks with the rake taken out; the port computes
  them without rake too, so the utilities are those of the model named and the postflop solver
  takes its own rake once.

None of these changes what HRC can read back from the port's save files: they change values
and rules, not the format. The "relaxed" river below is the exception: HRC cannot open a
postflop calculation the port made with it.

- **Hand histories** (theta-history's `sites`, tests `sites.rs`). The recorded imports that differ from HRC's
  (`tests/data/history/theta/`) name these entries:
  - **XML amounts**: HRC converts the action amounts of both XML formats (iPoker, Merge) twice, so they are 100 times too
    large. Theta: chips.
  - **Full Tilt antes and all-ins**: HRC reads an ante as its last digit (75 becomes 5) and takes every action with an amount
    for all-in. Theta: the whole ante, and the line's own ", and is all in".
  - **iPoker text times**: HRC reads 12:xx as 00:xx (a twelve-hour clock). Theta: 24 hours.
  - **Dead small blind**: in PokerStars' format and PartyPoker's "Trny:" format HRC orders from the button whatever was posted.
    Theta: with a big blind posted and no small blind (three players or more), `skip_sb` is set and the big blind acts last.
  - **Lines of unknown names**: a line that looks like an action of somebody not at the table (chat does) rejects the hand in HRC,
    and in CoinPoker's format is the first player's action. Theta skips the line.
  - **An unexpected iPoker XML hand**: one that is well-formed but, say, names an unknown player ends HRC's import of the whole
    file. Theta rejects that hand with its reason (`unexpected hand, skipped: ..`) and reads the rest.
  - **Raises that print the chips added**: 888 ("raises [x]") and PartyPoker's "Trny:" format ("raises [x]", "is all-In  [x]");
    HRC takes them for street totals, which a raise's amount is everywhere else. Theta: the street total, blind posts included, and
    an all-in for no more than the bet faced is a call.
  - **All-ins read**: HRC never reads the all-in words of GGPoker, CoinPoker ("and is all-in") and iPoker text ("Call Allin",
    "Raise (NF) Allin"), and takes an all-in line that does not say whether it calls or raises for one of them: Bovada's "All-in X"
    (chips added) is always a call, the older Winning text's "allin (X)" and Cake's "is all in X" (street totals) always a raise.
    Theta: the flag is read; an all-in above the largest street total so far is a raise to that total, and one to no more a call of
    the difference (for CoinPoker and iPoker text too).
  - **The hero**: HRC takes the last "Dealt to" of a PokerStars-format hand. Theta takes the first: Play's histories deal "Hero",
    then "theta".
  - **Antes**: HRC takes every ante as every player's. Theta reads who posted it, and refuses to solve a hand whose posts fit no rule.
- **Written hand histories** (theta-history's `writer.rs`, tests `writer.rs`, `selfplay_writer.rs`).
  HRC: the showdown calls the first pot "main pot" and the summary the last one; an odd chip of
  a split pot is shown with the last of the tied players although the stacks give it to the
  first; a player too short for the ante has the whole ante deducted, so the blind he posts next
  is printed as a negative amount (and he "calls 0 and is all-in"); bounty payments are printed
  only after a showdown; a raise that the tree marks as all-in while the player has chips behind
  (the tree caps an all-in at what an opponent can call) is printed as a plain raise. Theta: the
  main pot is the first pot everywhere and the side pots are numbered in the order they were made,
  the side pots collected first, as PokerStars writes them; the odd chips where the stacks have them; the short ante is all he posts, no blind and no empty call follow; bounty lines
  after any elimination (with played hands every elimination is at a showdown, so this changes no
  text so far); the all-in raise is written as the whole stack, the part nobody can call coming
  back as an uncalled bet. The written files read back with Theta's PokerStars reader with
  their stacks and actions, and their books balance.
- **Line statistics** (`theta-study/src/linestats/sampling.rs`). HRC: "PFR" and "VPIP" count
  raises and calls on every street; "WTSD" calls it a showdown when two players who acted did not
  fold, whether or not the river was reached, and ignores players without a decision (all-in from
  the blinds); the action at the sampled decision is drawn by a different rule than every later
  action (first action whose frequency exceeds the rest of the random number, against first
  action at which the running sum reaches it), so the two differ when a frequency is hit
  exactly. Now: PFR and VPIP before the flop only, over the hands with a decision before the flop
  (NaN in a postflop calculation); WTSD is showdown given the flop, where a player saw the flop
  if he did not fold before it and two players or more were left, and went to showdown if he
  never folded and two players or more were left at the end, all-in players included; one rule,
  the running sum, everywhere.
- **JSON export** (`theta-library/src/archive.rs`, `json_export_evs.rs`). HRC: the EVs of a hand
  that never gets to a decision are written as 0 (`Math.round` of not-a-number), like a hand
  whose actions are worth the same; the EVs are in percent of the table's equity even when HRC
  displays percent of the prizes; a decision after the flop selected without board cards for its
  street becomes a file containing `null`. Theta: `null`; the unit asked for (`display`:
  `table_equity` or `regular_prizes`, named in `equityUnit` as `TABLE_EQUITY_PERCENT` or
  `REGULAR_PRIZE_PERCENT`); an error that names the decision and asks for the board.
- **Bunching** (`theta-cards/src/bunching/panel.rs`, `bunching_counts.rs`). HRC: the sample counter ends one above the
  number of samples drawn, so "Passed of Total" is a hair low; a player's hand is dealt when he
  first acts, so players who have not acted yet take no cards out of the deck. Theta: the counter
  counts the samples; every player is dealt a hand at the start of each sample, so the panel's
  unknown cards are the deck left after all hands are dealt (`52 - 2 x players` at every row)
  and its ranks count that deck, conditioned on the actions so far.
- **Structure and folder names** (`structure.rs`, tests `structures.rs`). HRC: `sanitizeName` turns
  `$`, `€`, `£` into `USD`, `EUR`, `GBP` and means to drop every character outside letters,
  digits and `_+- ()[]&%;:`, but its pattern has a stray `]`: only such a character directly
  followed by `]` is dropped, with the `]`s (`"a.]]b"` becomes `"ab"`, `"<b>"` stays). Theta: a
  name that is set (new, renamed, imported) keeps exactly the characters of that set; a stored
  name is shown with only the currency signs spelled out, since HRC's own structures have names
  such as `60/40` that the full cleaning would turn into `6040`.
- **A knockout structure without a bounty** (`"bounty": null`). HRC: described as
  `nu$ bounty (KO)` (Java prints `null` through `%.2f` cut to two characters). Theta:
  `KO, bounty not set`.
- **`DecimalFormat` on 0.0005** (`jfmt.rs`). HRC: a number below 0.001 whose shortest form is a
  single 5 just past the last digit kept is rounded down by the JDK as if it were an exact tie
  (0.0005 to three places is `0.000`, though the double is above 0.0005). Theta: rounded on its
  exact value (`0.001`), like every other number.
- **Titles of exported tables** (`export.rs`). HRC puts a page's title in as typed, so `<20bb & 3-bet` breaks it. Theta
  escapes it.
- **Tracker import** (theta-history's `tracker.rs`, tests `tracker.rs`). HRC: for PT4 the query already
  adds the time offset to the tournament's start and end and HRC adds it a second time; for HEM2
  a hand is logged once per parser that fails, also when a later parser reads it; the import dies on a hand without a
  date (HEM2 with a time offset, PT4 always) or without a tournament or its dates (HEM2). Theta: the
  tournament's dates as the query gives them; a hand is logged once, when no parser reads it; a hand without a date or tournament
  is imported with those fields empty, as a file import
  does, and the import tab, Quick Analyze and Open Hand take it (no date, the tournament grouped by
  its number).
- **The range parser and percentages** (`range.rs`, `range_parser.rs`). HRC: only a text
  starting with `"100.0%"` is read as a share of hands (all of them), so `"100%"`, `"50%"` and
  `"50.0%"` are the empty range. Theta: a text that is just a percentage up to 100, with or without
  decimals, is that share of all hands, the best first in the order of `sklansky.range` and the
  class at the boundary in part (as the range editor's percent field fills it); above 100% it
  is nothing, and `range_warnings` says so.
- **`AK-A8` in a range** (`range.rs`). HRC reads `AKs-A8s` and `AKo-A8o` but drops `AK-A8` without a word. Theta: it is both,
  as Pio reads it, and `AK@25` is a quarter of both.
- **The same card twice** (`range.rs`). HRC reads `AsAs` as a combo of AA. Theta: it is no hand, and the range is refused or warned about.
- **Libraries** (`organize.rs`, `gui/library.rs`, tests `organize.rs`). HRC: "Import Ranges"
  means to call a nameless folder "Imported" but compares the name with `==` (never true), and
  its message speaks of "Custom/Imported" whatever the folder is called; "Import Structures"
  does not go back to the library's root between the files of one dialog, so once a folder
  "Imported" was found the next file looks for "Imported" inside it (the third file of a dialog
  lands in "Imported/Imported"); a node dragged together with a folder above it arrives twice
  (inside the folder's copy and by itself); moves go through the copy constructors, so a moved
  ranges folder loses its ranges without text and a moved structure has its name cleaned;
  "New Category" with a structure selected looks for the structure among the folders (`indexOf`
  gives -1, plus one) and puts the folder first in the structure's folder. Theta: a folder without
  a name or with an empty one is called "Imported" and the message names the folder it went
  into; every file of a structure import starts from the root; a node inside a selected folder
  moves with that folder only; moves keep the nodes as they are; "New Category" with a
  structure selected goes at the end of the structure's folder, as with a folder selected.
- **The MTT stack generator** (`theta-payout/src/mttstacks.rs`, tests `mttstacks_checks.rs`). HRC: the "Auto Shape"
  estimated from the active table is used as it is, also above 2, the limit of a shape typed in; and the check that there are
  enough chips compares them with a hundredth of the table's, so a total below the active table's own chips gives the other tables
  negative stacks. Theta: the estimate is held to 2, and such a total is refused ("Total Chips is too small").
- **Tournament ICM** (`theta-payout/src/mtt_de.rs`). HRC integrates exactly up to 99 players at other tables and approximates
  from 100. Theta's "auto" is HRC's integral up to 20 players left in all and DE-ICM, exact at any size, above; `method` chooses by hand.
- **"Relaxed" river abstraction** (`abstraction/rules.rs`, `river_relaxed.rs`,
  `theta-api/tests/river_suits.rs`). HRC's key for a hand on the river keeps the runout in
  canonical suits but adds the river card's suit as dealt (`card % 4`), so in a calculation that
  starts on the flop, runouts that are the same up to suits get different buckets: on AhAd7c,
  KhQh after 2h 9h and KdQd after 2d 9d are one situation in two buckets. Theta: the river suit is
  named in the suit order of the turn, as the hole cards are (`Rule::RiverRelaxedCanonical`), and
  such runouts share their buckets. Per player the count never grows; it shrinks on flops with
  suits that can be swapped (paired flops such as AhAd7c, trips), and stays the same where no
  suit that matters for a flush can be swapped (two-tone and rainbow flops of distinct ranks,
  monotone flops) or when the calculation starts on the turn or river. With KhQh, KdQd against
  9h8h, 9d8d on AhAd7c each player has 965 river buckets instead of 1187.
  *Save files.* A saved calculation records the bucket count of every node, and loading refuses
  other counts, so a file must be continued with the rule it was solved with, and the choice is
  made per file: a new calculation uses Theta's rule only where it
  gives some player fewer buckets, and then says so in its settings (`"pieRiverSuits":
  "canonical"` in `subtree`; HRC reads that object key by key and ignores it). A file without the
  key, so every file of HRC, is solved and continued with HRC's rule, so HRC's files open and go on as in HRC (`compare_subtree.py --hrcz` holds on
  such a calculation). The other way: **HRC cannot open a postflop calculation that starts on the
  flop with the "relaxed" river on a flop with suits that can be swapped** (a paired flop such as
  AhAd7c, or trips), when Theta made it; it stops with "Unexpected number of
  buckets" (checked with HRC's own loader). Where the counts would be the same the port keeps
  HRC's rule, so HRC never reads such a file with its buckets in another order.
- **A hand that learnt nothing at a decision** (`mc/view.rs`: `has_played`; tests `unsolved_hands.rs`): HRC shows every action equally often for a hand that no deal, or one
  only, has brought there, which reads like a mix. Here it has no strategy and no EV: null in JSON, `n/a` in an export, and no part in an average.
  An action locked as it is played leaves such a hand open. An `.hrcz` has no room for that: there the lock gets what the hand plays by the time the file
  is written, so opened again the hand counts as nodelocked. A `.theta` file keeps it open.
- **Sampling below a node updates the node for every deal** (`mc/branch.rs`,
  `branch_sampling.rs`). In HRC's per-player mode (a player who acts below has a range that
  is not all hands) each deal is walked for one player like a side branch of a whole-tree walk,
  and pruned sampling skips the player's first decision half the time: 3000 deals below a
  decision added about 1500 updates to it. Now the player's decisions on the sampled line are
  always valued and updated, as a whole-tree walk does for the line it samples, and pruning
  applies to the other actions as before; the node gets one update per deal (3000 of 3000).
  Without pruning (`explore`, `plain`) both walk the same way. Convergence, from
  a comparison of both walks (heads-up 20bb, 2.5bb
  open, 7bb 3-bet, checked down after the flop; the same solved hand, then DEALS deals below the
  big blind facing the open from 10 seeds per mode; distance = total variation of the average
  strategy from a 20-million-deal reference run of each mode, weighted by reach; the two
  references are 0.032 apart at the node):

  | Deals below | Node, HRC | Node, fixed | All decisions below, HRC | All, fixed | HRC's CI, HRC / fixed |
  |---|---|---|---|---|---|
  | 20,000 | 0.300 ± 0.014 | 0.245 ± 0.010 | 0.305 ± 0.011 | 0.253 ± 0.008 | 762 / 621 |
  | 100,000 | 0.179 ± 0.016 | 0.144 ± 0.013 | 0.188 ± 0.011 | 0.148 ± 0.011 | 431 / 325 |
  | 500,000 | 0.113 ± 0.009 | 0.098 ± 0.009 | 0.112 ± 0.010 | 0.095 ± 0.008 | 216 / 158 |

  (distance to the fixed-mode reference, mean ± standard deviation over the seeds; the HRC-mode
  reference gives the same order.) The fixed walk is closer at every budget, at about the same
  time per deal here; with betting after the flop (`POSTFLOP=1`, 100,000 deals) it is 0.209
  against 0.258 at the node and 0.338 against 0.384 below, at about 35% more time per deal.
