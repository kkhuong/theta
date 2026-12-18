# GUI merge: one GUI (refactor phase 5, 2026-12-16)

Kevin's decision (2026-12-15): the theta app (`/app/`) is the one GUI. What only the older views had was ported into it,
then Classic (`web/index.html` + `web/js/`), Studio (`web/studio/`), Lab (`web/lab/`) and the first postflop page
(`web/postflop/`) were deleted with their server assets. Plan: [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md).

| File | What |
|---|---|
| `inventory.md` | every function, screen, tool and key of the older views against the app, before porting (42 in the app, 147 missing, 27 obsolete with reasons), and the status after the port |
| `smoke/` | the jsdom smoke run of every app page and dialog (below) |
| `coverage.mjs` | which API operations and argument keys the app sends that no `golden_api` case uses (`node coverage.mjs`) |

## How it was done

Five work streams in one worktree, each owning its files (W1 preflop solving, locks and the browser; W2 the Hand
menu's tools; W3 the spot setup; W4 the Tools page and the range editor; W5 shell, files and import), after the app's
own copies of the modules it had imported from Classic and Studio, a popup menu, a settings store and the Preflop
hook for the Hand menu. Then: one meaning of the tournament unit setting, one structure picker, the stylesheets merged
into `app.css`, the old views deleted, `/` and the old addresses redirected (302) to the app, the server tests
rewritten for the app (`serves_the_app_and_every_module_it_imports` walks every module from `main.js`, lazy pages
included), `crates/theta-desktop/check.js` rewritten for the app.

Bugs found on the way (in the app before the merge): the Postflop page's tree memory line never showed (the server
says "needs about N MB", the page looked for "needs N MB"); saving an opened hand to its own format called an
operation that does not exist (`duplicate`; it is `duplicate_hand`).

## Smoke run

    # a server that serves the web files from this checkout (any port; 8799 is the default of the scripts)
    THETA_WEB_DIR=crates/theta-server/web target/release/theta-server http --addr 127.0.0.1:8799 --root /some/scratch/dir
    cd results/gui_merge_2026-12-16/smoke && npm install      # jsdom, once
    node run.mjs                     # every page; or: node run.mjs preflop w1-mc
    SMOKE_SERVER=http://127.0.0.1:PORT/ node run.mjs ...

Layout (2026-12-16): jsdom has no layout, so `layout.mjs` renders the app in headless Chrome over the DevTools
protocol (no npm package) and checks that every range grid fits the window at 1280x720, 1280x800, 1440x900 and
1920x1080, and that the page stays light with the system in dark mode; see its head and
`results/ui_light_ranges_2026-12-16/README.md`.

    SMOKE_SERVER=http://127.0.0.1:PORT/ node layout.mjs [view ...]      # LAYOUT_SHOTS=dir for screenshots

Each page runs in its own node process (fresh jsdom and storage), counts its checks and fails on any runtime error
(window errors, unhandled rejections, `console.error`). `run.mjs` first copies `my_hands.txt` and `rows.json` into the
theta folder through the API. Settings of the run below: `THETA_THREADS=4` on the server, macOS 26 on the M3 Pro.

Result (2026-12-16, after the old views were removed): **29 pages, 489 checks, all pass, 0 runtime errors.** After
the one light theme and fitted grids (same day, `results/ui_light_ranges_2026-12-16/`): 29 pages, 502 checks, all pass,
0 runtime errors; `layout.mjs`: 49 view/size lines, all pass.

| Page | Checks | What |
|---|---|---|
| home | 20 | start page, nav, shortcuts dialog, one light theme (no dark rule in app.css, `only light`, no theme.js, no switch, a stored theme forgotten; 2026-12-16), every route loads |
| ranges | 7 | range editor: link, rules, undo, suit filter, top 10% |
| preflop | 9 | final-table push/fold ICM solve, walk, lock a frequency, replies, Backspace / Home, quiz |
| cash | 4 | heads-up cash solve, open raise, Flop after Call → Postflop |
| postflop | 10 | river spot: memory line, solve, walk, lock as is; turn spot: chance node, deck, ← →, Backspace |
| exploit | 15 | best response and Why views, lock chips, undo / redo, re-solve, trust sweep, blockers, filters, height |
| report | 6 | flop report on 13 flops, by hand class; Turn cards |
| hands | 5 | My hands: paste, review, replay, leaks, stats, trend |
| play | 9 | Play vs theta: two hands, history, session; tournament with pause / resume |
| models | 4 | player models: list, editor, copy, delete |
| w1-mc | 44 | 3-player Monte Carlo tree: run options, convergence, every node command on a full tree, node keys, grid modes, unit, panels, tree view, ▾ branch menu, board view, ⌘S and the unsaved question |
| w1-pushfold | 23 | CFR+ run options, exploit column, EV modes, paste strategy, best response, seat jump, tree column, node menu, compare with chip EV, ⌘O |
| w2-mc | 37 | Hand menu on a full tree: CSV, grid PNG / HTML, range, strategies, Pio, histories, quick graph, line EV, bunching, bubble factors, viewer save, setup, download, rename, hand history, Alt+Shift keys |
| w2-plots | 20 | push/fold: the four node plots, quick graph, grid PNG, bubble factors, Pio |
| w2-tree | 17 | solve selected branch, add a branch, change abstraction, add postflop data, create a postflop calculation |
| w3-tournament | 27 | seats, button moves, hand history fill, ante order, straddle, dead SB, FGS depth, PKO share; solves |
| w3-mtt | 15 | MTT stacks typed, generated, summary, chart; solves |
| w3-structures | 10 | structure picker, save, load from a file; solves |
| w3-tree | 25 | betting tree: simple / advanced / scripted, sizing checks, settings files, preview; enumerated and MC solves |
| w3-cash | 12 | cash form additions, engine, abstraction by class, the handoff from Import; solves |
| w3-postflop-form | 13 | postflop caps (sent as `caps`), board shorthand, ⌘S / ⌘O |
| w4-tools | 32 | ICM, satellites, bubble factors, equity (3 ranges), API console |
| w4-editor | 27 | shift-click, fills, filter by edge, EV grid, warnings, saved-ranges manager |
| w4-structures | 18 | structures manager: copy to custom, new, rename, copy / paste, move, import / export, delete |
| w5-shell | 30 | ⋯ menu, settings, about, help, update check, leave and desktop-close guards |
| w6-dialogs | 21 | a click outside a dialog closes it (shared and bespoke dialogs); a drag from inside to outside and a press outside released inside do not; a dialog that refuses Escape stays; the range editor and Settings ask "Discard changes?" (Keep editing, a click outside the question, Discard); an edited option-only dialog (Quick analyze) closes without asking (2026-12-17) |
| w5-files | 21 | Files page, upload, download, Import handoff; Open / Save browser, New folder, overwrite question |
| w5-import | 21 | Import: files, paste, filters, history, Quick analyze, Open in Preflop |
| w5-tracker | 9 | tracker SQL preview, rows imported |
| w5-myhands | 7 | several files, a file of the theta folder, Solve in Preflop |
| w7-stale | 10 | a result the form no longer matches (`spot_fingerprint`, `app/js/stale.js`): Postflop pot edited -> stale, back -> current, accuracy only -> current; Preflop Final table solved, then the Cash form -> stale (2026-12-17, results/pack_ranges_fix_2026-12-17) |

## Golden coverage

`node coverage.mjs` reads every operation call in `app/js/*.js` with the argument keys written at the call site and
the golden cases' arguments. Before: every operation had a case, but 11 operations were called with keys no case used,
and no case at all exercised what the GUI sends through live sessions (views with `lazy` / `nodes` / `detail` /
`display`, node-command `steps`, `plots`, `export`, `save_viewer`, `reset` / `sampling`, `solve_branch`). Added (new
files only; no existing expected output re-recorded):

- `gui_nash_session`: `nash` with a view, locks and the other steps (lock by range, unlock, set strategy, best
  response, iterate with CFR+ and a seed), the four plots, CSV and HTML exports (and the first-action refusal).
- `gui_load_session`: `load` of a saved Monte Carlo hand with a lazy view, an export, a viewer save and its export,
  node commands (lock as played, frequency lock, prune, reset), samples with reset and sampling, a selected branch.
- `gui_misc_args`: `duplicate_hand` with `overwrite`, `ev_graph` with `factor`, `hand_config` from `settings`,
  `hand_histories` to a file, `json_export` of selected nodes on a board, `pio_export` to a file, `import_hands`,
  `review_hands` and `tracker_import` with text, `postflop_solve` with `memory_mb`.

After: 57 operations, 0 without a case, 0 argument keys without a case. The server-level endpoints the GUI uses
(`/api/live`, `/api/jobs`, `/api/fs/*`, `/api/update*`, `/api/server`, `/api/operations`) are covered by theta-server's
tests (`tests/http.rs`, `tests/update.rs`).

## Server and API tests

`cargo nextest run --cargo-profile fast-test -p theta-server -p theta-api` (2026-12-16, machine load average 45-85
from other agents' builds): 286 tests, 284 pass. Every theta-server test passes (including
`every_web_file_is_embedded`, `serves_the_app_and_every_module_it_imports`, `serves_the_gui`); the three new golden
cases pass. The two failures are timing-dependent and outside the GUI:
`report_queue::tests::one_at_a_time_remove_stop_and_estimate` ("the queue did not finish"; passes alone) and the
`postflop_report_queue` golden, whose step 6 records the queue's time estimate as text ("Takes about 2 s" recorded,
7-13 s under this load): that text is not masked by the golden normalisation, so it fails on a loaded machine
whatever the code. Not changed here (re-recording is not allowed in a refactor phase); worth masking in theta-api.
Doctests: none in either crate.

## To look at by eye (nothing of the merge has been seen in a browser yet)

Light and dark, 1440 px and 1100 px (and 820 px where noted):

1. Preflop spot form with every folding section closed, then all open: 10 seats with PKO bounty / paid columns and the
   ⋯ column at 1100 px; the betting tree's advanced sizes and the postflop table in the 260-300 px column (it scrolls
   sideways); the MTT stacks distribution chart; the "?" help circles.
2. Preview tree dialog (tree, counts, memory rows) and the structure picker list.
3. Preflop browser: the Grid / Tree switch and the unit switch in the node row; the tree view's columns, focus ring
   and faint unused rows; the ▾ after each line step; lock icons on actions and steps; EV vs fold / vs best heat and
   Continuation; the board view's deck (suit colours in dark) and per-combo table.
4. Node menu (right-click a cell / action / step / tree row) and the Hand ▾ menu: group headings, greyed items,
   key hints, position near the window's edges.
5. Side panel length on Preflop at 1024-1100 px (players, table, compare with chip EV, hand settings).
6. Run options dialog, the convergence line, the planner's "Stop at" line during a long full tree.
7. Hand menu dialogs: export range preview (iframe), grid PNG (white background), quick graph and node plots,
   line EV sampling and bunching charts, create postflop calculation at 820 px, the Stop dialog of a branch run.
8. Tools page: BF / RP heat grid at 10 seats, equity by hand grid, library manager rows (indent, marks, drop lines),
   the API console layout.
9. Range editor: the grown tools column, the EV view when opened from a lock.
10. Top bar ⋯ menu, the update line under the restart note, Settings (long, scrolls; the FGS rules table), About,
    Help (two columns, highlighted topic).
11. Open / Save dialogs with the file browser at 640 px; the Files page at 1440 and 760 px.
12. Import page: three panes, verdict dots, the Nash grid, the filters row wrapping, Quick analyze and tracker dialogs.
13. Postflop page: the caps fields and the board-shorthand hint and error state.
14. The desktop app (`crates/theta-desktop`, `THETA_DESKTOP_SCRIPT=check.js`): not run here.

## The flaky `w1-mc` page (2026-12-17, slot a)

Cause: the page waited for "not solving" (`idle()`: no Stop button and a decision on screen) after a click, and slept a
fixed time. A command goes on after its click: the page reads the nodes, then runs the command, and only then draws; "not
solving" is also true before it starts. So under load `idle()` returned at once and the check ran before the command
had finished: Unlock all (1M-sample re-run after the click) was checked 500 ms later with the locks still drawn; the
next command ("Reset strategies" after "Set strategy") hit "Wait for the solve to finish" because Set was still running;
the fixed sleeps before "Enter goes to the decision", the branch menu and the Raise / Fold / Call walk likewise. Nothing in
the app was wrong. Fix (no retries): the harness records every toast (`t.toasts`, `t.toastAfter(mark, re)`), the page
waits for each command's own toast and then for what it draws (locked buttons gone, the line changed, the menu there).
Before: 3 of 5 runs failed (unlock all / reset strategies), later 5 of 36 failed on the sleeps. After: **36 of 36
pass** (two runs in parallel against one server, machine load average 17-25 from other agents and test builds),
44 checks each. `w1-mc` now has 44 checks.
