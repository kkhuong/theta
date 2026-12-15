> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Server and GUI

    target/release/theta-server http                       # GUI and JSON API on http://127.0.0.1:8787/
    target/release/theta-server http --addr 127.0.0.1:0    # any free port; the address is printed
    target/release/theta-server http --root ~/hands        # the one directory the server uses (default ~/theta)
    target/release/theta-server http --addr 0.0.0.0:8787 --allow-host solver.lan   # for other machines: read the warning it prints
    target/release/theta-server http --compat hrc          # HRC mode: HRC's own bugs reproduced ("Known bugs and differences")
    target/release/theta-server mcp                        # MCP server on stdin/stdout (also confined to ~/theta, or --root DIR)

**One directory.** The server reads and writes files in one directory only, its root: `~/theta`
unless `--root DIR` names another (`--workspace` is the old name of the option). It is created
when the server starts, with `work` in it (hands not saved yet, uploads, exports on their way to
the browser) and `tmp` (the process's temporary directory: `TMPDIR`, also for the programs it
starts). The file dialogs of every interface start in the root and cannot leave it; a request
that names a file elsewhere is refused, in the operations (`/api/<operation>`, `/api/jobs`, MCP),
the live sessions and `/api/fs` (403 there): the arguments `path`, `save`, `save_viewer`,
`output`, `file`, `to`, `save_to`, `library` and `work`, at any depth (except `"builtin"` and a
live session's `"live:<id>"`). Relative paths are taken from the root, `..` is undone first, and
links are followed, so a link inside the root cannot lead out. The command line program `theta` is
not a server and is not confined.

Both list the operations of `theta-api` and forward to them, so they offer exactly what
`theta call` does (`theta ops` shows the operations and their argument schemas).

HTTP: `GET /api/operations` returns the operations; `POST /api/<operation>` takes the JSON
arguments and returns `{"result": .., "text": ..}`, or `{"error": ".."}` with status 400
(arguments refused), 404 (no such operation) or 500 (a bug).

    curl -s http://127.0.0.1:8787/api/nash -d '{"stacks":[1500,1200,490],"big_blind":100,
      "small_blind":50,"equity":{"model":"icm","payouts":[50,30,20]}}'

A long calculation can run as a job, to be watched and stopped (`theta_api::control`):
`POST /api/jobs/<operation>` with the arguments answers `{"job": n}` at once; `GET /api/jobs/<n>`
returns `{"state": "running" | "done" | "failed", "progress": {..}}` and, when it is over,
`"result"` and `"text"` (or `"error"`); `POST /api/jobs/<n>/cancel` stops the sampling, and the
job ends as `"done"` with what it has and `"cancelled": true` in its result; `DELETE
/api/jobs/<n>` forgets a finished job. `progress` is what the Monte Carlo sampling last reported
(see "Time left and progress"); of the enumerated engine, `phase` `"enumerated"` with `iteration`,
`total`, `fraction`, `status` `"Iteration n/N"`, `max_exploit` (HRC's "Max. Exploit": the largest
exploitability of a player in the display unit, measured a few times a second) and `step` (null
for the first run, else the index of the `iterate` step of `steps` that is running; those are
reported and stopped like the first run), and a cancelled run returns the result of the
iterations it did.

Flop reports have a queue of their own beside the jobs (`report_queue`, `crates/theta-api/src/report_queue.rs`): one
worker thread runs the queued `postflop_report`s one at a time under a `Control` whose cancel flag only `stop` sets, so
STOP ends the running report (it returns its flops so far) and the worker takes the next. The GUI polls `list` once a
second while the report dialog is open and `result` for the rows of the running report and the finished ones it
queued (their ids are kept in the browser, `theta.report.watching`). The waiting reports and the paces of finished ones
(seconds per solved flop, by spot) are written to `report_queue.json` in the solve cache's directory on every change and
read back on the first call after a restart; a report answered from the cache leaves no pace.

A hand of the enumerated engine can stay in the server's memory as a live session
(`theta_api::live`, `crates/theta-server/src/live.rs`), so that a run can be looked into while it
goes and a lock, a best response or more iterations are one step on the solved hand instead of
a calculation from the first run on (which is what `steps` of `nash` costs, see "Hand views and
node commands"):

| Request | Answer |
|---|---|
| `POST /api/live` with the arguments of `nash` | `{"session": id}` at once (202); the tree is built, `iterations` are run and `steps` done in the background |
| `GET /api/live/<id>` | `state` (`building`, `running`, `idle`, `failed`), `revision` (counts the changes to the hand), `iterations`, `progress` (as of a `nash` job: `status` `"Iteration n/N"`, `max_exploit`, `step`), `last` (how the latest steps went: `applied`, `of`, `cancelled`, `partial` iterations of the cancelled step, `error`, and `range_warnings` when a range of the steps was read with remarks), `error`, `bytes`, `idle_ms` |
| `GET /api/live/<id>/wait` | the same, once the session is neither building nor running |
| `POST /api/live/<id>/steps` `{"steps": [..], "wait", "view"}` | does the steps (as `steps` of `nash`) to the hand as it is: 202 and the status, 409 while the session calculates. With `wait` the answer comes when they are done (400 with `error` and `status` if one was refused), with `view` it carries `result` and `text` too. Steps without an `iterate` are done together or not at all; with one, in order up to the first that is refused or cancelled |
| `POST /api/live/<id>/result` `{"detail", "display", "plots", "full", "export", "pio_export", "json_export"}` | `result` and `text` as `nash` returns them for the hand as it is, with `state`, `revision`, `iterations` and `progress` of the same moment; during a run that is the hand between two iterations. Without a body: shown as the session was created. Plots work on a copy and leave the hand as it is |
| `POST /api/live/<id>/cancel` | ends the run of iterations in progress; the hand keeps those done, the steps after it are left out |
| `DELETE /api/live/<id>` | forgets the session |
| `GET /api/live` | the sessions, the memory of their trees and the limits |

The result of a session is that of `nash` with the same first run and the same `steps`, byte
for byte: both run the same code. So the list of steps stays the durable form of a session, and
a client that keeps it can start a new session with it when the server answers 404 (the session
was closed or has expired, or the server was restarted); the GUI does that. The server keeps at
most 8 sessions (`THETA_LIVE_SESSIONS`), each for an hour after the last request that named it
(`THETA_LIVE_IDLE_SECONDS`); one that is calculating is never dropped, and when there are too
many the one unused for longest goes. Checked by `crates/theta-api/src/nash/live_tests.rs` (40
random sessions with refused steps, batches and plots, results in the middle of a run and
after a cancel, the limits; all compared with `nash` as text), `crates/theta-server/tests/http.rs`
and against HRC by `re/harness/compare_session.py --live` (see "Hand views and node commands").

A hand of the Monte Carlo engine is kept the same way (`crates/theta-api/src/nash/live/mc.rs`), in
the same registry and under the same limits, so that a run, a lock or a look at the hand no
longer reads its working `.hrcz` and writes it again (seconds for a large tree, and the memory
of the tree twice while it happens):

| Request | Answer |
|---|---|
| `POST /api/live` with `{"path": file.hrcz}`, or the arguments of `nash` with `"engine": "monte_carlo"`; both with `"work"` (the working file) and `"autosave_seconds"` | `{"session": id}` at once (202); the hand is read (or built and written to `work`) in the background |
| `GET /api/live/<id>` | as above, and `engine` `"monte_carlo"`, `work`, `dirty` (changes the working file does not have), `written_ms`, `autosave_seconds`, `readers`, `deals`; `progress` is that of a sampling job, `last` `{"error", "cancelled", "ci", "warnings", "deals", "range_warnings"}` |
| `POST /api/live/<id>/run` with the arguments of `load` without `path` and `save`, and `"wait"` | what `load {"path": W, .., "save": W}` does to the working file W, done to the hand in memory: 202 and the status; with `wait` 200 and the status with `result` and `text` (what `load` returned), or 400 with `error` and `status`. 409 while it calculates; refused while an operation reads the hand |
| `POST /api/live/<id>/result` with `load`'s arguments that change nothing (`detail`, `display`, `full`, `runout`, `export`, `save_viewer`) or `check_branch` | what `load` shows of the hand (`check_branch`: the warnings of a run on that subtree); during a run, the hand between two chunks of 25,000 deals |
| `POST /api/live/<id>/save` `{"path", "viewer", "precision"}` | writes the hand (default: to the working file; also during a run); the path's extension picks the format (`.theta` or none: theta's, `.hrcz`: HRC's); `"precision": "strategy16"` (a `.theta` only) keeps the average strategies in 16 bits |
| `POST /api/live/<id>/cancel`, `DELETE /api/live/<id>` | as above; a closed session is not written |

The rule is that of the file: a run gives what `load` with `save` gives on the working file,
byte for byte, and a view what `load` shows of it. So between two runs the hand is as it would be
read back from that file (its numbers rounded to single precision as in HRC's file, the deals
and sampled EVs counted from zero, each run taking its generator from its own `seed` or
`rng_state`); a look at the hand during a run is undone afterwards (what showing a node writes
out), so the run goes on as it would have without it. Operations that read a saved hand take
`"path": "live:<id>"` and read the session's hand where it is, without a file: `line_stats`,
`bunching`, `json_export`, `pio_export`, `hand_histories`, `subtree_from` and `add_postflop_data`
with `check` (runs of the session wait while they read). The working file is written only on
`/save`, every `autosave_seconds` while the hand has changes (default 300, `THETA_LIVE_AUTOSAVE_SECONDS`;
also in the middle of a long run), when the server drops the session for its limits, and when
the program stops: on Ctrl+C (SIGINT), SIGTERM and SIGHUP (on Windows: Ctrl+C, Ctrl+Break, the
console window closing, logging off and shutting down), when the desktop shell's window
closes or the application quits, and before the restart after an update, every session with
changes (or a run going on) writes its working file first, a running one between two chunks of
deals, all at once and for at most a minute; then the program exits (a second Ctrl+C exits at
once). From then on no session or run is started. Only a killed process (SIGKILL, a crash)
loses what came after the last write; on Windows also a console closed while the hands are still
being written after about 5 seconds, a shutdown after about 20 (Windows ends the process then).
`crates/theta-server/src/shutdown.rs`; the Unix signals are tested by
`crates/theta-server/tests/shutdown.rs`. The trees of all sessions, enumerated and
Monte Carlo, count against `THETA_LIVE_SESSIONS` and a memory limit, `THETA_LIVE_MEMORY_PERCENT`
(default 50) of the machine's memory (or `THETA_LIVE_MAX_BYTES`), measured as the solvers hold
them (`McSolver::own_size()`); when a new tree does not fit, the sessions unused for longest go,
never one that calculates or the newest. Checked by `crates/theta-api/src/nash/live/mc_tests.rs`
(random hands, postflop calculations among them, each with eight random runs: sampling with
seeds and resets, target CI, locks, best responses, frequency locks, prunes, branches added
and solved; every run and every view after it against `load` on the working file, and the
reading operations on `live:<id>` against the same on the file: no difference; a run with looks
and saves from another thread during it equals the same run without), and against HRC by
`compare_mc_session.py --live`.

A result can be limited to a part of the tree: `nash`, `load`, a live session's `/result` and a
run with `wait` take `"nodes": {"open": [..], "selected": d, "depth": n}` (decisions by path,
`"[R250, C]"` or `"R250, C"`, or by position among the decisions). The result then has the
summary as always (seats, EVs, start equities, unit, memory, warnings, CI, exports asked for),
the first decision, each open decision with the decisions down to `depth` levels below it
(default 1: the rows a tree shows under it; 0: the decision alone, which is how a client reads a
given list of decisions), and the selected decision, with whatever `detail` asks for, each
exactly as the whole result has it and in the same order; and `selection` {`root` (the first
decision's path), `decisions` (in the whole tree), `missing` (names that reach no decision, as
given)}. It is made at the cost of what it returns: the decisions are found by walking down from
the first one (with a postflop calculation shown on a board, the ranges are carried down those
lines only). Without `nodes` nothing changes: the whole tree, as always. On the command line,
`theta nash` and `theta load` take the same as `--show-open DECISION` (repeatable),
`--show-selected DECISION` and `--show-depth N`, or `--summary-only` for the summary and the first
decision; without them they print the whole tree. On the 3-player hand with postflop play of 148,033
decisions used to measure it, a look at the hand with detail is 87 MB and 5.6 s on the server
whole, 0.27 MB and 0.08 s for what a tree with a few open rows shows, 4 KB and 0.02 s for the
summary alone. The GUI asks for what is on screen (`web/js/visible.js`). Checked by
`crates/theta-api/src/nash/selection_tests.rs` (random selections on Monte Carlo hands with and
without postflop play, a postflop calculation on a later card, the enumerated engine; `nash` and
`load` with and without detail, full and a display unit: every node equal to the whole result's,
no other node, the rest the same), `nash/live/selection_tests.rs` (runs and views of live
sessions) and `crates/theta-server/tests/http.rs`.

Before `nash`, `load` and `subtree_from` have anything to show they report what they are doing,
`progress` `{"phase", "status", "building": true}` with the counters of a sampling at 0:
`"tree"` while the tree is built (with the value of every end node under the equity model, which
is where a Future Game Simulation or the ICM of a large tournament takes its time), `"equities"`
while the enumerated engine makes its showdown tables, `"loading"` while a saved hand is read,
and `"results"` while the result of a call that calculated nothing is made (a hand that was only
built or loaded: the EVs of every decision of a large tree take longer than reading it). A
cancel in one of these phases ends the job as `"failed"` with the error `stopped before there
was a result` (`theta_core::interrupt::STOPPED`; from the reading of a file with the file's name
before it): there is nothing to return. The GUI takes that error for the stop it is. (The
sampling of a whole tree reports the phase `"tree"` too, without `building`.)

Files, for the GUI's dialogs (`crates/theta-server/src/files.rs`). The server runs on the machine
that holds the hands, so these read and write that machine's disk, inside the root only (a path
elsewhere is answered 403):

| Request | Answer |
|---|---|
| `GET /api/fs/info` | `root`, `workspace` and `home` (all the root: `--root DIR`, default `~/theta`), `work` (the server's own directory for hands not saved yet and for uploads: `work` in the root), `separator` |
| `GET /api/fs/list?path=DIR[&hidden=1]` | `path`, `parent` (none at the root), `entries` (`name`, `path`, `dir`, `size`, `modified`), directories first |
| `GET /api/fs/stat?path=P` | `exists`, `dir`, `size`, `modified` |
| `GET /api/fs/download?path=FILE` | the file as an attachment |
| `POST /api/fs/upload?name=NAME` | the body is put into `work`/uploads under a name not yet used there: `path`, `size` |
| `POST /api/fs/upload?path=FILE[&overwrite=1]` | the body is written to that file; 409 if it exists and `overwrite` is not set. Up to 512 MB |
| `POST /api/fs/mkdir` `{"path"}` | creates the directory |
| `POST /api/fs/remove` `{"path"}` | deletes a file inside `work`; 403 anywhere else |

`GET /api/server` reports the server process: `version`, `compat` (`"fixed"` or `"hrc"`, the
compatibility mode; Help > About shows it), `pid`, `cores`, `memory`
(`process`, `total`, `available` in bytes, null where the system does not tell; Linux, macOS,
FreeBSD and Windows do) and `live` (`count` and `bytes` of the live sessions, whose trees are part of
`memory.process`, and the limits `max_sessions` and `idle_seconds`). The GUI's memory monitor
reads it.

The server has no authentication and acts with the rights of the user who started it, so it
listens on localhost unless `--addr` says otherwise; with another address it prints a warning
that anyone who can reach the port can read and write that user's files. Two checks keep web
pages of other sites away from it. Every `/api` request, reading ones included, must be
addressed (`Host` header) to `localhost`, `127.0.0.1`, `[::1]`, the address the server is bound
to, or a name given with `--allow-host NAME` (repeatable; for a server reached under a name of
its machine or through a proxy); anything else is answered 403, which stops a page that was
pointed at the server by DNS rebinding. And requests that change something are refused when a
browser sends them from another site (`Origin`). A server bound to `0.0.0.0` has no address of
its own: name the ones it is reached by with `--allow-host`. Each connection has its own thread.

Four interfaces share the server. The **theta app** (`/app/`, files in `crates/theta-server/web/app/`) is the
default since 2026-12-14 (`js/ui-choice.js` sends `/` there unless the browser chose another one under
`pie.ui`): a preflop study page (Studio's forms and live sessions: `studio/js/spot.js`, `cash.js`, `solve.js`,
`results.js`), a postflop study page (`postflop_solve` as a job, `postflop_node` with `hands`, `postflop_lock`,
`postflop_close`; the tree's memory is read without building it from the error of `postflop_solve` with a tiny
`memory_mb`) and the range editor (`gtow_range`, `range` with `fill`, `saved_ranges` on `theta-ranges.json`). Its
modules: `main.js` (shell, router, keys), `ui.js` (DOM helpers, formats, dialog, jobs), `range.js` (classes and
the 1326 combos in theta's order, texts), `actions.js` (the fixed action colours), `rangeviewer.js` (the grid
component), `editor.js`, `preflop.js`, `postflop.js`, `home.js`; styles in `app.css` (tokens for both themes).
Design: [GUI.md](../GUI.md). **theta Studio** (`/studio/`, files in
`crates/theta-server/web/studio/`) is the earlier default: a smaller interface for a tournament and live
cash player who knows GTO Wizard. Its pages are a tournament spot (stacks in big blinds by seat,
blinds and BB ante, players left and payouts; ICM, FGS with auto depth, satellite seats valued by
ICM or FGS, PKO, KO and mystery bounties; push or fold or a Monte Carlo full hand; presets for a
final table, the money bubble, a satellite bubble and PKO late registration), the results (an
action line of the hand to walk the decisions, the 13x13 grid with a bar per action, the action
summary with frequencies, combos and EV, hand details on hover, every player's range at the
decision, a side-by-side comparison with chip EV, per-board strategies after the flop, the
Pio export), a cash game (chip EV with rake, Washington 1-3 and 3-5-10 presets, the bet caps when
the nash schema has them), ICM and satellites (seat chances, bubble factors and risk premiums,
what a bust-out elsewhere is worth), hand review (import and Quick Analyze with a verdict per
hand), ranges and equity (two or three ranges, saved ranges), open and save, and short
explanations on demand. Calculations run in the server's live sessions; the results page asks
for the decisions on the line only (`nodes`). **theta Lab** (`/lab/`, files in
`crates/theta-server/web/lab/`) is the same functions in a dark study-site layout: a sidebar of
sections, and a solution viewer with the decisions of the hand as chips along the top, the action
totals (share, combos, a button that copies the action's range) over a 13x13 matrix whose cells
are split left to right in the action colours (fold blue, check and call green, raises salmon to
dark red by size, all-in purple), Strategy, EV, Ranges and chip EV tabs, the table with the seats,
their bets and the pot, action buttons that follow a line, and the hand details card. Its forms
and tools are Studio's modules restyled by `lab.css`; the forms are shared with Studio.

**Dynamic sizing** (Lab, `web/lab/js/dynamic.js`). From a decision on the flop of a solved hand, or
from a preflop line that ends in a call, "Dynamic sizing" solves that flop as a postflop
calculation (`subtree`: the line's preflop actions, each player's range at the end of preflop, the
board) twice. First with many candidate sizes per street and kind (flop, turn and river bets and
raises, in percent of the pot), as a background job. Then each size is valued: on the flop, whose
decisions come back per hand with the EV of every action, by the EV the hands that use it would
lose without it (each set of the sizes to keep is tried, the cheapest kept); on the turn and river,
which come back as overall frequencies, by how often it is used and how far it is from the nearest
kept size. Decisions count by how often sampling reached them. The second solve keeps the best 1, 2
or 3 sizes of each kind and opens in the viewer, with a panel of what was kept, how often each size
was used, the estimated cost on the flop and each player's EV against the solve with every size.
The sizes are chosen per flop and per street and kind, not per decision, and the first solve needs
the memory of the tree with every candidate size.

**Memory and time** (Lab). Before a full-hand solve (and the first solve of dynamic sizing) the
tree's memory is estimated (`estimate_only`) and compared with the machine's (`/api/server`).
Above 70% of it Lab asks whether to run anyway, saying what to expect: the solver reads its whole
tree in random order, so a tree larger than the memory spends most of its time waiting for swap.
The solution on screen stays until the answer. A few seconds into the sampling, when the tree is
built and the speed is known, a solve that has more than about 25 s left shows the time for its
samples and for fewer (with the clock time it would end); the sampling goes on while the dialog is
open, and choosing fewer stops it there (`stopAt` in `studio/js/solve.js`). The hooks are
`setMemoryGuard` and `setPlanner`; Studio sets neither.

**Opening a saved hand** (Lab and Studio). A whole-hand `.hrcz` opens at once, whatever its size:
it is shown from the file, the decisions on screen read one by one through its index (`load` with
`"lazy": true` and `nodes`, `crates/theta-api/src/nash/lazy.rs`; the same nodes, EVs, ranges and
board exports as loading it whole, which `lazy_load_equals_load` checks). The whole hand is read
into memory (a live session, as long as the file takes to read) only when it is sampled further
with Continue; Stop during that read goes back to the file. A postflop calculation, and a file
with the older `index.dat`, are loaded whole as before. Everything
else of HRC is in the **classic interface** (`/`). Each has buttons that switch to the others; the
choice is kept per browser
(`theta.ui` in localStorage, read by `web/js/ui-choice.js` before the classic page starts; `/?classic`
chooses the classic one, and a link with a hash stays there). A path ending in `/` is served its
directory's `index.html`.

GUI (the classic interface): open the address in a browser. It is an application of its own, laid out for the web
rather than a copy of HRC's windows: a workspace of tabs (home, hands, hand setups, import
results, tools, plots) under the menus File, Hand, Tools and Help, a toolbar, and a status
line. `docs/gui-checklist.md` goes through HRC's interface function by function (185 rows:
179 done, 5 partial, 1 not applicable) and says for each where it is here.

- **Menus and keys**: File is new / open / import / save / recent / close. Hand follows HRC's
  menu of a Monte Carlo hand (run; bubble factors, node details, self-play histories; exports;
  rename and duplicate; postflop calculation and abstraction; solve a branch, add an action;
  start a new calculation; board and display unit), with entries disabled when they do not
  apply; on an import tab it is HRC's menu of an import result (Open Hand, Show History, Quick
  Analyze). The context menu of an action has HRC's order too. HRC's keys are kept where a
  browser lets a page have them (Alt+M, Alt+N, Ctrl+O and a few more stand in for Ctrl+W
  chords, Ctrl+L and Ctrl+Shift+A). Help > Keyboard Shortcuts (F1) lists every key; the list is
  generated from the commands and from the key tables of the parts of the page.
- **Home**: start a Monte Carlo or enumerated hand, load or view a saved one, start from a save
  file, import hand histories or the rows of a tracker database; open hands, recent files,
  tools, help.
- **Hand setup**: the pages Basic Hand Data (stacks, blinds, equity model with structures,
  bounties, rake and FGS depth, fill from a hand history), MTT Stacks (typed, pasted or
  generated, with summary and chart) and Betting Setup (push or fold, simple, advanced or
  scripted preflop betting, postflop betting, abstraction; every sizing is checked while it is
  typed; preview of the tree with its statistics, the memory the run will need (the tree as
  this program holds it plus the lookup tables it loads) against the memory the server's machine
  has free, and HRC's own estimate of the tree as a reference line).
- **Hand**: the decision tree with HRC's Action / Amt [BB] / Player / Range columns, the
  strategy table and 13x13 grid of the selected decision (per combo on a chosen board after
  the flop), and the tabs Players, Table, Hand Settings, Quick Graph and Hand History. These
  are dockable views: tree left, decision right, the others below, until a view is moved to
  another of the three areas (its tab's menu, dragging the tab, or the Window menu), hidden
  (Window > Show View brings it back) or resized with the splitters between the areas, which
  also take the arrow keys. The layout is kept per browser; Window > Reset Layout restores it.
  The status line shows the selected range as text and what there is to say about the selected
  node. Run Nash Calculation runs as a job with a progress bar, HRC's status line and Cancel,
  which keeps what was sampled; every run refreshes the hand every few seconds (towards a CI
  target once a minute), and an enumerated run can continue the one before. Sampling a selected
  subtree asks first when the line is rarely reached.
- **Range view and node commands**: the grid shows the selected range, EVs against folding or
  against the best other action, all actions as bars or pies, or the continuation, with the
  hands removed earlier greyed and HRC's details of a hand as tooltip; the tree has a small
  grid per row and an info popup. The context menu of an action (also the toolbar of the range
  view and HRC's keys) copies and pastes ranges and strategies, opens the range editor (painting
  with weights, percent field and slider, filter by edge, saved ranges with their library),
  locks and unlocks, sets frequency locks and best responses, prunes, resets, adds or replaces
  an action, draws the four node plots and exports the grid as PNG, HTML or CSV.
- **Hand menu**: Node Details (Line EV Sampling, Bunching), Show Bubble Factors with its
  exports, Export Range, Export Strategies, Export Selected Node to Pio, Generate Self-Play
  Histories, Create Postflop Calculation (a wizard tab), Change Postflop Abstraction, Add
  Postflop Strategy Data, Solve Selected Branch, Add or Replace Action. A hand opened with View
  Hand offers what a viewer save can give (Hand > Viewer Mode says what).
- **Files**: Save, Save As (complete save, viewer save, hand config), Rename, Duplicate. A
  Monte Carlo hand is kept in memory by the server as a live session and written to a working
  `.hrcz` in the server's work directory now and then (Preferences > General Performance,
  "Write the working file every", default 5 minutes); the user's file changes only on Save. A browser on another machine can upload a file in the Open
  dialog and download the hand's file.
- **Import and Quick Analyze** (File > Import): hand-history files, picked on the server's
  machine or sent up from the browser, become a tab with the tournaments, the hands (sortable,
  with filters) and the import log; a hand opens in the hand setup (and keeps its history as
  the hand's Hand History page) or shows its original text. Quick Analyze reviews the hero's
  push-or-fold decisions of a tournament against Nash ranges: Diff% and a mark per hand, and
  for the selected hand the decision, the Nash range and the EQDiff of every hand class.
  "Import from Tracker Database" builds HRC's query for a filter and the `theta-tracker` command
  for it, and imports what the database returned (rows as JSON); the page itself cannot
  connect to a database.
- **Tools**: Range Equity with two or three ranges, ICM Calculator, Bubble Factors for stacks
  and a prize structure without a hand; Structure Manager (built-in structures, and a custom
  library to edit, organise, import and export: `pie-structures.json` in the workspace
  directory, in HRC's format), Saved Ranges (the same for `pie-ranges.json`) and the range
  editor without a hand; Preferences; and a console that runs any operation with JSON
  arguments.
- **Preferences** (Tools > Preferences, Ctrl+,): General Performance (worker threads, only one
  sampling job at a time), Future Game Sim. (depth rules), Display (theme, the info popup of
  the tree, equity display, the question before leaving the page), Colors, Calculation
  Defaults (default hand config), Directories (where dialogs start, the two library files)
  and Tracker Database. Equity Display is the unit of every hand's equities and EVs (table
  equity or regular prizes; a hand can also switch to the base unit). The colours reach every
  grid: fold, check, call, all-in, eight bets and the unfilled part of a cell, the EV
  colormap of the EV modes, the font colours. Preferences are kept in the browser
  (localStorage), not on the server.
- **Help**: HRC's links (changelog, documentation, Discord, support; they open
  holdemresources.net in a new browser tab), Keyboard Shortcuts and About. The status line
  shows the memory of the server process and what its machine has free.

The open tabs and hands come back after a reload. A Monte Carlo hand is read from the server's
live session if it still has it, and otherwise (a restart of the server, an expired session)
from its working file, once, with a word in the status line (or from the hand's own file, or
built from its settings, if there is no working file yet). An enumerated hand has no file for its results: the server keeps its solver in
memory as a live session (`/api/live`), on which a run goes on in one piece (a refresh of the
views reads the hand between two iterations, nothing is repeated), a node command is one step
and "Continue" adds iterations. The page keeps the hand's session besides (the first run and
every step since): after a reload the hand is read from the live session if the server still
has it, and otherwise, after a restart of the server or once the live session has expired, the
session is calculated again, once, which repeats exactly and takes as long as the calculation
took. The browser asks before the page is left only while a
calculation runs or a hand has calculated results that are not saved.

`crates/theta-server/web/js/README.md` describes the modules and how to add a view, a dialog or
a command. No build step: the files in `crates/theta-server/web/` are compiled into the binary,
and nothing is loaded from the network. With `THETA_WEB_DIR=crates/theta-server/web` they are read
from disk on every request instead.

What was checked in a browser (Chrome on macOS, 1280 px wide, dark theme throughout and the
hand view once in the light one; widths, themes and the desktop shell are listed after these
flows), each on a server with a scratch workspace:

- New Monte Carlo hand (3 players, chip EV, push or fold) through the wizard, 30 and 80 million
  samples with progress, lock a range with Alt+L, 5 million more (the locked range unchanged),
  Save As complete save, reload the page, close, Load Hand, Export Range (HRC's HTML chart).
- A heads-up hand with betting after the flop, 15 million samples, Create Postflop Calculation
  from a limped pot on Ks8d3c (three wizard pages), 3 million samples, Node Details > Line EV
  Sampling on its first decision.
- Import of two PokerStars files (9 hands, 3 tournaments), Quick Analyze, Open Hand for a
  call-or-fold decision, the same hand solved with the enumerated engine, and the two compared:
  both call with AKo; Quick Analyze's Nash range is 88+ ATs+ AJo+ and its EQDiff +1.98, the
  solved hand's range 88+ ATs+ ATo+ and the call's EV +1.69. They are different calculations
  (Quick Analyze is HRC's staged threshold solver), so this is expected, not a fault.
- Viewer save of the heads-up hand, View Hand, and what is offered there: Node Details >
  Bunching, Export Strategies, Export Selected Node to Pio (its explanation), Show Bubble
  Factors (HRC's refusal for chip EV), Create Postflop Calculation up to the ranges page.
- An FGS hand (Monte Carlo and enumerated) and an MTT ICM hand with eight stacks at other
  tables in the hand views: equities in the three display units, EV mode, bubble factors,
  plots of the enumerated one, Add or Replace Action and Solve Selected Branch (with the
  "rarely reached" question and the "never reached" refusal) on the FGS one.
- Preferences: equity display and info popup switching open hands; action, inactive and EV
  colours in the range grid, the tree's small grids and the info popup, kept over a reload.
- An enumerated hand with 300 iterations and a locked range coming back after a reload with
  the same equities; a hand tab closed without ever being shown giving up its working file;
  the leave-page question present with unsaved results and absent with only saved hands; the
  time-left estimate of a fixed-sample run.
- Keys with a real keyboard event: Alt+L, the chord Ctrl+H B. Others by events sent from a
  script.

Dockable views, widths and themes (a later pass, Chrome on macOS):

- The dock of a hand: a view moved with its tab's menu (mouse and keyboard), with the Window
  menu and by a drag (drag events sent from a script); views hidden and shown; all hidden and
  the layout reset; the splitter between left and right dragged with the mouse and moved with
  the arrow keys, the one above the lower area with the keys; the layout coming back after a
  reload.
- Widths: 1280, 1024, 800 and 500 px (Chrome does not make a window narrower), in each the
  home page, a hand (3 players; a 6-player one too except at 500 px), the wizard, Range Equity, ICM, Bubble Factors,
  Structure Manager, Saved Ranges, the API console and the dialogs Run, Node Details, Export
  Range, Export Strategies, Self-Play Histories, Add or Replace Action, Solve Selected Branch,
  Save As, the file dialog, Keyboard Shortcuts, About, Range Editor and Preferences: a script
  looked for anything reaching past the window (nothing did), and a selection was looked at.
  The import result at 1024 and 800 px. Below 1100 px the two upper dock areas stand one above the
  other; below 640 px the menu bar is one "Menu" button, the toolbar scrolls sideways and the
  status line wraps; a table wider than the window scrolls inside its panel. 400 px was only
  approximated: the page squeezed into 400 px inside the 500 px window (nothing reached past
  it), so the rules that start below 480 px (smaller grid text) were never seen at work.
- Themes: the same screens in the light and the dark theme, with a script that computes the
  contrast of every text against what is behind it (4.5 : 1, 3 : 1 for large text), and the
  hand views by eye (action colours, the EV colormap, pies, the chart, the table view). What
  it found is fixed: the ink on action colours and on the EV scale is now black or white by
  contrast (white on the light theme's green, orange and pink was below 3 : 1), EV and
  status colours used as text, muted text, links, disabled fields, folded seats, and a focus
  ring that shows on a filled cell. "System" was seen only as dark (the machine's setting).
  Not measured: text over a gradient or a theta (white with a dark edge), and the series
  colours of charts beyond the two of the Quick Graph (3.1 and 4.7 : 1 on the light surface).

The desktop shell (`crates/theta-desktop`, macOS, WKWebView), driven by a script the shell runs
in its page (`THETA_DESKTOP_SCRIPT`): the page and its three style sheets load; Load Hand
through the file dialog; the dock's move, hide and reset; a run of 5 million samples with its
progress; a download of a text and of a PNG made in the page and of a file of the server, each
arriving in the Downloads folder with the page saying where; closing the window with unsaved
results asks, and after Save the window closes and the process ends. Not checked there: a
real mouse or keyboard, so nothing that needs a user gesture (the clipboard refused a write
that no gesture started, as a browser would; the system's file chooser for uploads; links to
holdemresources.net, which the shell hands to the system's browser); the bundled `.app`
(`cargo tauri build` needs the Tauri CLI, which is not installed here); Windows and Linux.

Not checked: any browser other than Chrome; Windows and Linux; a window narrower than 500 px
in a real browser; the real clipboard (the automated browser refuses it, so Copy was seen only
up to that refusal); downloads landing on disk from a browser (in the desktop shell they
were); drag and drop with a real mouse; uploading a file from the browser in this pass; a
tracker database (none exists here); files written by HRC itself in the browser (the
operations behind them are compared with HRC elsewhere in this README, not the screens); long
runs, trees of gigabytes, and several hands sampling at once.

MCP: one tool per operation; a call returns the operation's JSON as text and as
`structuredContent`. Client configuration (for example `.mcp.json` of Claude Code):

    {"mcpServers": {"hrc": {"command": "/path/to/theta/target/release/theta-server", "args": ["mcp"]}}}

A binary moved out of the build tree needs `"env": {"THETA_DATA_DIR": "/path/to/data"}` there
(or the variable set for `http`) to find `3wh.dat`.

Desktop: `crates/theta-desktop` is a Tauri 2 shell that starts the same HTTP server inside its
process on a free localhost port and opens a window on it. It is not a workspace member (it
has its own `Cargo.lock`), so the builds above do not compile Tauri.

    cd crates/theta-desktop
    cargo run --release      # the window
    cargo tauri build        # target/release/bundle/macos/theta.app; needs `cargo install tauri-cli --version "^2"`

The page is the one a browser gets. What a webview leaves out, the shell does: a download
(a webview has no download bar, and WKWebView drops a download nobody handles) goes to the
Downloads folder under a name that is free there, and the page says where it went; a link to
another site opens in the system's browser; closing the window while a calculation runs or
results are unsaved asks first (a webview shows no "leave page?" question). The file dialogs
are the page's own and list the files of the machine, as in a browser on the same machine.
`THETA_DESKTOP_WORKSPACE=DIR` is where they start, `THETA_DESKTOP_LOG=1` prints the requests, and
`THETA_DESKTOP_SCRIPT=FILE` runs a script in the page after it loaded, for automated checks:
`crates/theta-desktop/check.js` is one (its head says how to run it and what it leaves behind).
