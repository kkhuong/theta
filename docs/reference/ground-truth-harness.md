> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Ground truth harness

`re/harness/run.sh '<json>'` runs HRC's own push/fold ("enumerated") engine headlessly and
prints the solved tree as JSON; `re/harness/summarize.py` condenses it. Use it to produce
reference results for the Rust port. Saved results are in `re/harness/fixtures/`.

    re/harness/run.sh '{"stacks":[100000,100000],"blinds":[10000,5000,0],
      "eqmodel":{"id":"chipev","raked":false},"iterations":300}' | re/harness/summarize.py

`re/harness/compare.py '<json>'` runs the same hand through the harness and through
`target/release/theta nash` and prints the largest difference in each quantity
(`--save fixtures/x.json` keeps HRC's result as a test fixture). `re/harness/fuzz.py
[count] [seed] [max players]` does it for random hands. The fixtures are replayed by
`cargo test` (`crates/theta-preflop/tests/nash_fixtures.rs`). `review.sh` with `compare_review.py`
(review of imported hands), `run_selfplay.sh` with `compare_selfplay.py` (written hand histories)
and `run_tracker.sh` with `compare_tracker.py` (tracker import) are described in "Hand histories",
`run_tools.sh` with `compare_tools.py` (range equity, range filling, Pio export) in "Range tools
and the Pio export".
`run_mc.sh`, `compare_mc.py` and
`compare_hrcz.py` are the same for the Monte Carlo engine and its save files
(`McHarness.java` lists the input keys, among them `"checkNodes"`, `"abstraction"`, `"targets"`,
`"save"` and `"load"`), and `run_subtree.sh` and `compare_subtree.py` for postflop calculations
(`SubtreeHarness.java`; `--hrcz` adds the save-file check, `--fuzz [count] [seed]` runs random
cases). `run_lib.sh` and `compare_lib.py` are the pair for `theta-library` (`LibHarness.java`;
`--hands` for the exports of solved hands, `--save FILE` to keep a fixture).
`compare_export.py` compares the range exports of Monte Carlo hands (`McHarness` with `"export"`),
`compare_selfplay.py --node N --board CARDS` hand histories from a decision or on a board
(`--fuzz-from` for random ones), and `run_linestats.sh` with `compare_linestats.py` the line
statistics (`LineStatsHarness.java`; `--fuzz`), `run_bunching.sh` with `compare_bunching.py` the
"Bunching" tab (`BunchingHarness.java`), and `run_export.sh` with `compare_json_export.py` the
bubble factors and the JSON export (`ExportHarness.java`; `--hands`, `--fuzz`, `--viewer` for
viewer saves, `--nash` for hands of the enumerated engine; `compare_tools.py --pio` takes
`--viewer` and `--nash` likewise).
`compare_threads.py` needs no HRC: it compares Monte Carlo solves on several threads with solves
on one, see "Several threads".
`run_gui.sh` with `compare_gui.py` covers the operations behind the interface (`GuiHarness.java`;
subcommands `notation`, `config`, `depth`, `stacks`, `bubble`, `library`, each with a count and a
seed, and `convert FILE.hrcz ..`), see "Operations behind the interface".
`run_session.sh <class>` runs `SessionHarness` (sessions on enumerated hands, the per-decision
views, the node plots through `PlotHarness`) or `McHarness` together with `McSessionHarness`
(its `"steps"` and `"detail"` keys); `compare_session.py` and `compare_mc_session.py` compare
them with `nash`/`load` (`--fuzz [count] [seed]`, `--load`), see "Hand views and node commands".
`compare_session.py --live` does the port's side as a live session of `theta-website` (`/api/live`),
one request per step, and also compares it with `nash`. `compare_mc_session.py --live` does
the same for Monte Carlo hands: the port creates a live session and does each step as one run
(`/run`, a generator state of its own), HRC does each step through its file as the file-based
GUI did (`McHarness` with `"load"` of the file the step before saved, the step, `"save"`); every
step's result and the hand at the end are compared.
`compare_parse.py` compares the combo-range and board parsers on random texts (30,000 texts per
seed: no difference but the boards of more than five cards), `compare_zones.py` dates with a
zone name against the JDK (96,225 dates of 1900 to 2100 with all 612 names, many within hours of
a clock change, and 10,563 dates of 1600 to 1899 and 2101 to 2400: no difference), and `legacy_index.py` the older save layout. `compare_viewer.py`
checks what HRC offers on a viewer save: the ranges of a postflop calculation created at a
decision (`McHarness` with `"viewReach"`) and the Bunching panel (`BunchingHarness` with
`"viewer"`), on viewer saves of random hands and postflop calculations: 30 files, 30 sets of ranges and 17 panels identical, 232 cases refused by both (a decision whose ranges need a strategy the file lacks, a player who never gets there, a node that is not below a preflop decision), no difference. It also compares what the viewer's tree and range views show of every decision and what the range view exports (`ExportHarness` with `"op":"ranges"`: HRC's `ViewerHandEditorInput` on the file, its `SavedDecisionNode`s, and for every action the `ViewerActionRange` the input makes, through `HtmlRangeExport` and `CsvRangeExport` as `RangeExportAction` calls them) with `load` under `detail`, `display` and `export`, in both display units: lock markers, reach, the EVs of every action per hand, combos, range texts and frequencies, on the board of a postflop calculation the hands with weight, strategy and EVs, and the exported files byte for byte. On the same 12 random viewer saves (some with locked ranges) 1,508 decisions, 358 range views and 224 exported files identical; with `--file` on the viewer save HRC wrote and three of the port (one with a frequency lock and a locked range, one a postflop calculation with locks at its first two decisions) 198 decisions, 48 range views and 160 exported files identical. For a decision after the flop HRC's export has no range to write (a null array); the port's own export per combo runs there and gives what it gives on the complete save. With `"targetCi"`, `McHarness` now applies
`"locks"` and `"targets"` before the sampling.
cases). `compare_branch.py` takes either kind of input with the keys `"branch"` (sampling below
a decision, by HRC's own `McRunner`), `"addBranch"`, `"targetCi"` with `"ciInterval"`, `"reach"`
(the ranges of a postflop calculation created at a decision) and `"saveViewer"`; for the
`McRunner` runs the harness replaces the supplier of HRC's random generators by the seeded one
and turns back the clock of the convergence indicator so that it estimates when asked.

`compare_memory.py` compares the tree-size estimate (`McHarness` and `SubtreeHarness` with
`"memory"` or `"memoryOnly"`, the former also with `"treeScript"`: a file that supplies both rule
sets; `--fuzz [count] [seed]` for random hands, `--files` for the saved ones) and, without HRC,
the port's prediction of its own bytes with what it measures on the built tree, and `run_eta.sh`
with `compare_eta.py [sequences] [steps] [seed]` the time-left estimate (`EtaHarness.java`;
`--save FILE` keeps HRC's side, as in `crates/theta-hrc/tests/data/time_left.jsonl`).

- Optional keys: `"skipSb"`, `"movingBu"`, `"anteType"` (0 antes, 1 BB ante posted first, 2 BB ante
  after the blind), `"straddleType"`, `"bounties"`, `"locks"` with `"lockAfter"`, `"tree"`,
  `"algo":"cfr"` with `"seed"`, and `"trace":N` to record every decision node's strategy after each
  of the first N iterations. The header of `re/harness/src/.../Harness.java` describes them.
- More equity models: `"fgs"` (`"depth"`, `"depth3way"`, `"nextlevel"`), `"mtticm"` (`"otherstacks"`),
  and `"bountyType":"KO"|"PKO"` with `"bounty"` / `"progressiveFactor"` inside `"structure"`.
- Chip EV rake: `{"id":"chipev","raked":true,"rakepct":0.05,"rakecap":3000}` plus `"nfnd":true` or
  `"raketype_ggnetwork":true`.
- Units are hundredths of a chip (HRC mode never counts finer). `blinds` is `[big blind, small blind, ante]`.
- Seats are in action order, ending with the blinds; heads-up is `[SB, BB]`.
- Equity models: `{"id":"chipev","raked":false}` or `{"id":"icm","structure":{"prizes":{"1":50,"2":30}}}`.
- The harness refers to classes by their current names, so update
  `re/harness/src/.../Harness.java` when renaming a class it uses.
- It needs the JDK in `re/tools/jdk` (Temurin 21, downloaded, not installed system-wide).

Caveat when reading decompiled code: the jar's generic signatures can be wider than the real
method descriptors (a parameter shown as `CancelMonitor` may really require
`ProgressMonitorAdapter`). `javap -s` on `re/build/remapped.jar` shows the truth.
