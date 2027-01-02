> Inherited from theta (HRC port) on 2026-12-14 and renamed for theta; see [USAGE](../USAGE.md) for the task guide.

# Server and GUI

    target/release/theta-website http                       # GUI and JSON API on http://127.0.0.1:8787/
    target/release/theta-website http --addr 127.0.0.1:0    # any free port; the address is printed
    target/release/theta-website http --root ~/hands        # the one directory the server uses (default ~/theta)
    target/release/theta-website http --addr 0.0.0.0:8787 --allow-host solver.lan   # for other machines: read the warning it prints
    target/release/theta-website mcp                        # MCP server on stdin/stdout (also confined to ~/theta, or --root DIR)

**One directory.** The server reads and writes files in one directory only, its root: `~/theta`
unless `--root DIR` names another (`--workspace` is the old name of the option). It is created
when the server starts, with `work` in it (hands not saved yet, uploads, exports on their way to
the browser) and `tmp` (the process's temporary directory: `TMPDIR`, also for the programs it
starts). The GUI's file dialogs start in the root and cannot leave it; a request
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
      "small_blind":50, "ante": 0,"equity":{"model":"icm","payouts":[50,30,20]}}'

### What an error says

`error` is the operation's own text, the same as the command line and MCP print. Where theta knows what it means to a person, the answer
has more beside it (2026-12-24; theta-runtime `error`, `fault`): `code`, a stable name to act on; `plain`, one sentence on what is
wrong; `fix`, one on what to do; `field`, the argument at fault (`"oop_range"`, `"bets.river.bet"`,
`"players.1.range"`; left out where there is none). A failed job, a failed live session or its `last` steps, and a failed
report in `report_queue`'s `done` have them too. Read `code`, not the texts: those change.

    {"error": "the OOP range is empty", "code": "range_empty", "plain": "OOP's range is empty.",
     "fix": "Add hands to it, or paste a range.", "field": "oop_range"}

| `code` | Meaning |
|---|---|
| `range_empty` | A range with no hands in it. |
| `range_text` | A range text that cannot be read. |
| `range_off_board` | Every hand of a range uses a card of the board. |
| `no_deal` | The players cannot all hold a hand of their range at once. |
| `board` | The board: too few or too many cards, a card twice, a card that is none. |
| `stacks` | The pot or a stack is not above 0, or the stacks do not fit together. |
| `blinds` | The blinds or antes. |
| `bet_size` | A bet size that cannot be read or used. |
| `rake` | The rake. |
| `payouts` | The prizes of a tournament model. |
| `seating` | A tournament model (FGS) that needs to know who sits where. |
| `fgs_depth` | The number of future hands of FGS. |
| `bunching` | The folded players' ranges (bunching). |
| `memory` | The solve needs more memory than there is, or than was allowed. |
| `gpu` | A GPU was asked for and cannot be used. |
| `strategy_only` | The file holds the strategies only (`contents: "strategy"`): a solve cannot go on from it. |
| `storage_lock` | The solve's storage cannot take a nodelock or a player model. |
| `nodelock` | A nodelock that cannot be made as asked. |
| `model` | A player model that does not exist or cannot be used or changed. |
| `gone` | A solved spot, a hand or a match the server no longer has. |
| `file_missing` | A file that is not there. |
| `file_unreadable` | A file theta cannot read: damaged, or not one of its kinds. |
| `file_kind` | A file another page or operation opens. |
| `file_version` | A file another version of theta wrote. |
| `file_parked` | A .cfr file, which theta neither opens nor saves for now ([cfr-parked.md](cfr-parked.md)), or a report ([reports-parked.md](reports-parked.md)). |
| `file_settings` | A .cfr without the settings theta writes beside it: theta needs them to open it (parked with .cfr files). |
| `file_tree` | A solve whose tree is not the one its settings give in this version of theta: solve it again. |
| `file_outside` | A file outside the folder the server may use. |
| `stopped` | Stopped before there was anything to show. Not a failure. |
| `bad_request` | Arguments the operation does not take: a program's mistake, not the user's. |
| `file_there` | A file is there already, and the call does not say that it may be written over (`"overwrite": true`). |
| `value` | A value its field does not take: a text where a number belongs, a number outside its range, a word that is none of its words. |
| `broke_down` | The solve gave values that are not numbers. |
| `internal` | A bug in theta. |

An error without a `code` has its text only. In the code, whoever makes an error says it:
`Err(said::gpu().error("gpu_share 2: between 0 and 1"))`, or it is the `fault` of a topic's own error type (`theta_postflop::deals::NoDeal`; the design: `crates/theta-runtime/src/error.rs`); every sentence is in
`crates/theta-runtime/src/fault/said.rs`. The app shows `plain` and `fix`, marks the form's field and keeps the text behind "Details"
(`js/problem.js`, `showProblem` and `toast` in `js/ui.js`; no screen reads an error's text to find out what happened).

**What runs.** `GET /api/jobs` lists it, newest first: `{"jobs": [{"kind", "id", "operation", "state", "stopping", "started", "caller_waits", "progress", "about", "amounts"}]}`.
`kind`: `job` (a job, or an operation somebody waits for the answer of: `caller_waits`), `live` (a hand kept in memory) or `report` (a flop
report of the queue). `state`: `waiting`, `running`, `idle` (a live hand that calculates nothing now), `done` or `failed`; `started`: ms since 1970,
null while it waits. What it was asked, so that a page that was loaded again can show it: `GET /api/jobs/<id>/arguments`, `GET
/api/live/<id>/arguments`, and `report_queue`'s action `arguments`. Each is stopped where it lives: `POST /api/jobs/<id>/cancel`, `POST
/api/live/<id>/cancel`, `report_queue`'s `stop` with its `id` (`remove` while it waits). A plain call stops when its caller goes away (a closed page, a
program's own time limit). Calls over MCP by stdio run in a program of their own and are not in the list.

A long calculation can run as a job, to be watched and stopped (`theta_api::control`):
`POST /api/jobs/<operation>` with the arguments answers `{"job": n}` at once; `GET /api/jobs/<n>`
returns `{"state": "running" | "done" | "failed", "stopping": false, "progress": {..}}` (`stopping`: it was told to stop
and is at the end of what it cannot leave half done, one iteration of a large tree at most) and, when it is over,
`"result"` and `"text"` (or `"error"`); `POST /api/jobs/<n>/cancel` stops the sampling, and the
job ends as `"done"` with what it has and `"cancelled": true` in its result; `DELETE
/api/jobs/<n>` forgets a finished job. `progress` is what the Monte Carlo sampling last reported
(see "Time left and progress"); of the enumerated engine, `phase` `"enumerated"` with `iteration`,
`total`, `fraction`, `status` `"Iteration n/N"`, `max_exploit` (HRC's "Max. Exploit": the largest
exploitability of a player in the display unit, measured a few times a second) and `step` (null
for the first run, else the index of the `iterate` step of `steps` that is running; those are
reported and stopped like the first run), and a cancelled run returns the result of the
iterations it did.

Flop reports have a queue of their own beside the jobs (`report_queue`, `crates/theta-study/src/report_queue.rs`): one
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
| `POST /api/live/<id>/steps` `{"steps": [..], "wait", "view"}` | does the steps (as `steps` of `nash`) to the hand as it is: 202 and the status, 409 while the session calculates. With `wait` the answer comes when they are done (400 with `error` and `status` if one was refused), with `view` (an object: what the answer shows, as the body of `/result`; `{}` for the usual) it carries `result` and `text` too. Steps without an `iterate` are done together or not at all; with one, in order up to the first that is refused or cancelled |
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
| `GET /api/live/<id>` | as above, and `engine` `"monte_carlo"`, `work`, `dirty` (changes the working file does not have), `written_ms`, `autosave_seconds`, `readers`, `deals`, `save_waits` (a save was asked for and waits until a group of rare spots is done, up to half a minute); `progress` is that of a sampling job, `last` `{"error", "cancelled", "ci", "warnings", "deals", "range_warnings"}` |
| `POST /api/live/<id>/run` with the arguments of `load` without `path` and `save`, and `"wait"` | what `load {"path": W, .., "save": W}` does to the working file W, done to the hand in memory: 202 and the status; with `wait` 200 and the status with `result` and `text` (what `load` returned), or 400 with `error` and `status`. 409 while it calculates; refused while an operation reads the hand |
| `POST /api/live/<id>/result` with `load`'s arguments that change nothing (`detail`, `display`, `full`, `runout`, `export`, `save_viewer`) or `check_branch` | what `load` shows of the hand (`check_branch`: the warnings of a run on that subtree); during a run, the hand between two chunks of 25,000 deals |
| `POST /api/live/<id>/save` `{"path", "viewer", "precision"}` | writes the hand (default: to the working file; also during a run); the path's extension picks the format (`.theta` or none: theta's, `.hrcz`: HRC's); `"precision": "strategy16"` (a `.theta` only) keeps the average strategies in 16 bits. A hand of the enumerated engine: `path` is needed, a `.theta` file; `POST /api/live` with its `path` opens it |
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
summary alone. The GUI asks for what is on screen (`nodes` in `app/js/solve.js`). Checked by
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
was a result` (`theta_preflop::interrupt::STOPPED`; from the reading of a file with the file's name
before it): there is nothing to return. Its `code` is `stopped`, and the GUI shows it as a note, not as an error. (The
sampling of a whole tree reports the phase `"tree"` too, without `building`.)

Files, for the GUI's dialogs (`crates/theta-server/src/files.rs`). The server runs on the machine
that holds the hands, so these read and write that machine's disk, inside the root only (a path
elsewhere is answered 403):

| Request | Answer |
|---|---|
| `GET /api/fs/info` | `root`, `workspace` and `home` (all the root: `--root DIR`, default `~/theta`), `work` (the server's own directory for hands not saved yet and for uploads: `work` in the root), `open` (`work/open`: the 3-way solves a page shows and nobody saved; the page deletes its own when no window shows them, the server after 7 days, and nothing else is ever deleted there), `separator` |
| `GET /api/fs/list?path=DIR[&hidden=1]` | `path`, `parent` (none at the root), `entries` (`name`, `path`, `dir`, `size`, `modified`, `kind`: what a `.theta` file holds, `preflop`, `postflop` or `multiway`), directories first |
| `GET /api/fs/stat?path=P` | `exists`, `dir`, `size`, `modified` |
| `GET /api/fs/download?path=FILE` | the file as an attachment |
| `POST /api/fs/upload?name=NAME` | the body is put into `work`/uploads under a name not yet used there: `path`, `size` |
| `POST /api/fs/upload?path=FILE[&overwrite=1]` | the body is written to that file; 409 if it exists and `overwrite` is not set. Up to 512 MB |
| `POST /api/fs/mkdir` `{"path"}` | creates the directory |
| `POST /api/fs/move` `{"path", "to"}` | renames or moves a file or folder; 409 where `to` exists |
| `POST /api/fs/delete` `{"path"}` | deletes a file, or a folder with nothing in it; never one Theta needs (`work`) |
| `POST /api/fs/remove` `{"path"}` | deletes a file inside `work`; 403 anywhere else |

`GET /api/server` reports the server process: `version`, `pid`, `cores`, `memory`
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

One interface uses the server: the **theta app** (`/app/`, files in `crates/theta-server/web/app/`). `/` sends
the browser there (302). The older interfaces (Classic, the HRC-style application that was at `/`, Studio at
`/studio/`, Lab at `/lab/` and the first postflop page at `/postflop/`) were merged into it and removed on
2026-12-16 (refactor phase 5; the function-by-function inventory is
`results/gui_merge_2026-12-16/inventory.md`). Their addresses send the browser to the matching page of the app:
`/studio/…` to `#/preflop`, `/postflop/…` to `#/postflop`, `/lab/…`, `/index.html` and `/?classic` to the start
page; a link's `#page` comes along (Classic's `#ranges` opens the range editor). A path ending in `/` is served its
directory's `index.html`.

The app's pages (hash routes; keys in brackets): Start (`#/`), Preflop (`#/preflop`, P), Postflop (`#/postflop`,
F), Ranges (`#/ranges`, R), Play (`#/play`, G), My hands (`#/hands`, M), Models (`#/models`, O), Tools
(`#/tools`, K), Files (`#/files`, D), Import (`#/import`, I) and Help (`#/help`). My hands, Practice and Models are paused
(`js/paused.js`). How to use them:
[USAGE.md §14](../USAGE.md#14-gui-http-api-and-mcp-server); design and screens: [GUI.md](../GUI.md).

Its modules (plain ES modules, no build step, nothing from the network):

| Module | What |
|---|---|
| `main.js` | shell (top bar, ⋯ menu, update line, restart note), router, global keys, leave and desktop-close guards |
| `ui.js`, `menu.js`, `settings.js`, `api.js` | DOM helpers, formats, dialog (and, for every modal dialog, close on a click outside, with "Discard changes?" first where work would be lost), jobs; popup menus; the settings (this browser); the HTTP API (operations, jobs, live sessions, files, update) |
| `gridnumber.js` | a number that fits its grid cell: fewer decimals, then smaller type, then "12.3k" |
| `range.js`, `actions.js`, `rangeviewer.js`, `fit.js`, `sidebyside.js`, `trainer.js` | hand classes and combos; the fixed action colours; the grid component (modes, EV heat, combos, copy); every grid's size fitted to the window's height; side by side; the quiz |
| `preflop.js`, `spotform.js`, `spot.js`, `cash.js`, `treeform.js`, `mttstacks.js`, `structpick.js` | the Preflop page; its spot form; the nash arguments of a tournament / cash spot; the betting tree; MTT stacks; structures in the form |
| `solve.js`, `hand.js`, `handdata.js`, `nodecmds.js`, `pftree.js`, `boardview.js` | preflop solving on live sessions (run options, continue, locks, compare with chip EV); the hand model; actions and ranges of a view; node commands and the node menu; the decision tree view; postflop decisions of a full tree on a board |
| `handtools.js`, `handkit.js`, `exports.js`, `plots.js`, `linechart.js`, `gridpng.js`, `samplers.js`, `postflopcalc.js`, `branches.js` | the Hand ▾ menu: saves, exports, plots, line EV sampling and bunching, postflop calculations, branches |
| `postflop.js`, `postflop/*.js`, `boardtext.js`, `study.js`, `exploit.js`, `report.js`, `turncards.js` | the Postflop page and its parts (the spot form, solving, nodelocks, one decision, the Sims screen, ...; `onScreen` is the open spot, `pageParts` what they do for one another); a board as text and its shorthand; study tabs; exploit tools; flop reports; turn cards |
| `autosizing.js`, `autosizingmodel.js` | the Auto sizes screen (`postflop_auto_sizing`); its request, progress and tables (no DOM) |
| `editor.js`, `libmanager.js` | the range editor; the saved-ranges and structures library manager (`library_edit`) |
| `tools.js`, `icm.js`, `bubble.js`, `equitytool.js`, `badugitool.js`, `structures.js`, `apiconsole.js`, `heat.js`, `ask.js` | the Tools page: ICM, bubble factors, range equity, Badugi Play, last-round solve, and ranking, structures, API console; heat scales; small path dialogs |
| `files.js`, `filebrowser.js`, `library.js` | Open / Save with a browser of the theta folder (upload, new folder, download), recent files; the Files page |
| `importer.js`, `tracker.js`, `myhands.js` | the Import page (hand histories, tracker rows, Quick analyze); My hands |
| `play.js`, `models.js` | Play vs theta; player models |
| `home.js`, `help.js`, `settingsdialog.js`, `about.js`, `update.js` | the start page; Help; Settings (⌘,); About; the update line and Check for updates |

The files in `crates/theta-server/web/` are compiled into the binary (`src/http.rs`, `ASSETS`; the test
`every_web_file_is_embedded` fails when one is missing there). With `THETA_WEB_DIR=crates/theta-server/web` they
are read from disk on every request instead, for work on the GUI.

A preflop hand is solved in a live session (`/api/live`): an enumerated (push/fold or exact) hand runs on it in one
piece and takes node commands as steps (`/steps`); a Monte Carlo hand samples there (`/run`, with `steps` for node
commands, `solve_branch` and `add_branch`) and is written to a working file in the server's work directory every few
minutes (Settings, "Write the working file every", default 5; the user's file changes only on Save). The page reads
only the decisions it shows (`nodes`). After a reload it finds the session again, or opens the working file. A saved
hand is opened from the file (`load` with `lazy` and `nodes`) and read whole only when it is sampled further.

**Checked** (2026-12-16): `results/gui_merge_2026-12-16/smoke/` loads the app's modules in jsdom (node, no browser)
against a running `theta-website` and drives every page and dialog, one node process per page (29 pages: start,
ranges, preflop push/fold and Monte Carlo with every node command and run option, cash, postflop, exploit tools,
reports, My hands, Play, Models, Tools, the range editor and its library, structures, the spot form and betting tree,
MTT stacks, the Hand menu's exports, plots, samplers, postflop calculations and branches, Files, Import, tracker
import, settings, help and update); each counts its checks and fails on any runtime error. `node run.mjs` there,
with the server started as its README says. `node layout.mjs` there checks the layout in headless Chrome (every range
grid fits the window at 1280x720 to 1920x1080, one light theme): `results/ui_light_ranges_2026-12-16/`. Seen on screen: [GUI.md](../GUI.md), "Testing".


MCP: one tool per operation; a call returns the operation's JSON as text and as
`structuredContent`. Client configuration (for example `.mcp.json` of Claude Code):

    {"mcpServers": {"hrc": {"command": "/path/to/theta/target/release/theta-website", "args": ["mcp"]}}}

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
another site opens in the system's browser; closing the window while
a solve runs asks first (a webview shows no "leave page?" question). The file dialogs
are the page's own and list the files of the theta folder, as in a browser on the same machine.
`THETA_DESKTOP_WORKSPACE=DIR` is where they start, `THETA_DESKTOP_LOG=1` prints the requests, and
`THETA_DESKTOP_SCRIPT=FILE` runs a script in the page after it loaded, for automated checks:
`crates/theta-desktop/check.js` is one (its head says how to run it and what it leaves behind).
