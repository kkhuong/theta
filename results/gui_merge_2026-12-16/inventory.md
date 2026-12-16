# GUI merge inventory (phase 5, 2026-12-16)

Every function, screen, tool and key of the older views (Classic `web/index.html` + `web/js/`, Studio `web/studio/`,
Lab `web/lab/`, the first postflop page `web/postflop/`) against the theta app (`web/app/`), before porting.
Kevin's decision (2026-12-15): the app is the one GUI; what only the older views have is ported, then they are
deleted with their routes.

Status: **in app** (where), **missing** (ported in this change, by work stream), **obsolete** (with the reason).
Work streams: **W1** preflop solving, locks and the strategy browser; **W2** hand tools (exports, plots, samplers,
branches, postflop calculations); **W3** spot setup (tournament / cash forms, betting trees, MTT stacks, structures;
the postflop form's caps and board shorthand); **W4** Tools page (ICM, bubble factors, equity, structures manager,
saved ranges manager, range editor extras, API console); **W5** shell, files and import (update, about, settings,
desktop, help, file browser, Files page, hand-history import, tracker import, review extras).

Done before the inventory (not features): the app's own copies of the modules it imported from Classic and Studio
(`api.js`, `hand.js`, `spot.js`, `cash.js`, `solve.js`, `handdata.js` = Studio's results helpers, `openFile` in
`files.js`, `theme.js`), a popup menu (`menu.js`), the settings store (`settings.js`), the Hand ▾ hook on Preflop
(`handtools.js`) and the Tools / Files / Import page stubs.

Counts are at the end.

## 1. Shell, menus and navigation

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Classic bootstrap, module registry, tabs restore | Classic index.html, main.js | `GET /api/operations` | obsolete | Classic's start-up; the app's router is `main.js` |
| Legacy hash links `#ranges`, `#icm`, `#api` | Classic main.js | – | obsolete | Links of the first one-page GUI; the server redirects old pages to the app instead |
| Menu bar (File / Hand / Tools / Window / Help), narrow ☰ menu, toolbar | Classic shell.js, commands.js, widgets/menu.js | – | obsolete | Classic's command infrastructure; every command has its own row below |
| Command registry, chord keys (`Ctrl+H R`), key-conflict check, Mac Option rule | Classic commands.js | – | obsolete | The app's keys live in `main.js` and each page's `onKey` |
| Workspace tab strip, several hands and tools open at once (←→, Delete, middle-click, Close others) | Classic shell.js, workspace.js | – | obsolete | One spot per page by design (GUI.md); Open / Save and Recent switch quickly |
| Dock: views as tabs in left / right / bottom, drag, splitters, layout per browser; Window > Show View / Move / Hide / Reset Layout | Classic hand-dock.js | – | obsolete | The app's fixed three-pane layout |
| Status line: message, selected range, running jobs, ETA, Cancel | Classic shell.js | – | in app | `main.js` `setStatus` + each page's progress and Stop |
| Run chip in the top bar ("Solving 42%") | Studio app.js, Lab app.js | – | in app | `preflop.js` → `setStatus` with a mini bar and the server's memory |
| Theme (system / light / dark, `pie.pref.theme`) | Classic shell.js, Studio theme.js, Lab | – | in app | `main.js`, key T; `theme.js` before first paint |
| Interface switch buttons and the remembered choice (`pie.ui`) | Classic shell.js, Studio, Lab, `js/ui-choice.js`, app "Other views" | – | obsolete | One GUI; old URLs redirect to the matching app page |
| Studio / Lab frames, side nav, collapse, icons, hero matrix, home tiles | Studio app.js, Lab app.js, icons.js | – | obsolete | The app's top bar and start page |
| Leave-page warning while solving / unsaved (`beforeunload`, pref `confirmLeave`) | Classic help.js, Studio app.js, Lab app.js | – | missing | W5: `main.js`, using the pages' busy / unsaved state |
| Desktop shell: `window.pieDesktop.requestClose()` (ask before closing while busy) and the `theta-desktop-download` toast | Classic desktop.js, Studio, Lab | – | missing | W5: `main.js` (theta-desktop calls both) |
| Forms remembered across visits (`studio.forms`, `lab.*`) | Studio, Lab | – | obsolete | The app remembers its own forms (`preflop.tForm` / `cForm`, `postflop.form`) |
| Studio / Lab / Classic recent lists (`studio.recent`, `pie.recent`) | Studio recent.js, Classic state.js | – | obsolete | Browser-local lists; the app keeps `app.recent` (12) on the start page and in Open |

## 2. Files and hands

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| New Monte Carlo hand (Alt+M) / New enumerated hand (Alt+N) | Classic files.js → wizard | `hand_config` | in app | Preflop: Tree = Full tree / Push-fold (W3 adds the engine choice for any tree) |
| Start hand from a save file (setup filled from .theta / .hrcz / .hrcv / .json) | Classic files.js | `hand_config` | missing (partial) | W3: a `.json` setup fills the form for editing instead of solving at once ("Edit setup" in Open) |
| Load hand for more calculation (copy to the work dir), View hand (read-only, .hrcv) | Classic files.js | `hand_config`, `duplicate_hand`, live | in app | Preflop Open… → `openFile` → `solve.js` (live session on a work copy) |
| Recent files submenu | Classic files.js | – | in app | `files.js` `recent`, start page Continue |
| Remove a file from the recent list | Studio files.js | – | missing | W5 |
| Save (Ctrl+S), Save As (Ctrl+Alt+S): theta, theta 16-bit, .hrcz, Hand Config .json | Classic files.js | live save, `convert`, `hand_config` | in app | `files.js` `saveDialog`; keys Ctrl+S / Ctrl+O missing → W1 |
| Save Viewer File (.hrcv) | Classic files.js | live save `{viewer}` / `load {save_viewer}` | missing | W2: in the Hand menu |
| Save a full tree's setup as .json | Classic files.js | `hand_config {save}` | missing | W2: Hand menu "Save setup (.json)…" |
| Download to this computer | Classic files.js, filepicker.js | `GET /api/fs/download` | missing | W5: file browser + Files page; W2: Hand menu |
| Rename hand (Ctrl+H R) | Classic files.js | `rename_hand` | missing | W2 |
| Duplicate hand | Classic files.js | `duplicate_hand` | obsolete | Save As covers it with one spot per page |
| Close / Close all hands, unsaved question on close | Classic files.js | live DELETE | obsolete / missing | Close is obsolete (no tabs); the unsaved question becomes the leave warning (W5) and a question before replacing an unsaved full tree (W1) |
| Session restore after reload | Classic files.js, Studio solve.js | live status, `fs/stat` | in app | `solve.js` `restore()` (one solve) |
| Show file location | Classic hand-editor.js | `fs.info` | obsolete | The app's Save / Open dialogs show the paths |
| File dialog browsing the server's disk (filters, hidden, New folder, Upload…, multi-select, overwrite confirm) | Classic widgets/filepicker.js, Studio ui.js pickFile, Lab library.js | `fs/list`, `fs/stat`, `fs/info`, `fs/mkdir`, `fs/upload` | missing | W5: a browser in the app's Open and Save dialogs (folder pick, New folder, upload, overwrite warning, "also download") |
| Files page: every file under the theta folder, search, tabs (solved hands / spots / other), open, download, drop-to-upload, save the current solution | Lab library.js (`#/files`), Studio files page | `fs/list` (recursive), `fs/download`, `fs/upload`, `hand_config` | missing | W5: `library.js` (`#/files`, D); Lab's list missed `.theta` (fixed in the port) |
| Hand History panel: attach / replace / copy / remove a history kept with the hand | Classic hand-history.js | `import_hands` | missing | W2: Hand menu "Hand history…" |
| Viewer Mode… (what works on a viewed hand) | Classic viewer.js | – | obsolete | An info dialog about Classic's command availability |
| Per-combo strategies of a viewer save after the flop | Classic viewer.js | `json_export {scope:'selected'}` | missing | W1 (board view of postflop decisions) |

## 3. Preflop setup (the hand wizard, Studio's and Lab's forms)

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Wizard frame: steps, Back / Next, Finish (build only), Finish and run | Classic wizard.js | – | obsolete | The app's one form + Solve; "build only" is the Preview below |
| Equity-model check when leaving page 1 ("Calculating Equity Model") | Classic wizard.js | job `tree_preview` | obsolete | The app checks at Solve and in the memory line |
| Presets (final table, bubble, satellite, PKO; cash WA 1-3, 3-5-10) | Studio spot.js / cash.js, Lab home | – | in app | `preflop.js` |
| Hand / spot name | Classic wizard-basic.js, Studio spot.js | – | missing | W3 |
| Stacks per seat in bb; players 2–9 | all | – | in app | `seatsTable` |
| 10-max and "Auto" players | Classic wizard-basic.js | – | missing | W3 (10 players) |
| Stacks in chips with a BB column; cash "In BB" column | Classic, Studio cash.js | – | missing | W3: a bb / chips column beside the stack |
| Row tools: duplicate, delete, move up / down, move to seat; add player; Button ← / →; clear all stacks | Classic wizard-basic.js | – | missing | W3 |
| Stack summary (average, shortest, biggest) | Studio spot.js | – | missing | W3 |
| Cash: one stack for every seat ("Give everyone this stack") | Studio cash.js | – | missing | W3 |
| Paste a hand history to fill stacks, blinds, antes, straddle, bounties (pick one of several hands) | Classic wizard-basic.js | `import_hands {text, include_text}` | missing | W3 |
| Small blind, big blind, ante | all | – | in app | Tournament: SB and ante in bb (BB = 1); cash: SB / BB in $ |
| Ante type: regular / BB ante (ante first) / BB ante (blind first, `bb_blind_first`) | Classic wizard-basic.js | – | missing (partial) | W3: the third choice |
| Straddle off / single / double / button; tournament straddle | Classic wizard-basic.js | – | missing (partial) | W3 (cash has a checkbox) |
| Cash: third blind of 2 bb as a toggle | Studio cash.js | – | missing | W3 |
| Dead small blind (SkipSB) and moving vs dead button | Classic wizard-basic.js | – | missing | W3 (`skip_sb`, `moving_button`) |
| Chip EV raked (rake %, cap, no flop no drop / GG / full) | Classic, Studio cash.js | – | in app | Cash "Rake and caps" |
| ICM, FGS, satellite (seats, seat value), MTT ICM (players left, field average) | all | `mtt_stacks` | in app | `preflop.js` model segment |
| FGS: players left locked to the table; auto depth note ("N hands ahead") | Studio spot.js | `fgs_depth` | missing | W3 (reads the depth rules in `settings.js`) |
| FGS manual depth 1–19, 3-way pots from depth N, increase blinds at depth N (`next_level`) | Classic wizard-basic.js | – | missing | W3 |
| Satellite valued with FGS (`satFgs`) | Studio spot.js | `fgs_depth` | missing | W3 |
| Payouts text with "N places paid, total" | Classic, Studio | – | in app | "Payouts, 1st place first" + bubble line |
| Fill a typical payout curve (places paid, prize pool) | Studio spot.js `typicalPayouts` | – | missing | W3 |
| Pick a structure (built-in and custom tree, filter, paid and bounty columns) | Classic wizard-basic.js `pickStructure` | `structures` | missing | W3 (picker); W4 owns the Structures manager |
| Load a structure from a file (HRC JSON / SharkScope); Save current as; Clear | Classic wizard-basic.js | `structure` | missing | W3 |
| Bounties: KO amount; PKO per seat; mystery (pool, envelopes); average bounty elsewhere | all | – | in app | `preflop.js` bounty select |
| PKO share paid directly (factor) and KO-P$ column | Classic wizard-basic.js | – | missing (partial) | W3 (the factor is fixed at 0.5 today) |
| Mystery "one knockout is worth $X" line | Studio spot.js | – | missing | W3 |
| MTT stacks page: other tables' stacks typed or pasted, Copy / Paste / Clear | Classic wizard-mtt.js | – | missing | W3 |
| MTT live summary (players, chips, averages, bounty pool) and discrepancy warning | Classic wizard-mtt.js | `mtt_stacks` (summary) | missing | W3 |
| Stack distribution chart (bb by percentile, other vs active) | Classic wizard-mtt.js | – | missing | W3 |
| Generate MTT stacks: total chips ↔ players ↔ average, randomize, shape | Classic wizard-mtt.js | `mtt_stacks {randomize, shape, seed}` | missing (partial) | W3 (the app generates with defaults only) |
| Engine: Monte Carlo / enumerated for any tree (cash full hand; tournament enumerated full tree) | Classic wizard-betting.js, Studio cash.js | – | missing (partial) | W3 |
| Iterations (enumerated), samples 2M–200M, stop at CI (MC) | Studio spot.js / cash.js, Classic run dialog | – | missing | W3 (setup); W1 (run options) |
| "Play after the flop" on / off and postflop bet size | Studio spot.js / cash.js | – | missing | W3 |
| Max players per pot (`max_active`), check nodes (auto / plain / check_down / fold_tree / fold) | Classic wizard-betting.js | – | missing | W3 |
| Preflop simple sizes: open / 3-bet / 4-bet / 5-bet, flats per raise, all-in threshold, SB complete | Classic wizard-betting.js | `sizing_notation` | missing | W3 (the app sends open + 3-bet only) |
| Preflop advanced sizes by position (open General/BU/SB/BB vs SB; 3-bet IP/OOP/BB vs SB…; 4-bet, 5-bet), cold calls, closing flats, add all-in SPR | Classic wizard-betting.js, Studio cash.js `ADVANCED_FIELDS` | `sizing_notation` | missing | W3 (cash's advanced box is applied by `cash.js` but never drawn) |
| Cash bet steps (`increment`) and smallest bet (`minBet`) | Studio cash.js | – | missing | W3 |
| Scripted tree (JS source, load / reload / clear, script settings `var NAME = value`) | Classic wizard-betting.js, wizard-settings.js | `fs.readText` | missing | W3 |
| Sizing validation as you type ("= notation" / "not a sizing") and the syntax help | Classic wizard-betting.js | `sizing_notation` | missing | W3 |
| Postflop betting off / simple / advanced (per street sizes, donk, final betting round, max bets) | Classic wizard-betting.js | – | missing (partial) | W3 (the app always sends a basic 66% tree) |
| Abstraction: flop / turn / river buckets, or by preflop class | Classic wizard-betting.js | – | missing | W3 |
| Load / save / reset HRC preflop and postflop settings files (`*.preflop.js`, `*.postflop.js`); save all / load all (JSON) | Classic wizard-betting.js, wizard-settings.js | `hand_config {nash}` ↔ `{settings}`, `fs` | missing | W3 |
| Preview: the tree of actions (amount, player, street), expand / collapse, counts per street | Classic wizard-betting.js | `tree_preview` | missing | W3 |
| Memory before a full tree (needed, free, threads; asked when big) | Classic run dialog / preview, Lab plan.js | `nash {estimate_only}`, `preflop_memory` | in app | `memCheck`, `askBigTree`; the per-street breakdown is missing → W3 (in Preview) |
| Time estimate a few seconds into sampling; choose a smaller sample target | Lab plan.js | live status | missing | W1 |
| Validation messages | Studio spot.js `argsOf` | – | in app | `formErr` |
| Player models on seats, trust the read | app only | `models`, `preflop_trust` | in app | – |

## 4. Preflop solving and the strategy browser

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Solve with progress, elapsed, time left, Stop / Esc | all | live | in app | `preflop.js` |
| Confidence interval in the progress and target CI | Classic hand-editor.js, Studio results.js | live status | missing | W1 |
| Convergence after the solve: iterations and exploitability (push/fold); samples, CI, stopped early (MC) | Studio results.js, Lab viewer.js | live result | missing | W1 |
| Run options: continue sampling (+2M / +10M / +50M or N), CI target, reset none / sums / all, sampling pruned / explore / plain, threads | Classic run-dialog.js, Studio results.js, Lab viewer.js | live run `{iterations, target_ci, reset, sampling, threads}` | missing | W1 (`solve.js` `cont` exists, unused) |
| Enumerated run options: algorithm (fictitious play / CFR+), iterations, seed, continue / reset / start over | Classic run-dialog.js | live steps `{iterate:{iterations, reset, algorithm, seed}}` | missing | W1 |
| Solve selected branch (samples, reset, sampling; rare-line check) | Classic run-dialog.js, hand-branch.js | live run `{solve_branch}`, live result `{check_branch}` | missing | W2 |
| Live refresh of the strategy while MC samples | Studio results.js | live result | missing | W1 |
| Only one sampling job at a time | Classic jobs.js | – | obsolete | One solve per page |
| The line as a breadcrumb (click to go back), Backspace, Home | all | – | in app | `preflop.js` |
| Breadcrumb ▾ branch menu (take another action of a past decision) | Studio results.js (all actions per step) | – | missing | W1 (as on Postflop) |
| Decision tree view (treegrid: action, amount, player, range text, mini grid; unused rows; Expand all / Collapse / Expand below; Enter to step in) | Classic hand-tree.js | live result with `nodes` | missing | W1: a "Tree" tab beside the grid |
| Tree strategy column (off / range / EVs / EVs vs best / all actions / continuation) and info popup | Classic hand-tree.js | – | missing | W1 (in the tree view) |
| Actions as buttons with frequency and EV, 1–9 | all | – | in app | `preflop.js` |
| Action range text and frequency-lock text on each action | Classic hand-range.js | – | missing | W1 (title / second line) |
| Hide fold when the check is free and fold is never taken | Lab viewer.js | – | missing | W1 |
| Strategy grid (mixed cells as splits, height by weight, isolate, EV in cells, combos) | all | – | in app | `rangeviewer.js` |
| Grid modes EVs vs folding and EVs vs best other action (diverging EV colours) | Classic rangeview.js | `detail:['evs']` (`ev_vs_best`) | missing | W1 |
| Grid mode Continuation overview | Classic rangeview.js | – | missing | W1 |
| Grid mode Pie | Classic rangeview.js | – | obsolete | A drawing of the same split the Strategy display shows; GUI.md draws mixes as splits |
| Hand details (per action played, EV, EV vs best, reach) | Classic hand-range.js, Studio, Lab | – | in app (partial) | Hand panel; "vs best" column → W1 |
| "% of the prize money left" EV line | Studio results.js | – | missing | W1 (with the display unit) |
| Display unit: table equity / regular prizes / base | Classic hand-panels.js, node-commands.js, prefs | `display` | missing | W1 (switch on the page, default from `settings.js`) |
| Players: position, stack, bb, equity before / after / diff | Classic hand-panels.js, Studio, Lab | – | in app | Equity table |
| Players: exploitability per player | Classic hand-panels.js | `exploitability` | missing | W1 |
| Players: stack tooltip (chips, blinds, M) | Classic hand-panels.js | `stack_info` | missing | W1 |
| Players: "in pot" checkboxes / click a seat to jump to that player's decision | Classic hand-panels.js, Lab viewer.js | live result | missing | W1 |
| Satellite "seat chance" column | Studio results.js | – | missing | W1 |
| Table panel: seats, stacks, bets, pot, board, who acts; the line per street | Classic hand-panels.js, Lab viewer.js | – | missing | W1: a compact table panel in the side panel (no felt drawing) |
| Hand settings panel (stacks min / avg / max, blinds, model, engine, tree, memory, raw arguments) | Classic hand-panels.js | – | missing | W1 |
| Ranges of every player at the node (Edit in the editor) | all | – | in app | `drawSide` |
| Postflop decisions of a Monte Carlo hand on a chosen board: board picker (Choose Board…), class averages by reach, per-combo table, class and suit filters, street groups showing the board | Classic hand-editor.js, hand-range.js, Studio results.js, Lab viewer.js / board.js | live result `{export:{format:'csv', node, action, board}}`, `load {path, runout}` | missing | W1 (`solve.js` `boardView`) |
| Warning when postflop nodes lack averaged strategies | Classic hand-range.js | `add_postflop_data {check}` | missing | W2 |
| Compare with chip EV (same spot under chip EV, two grids, frequency differences) | Studio results.js, Lab viewer.js | second live session | missing | W1 (`solve.js` `startCompare`) |
| "Flop after Call" → Postflop (heads-up, chips behind) | app | – | in app | `flopSpot` |
| "Server no longer has this calculation" | Studio | – | in app | `lostSession` |
| Quiz, side by side, rare-line note, player models panel | app | – | in app | – |

## 5. Node commands (locks and edits) and node menu

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Lock a frequency (push/fold), edit a range (push/fold), unlock all | app | live steps | in app | `preflop.js` (enumerated only) |
| Locks on full (Monte Carlo) trees: every command below through live run, no `iterate` step | Classic detail.js → mclive.js | live run `{steps}` | missing | W1 ("use the classic interface for full trees" goes away) |
| Copy range (Ctrl+C) | Classic node-commands.js | – | in app | `C` on the grid |
| Paste range (Ctrl+V): set and lock the action's range | Classic node-commands.js | step `lock {of:'range'}` | missing | W1 |
| Copy strategy / paste strategy (Ctrl+Shift+C / V): every action's range | Classic node-commands.js | `set_strategy`, `lock` | missing | W1 |
| Edit range… (Alt+E) with "lock this range"; MC postflop per combo on a board | Classic node-commands.js, range-editor.js | `lock`, `unlock`, `lock {range:'current'}` | in app (partial) | W1: MC, unlock-only, postflop on a board |
| Lock / unlock an action (Alt+L): lock as played | Classic node-commands.js | `lock {range:'current'}`, `unlock {node, action}` | missing | W1 |
| Set strategy of the decision… (a range per action, lock) | Classic node-commands.js | `set_strategy` | missing | W1 |
| Frequency lock… (MC): target % per action (auto) or an edge | Classic node-commands.js | `frequency_lock` | missing | W1 (the server's own frequency lock for MC; the app's EV-ordered lock stays for push/fold) |
| Best response (Alt+B): the hands with EV ≥ the first action's, locked | Classic node-commands.js | `best_response` | missing | W1 |
| Prune action (Ctrl+D), prune children (Ctrl+Shift+D) | Classic node-commands.js | `prune`, `prune_children` | missing | W1 |
| Reset strategies / reset regret (MC) | Classic node-commands.js | `reset:'sums'`, `reset:'all'` | missing | W1 |
| Node context menu (right-click a grid cell, a tree row or a line step; Shift+F10), local keys | Classic node-menu.js | – | missing | W1 (`menu.js`) |
| Go to next decision | Classic | – | in app | Actions, 1–9 |
| Lock icon on locked actions | Classic node-menu.js | – | in app | line and pill |

## 6. Hand tools (exports, plots, samplers, branches)

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Copy as CSV ("Hand,Played,EV") | Classic node-commands.js | `export {format:'csv'}` | missing | W2 |
| Export grid… (PNG drawn in the browser, HRC HTML chart, CSV; download or server file) | Classic node-commands.js, gridcanvas.js | `export {format:'html'|'csv'}`, `fs.write` | missing | W2 |
| Export range… (HTML / CSV, one action or all, title, unit, board, combo or class lines, preview; copy / download / save) | Classic hand-exports.js | `export` | missing | W2 |
| Export strategies… (all / depth / through selected / selected; threshold; zip of JSON or text; board) | Classic hand-exports.js | job `json_export` | missing | W2 |
| Export selected node to Pio (spot JSON; replace equity model question; list all exportable) | Classic hand-exports.js, Studio results.js | `pio_export` | missing | W2 |
| Generate self-play hand histories (filter, board, hands, batch, format, prefix / postfix, three samples, zip) | Classic hand-exports.js | job `hand_histories` | missing | W2 |
| Show bubble factors of the hand (BF / RP grid, copy, export) | Classic hand-exports.js | `bubble_factors {path}`, `bubble_export` | missing | W2 (Hand menu; the stand-alone tool is W4) |
| Quick graph (hands ordered by EV, cumulative EV, PNG, zoom, markers) | Classic hand-graph.js | `ev_graph` | missing | W2 |
| Plots: hot/cold equity distribution, range vs player equities, range vs hand equities (pick action, hands), range vs best response | Classic node-commands.js, hand-graph.js | live result `{plots:[…]}` | missing | W2 |
| Node details > line EV sampling (decision, hands or endless, pause / resume / stop, unit, player, board; table and stats PFR / VPIP / WTSD / AF / c-bet …) | Classic node-details.js | job `line_stats`, `line_stats_control` | missing | W2 |
| Node details > bunching (samples, table, rank distribution, card density) | Classic node-details.js | job `bunching` | missing | W2 |
| Create postflop calculation… (board, rounding, betting and abstraction per street, ranges per player incl. folded for bunching) | Classic hand-postflop.js | `subtree_from`, `range` | missing | W2 (multiway, MC; the heads-up exact "Flop after" stays) |
| Change postflop abstraction… (preview of what is freed, apply) | Classic hand-postflop.js | `change_abstraction` | missing | W2 |
| Add postflop strategy data (check, memory, convert) | Classic hand-postflop.js | `add_postflop_data` | missing | W2 |
| Add or replace action… (F / X / C / R + size, branch setup, samples) | Classic hand-branch.js | live run `{add_branch}` | missing | W2 |
| Output helpers: download vs server file, text result (copy / download / save) | Classic hm-common.js | `fs` | missing | W2 (shared by its dialogs) |
| Dynamic sizing (Lab): wide MC solve with candidate sizes, scoring in the page, keep the best subset, solve again | Lab dynamic.js, dynamicui.js | `jobs/nash`, live | obsolete | The scoring is solver logic written in the page (ARCHITECTURE: the GUI never re-implements solver rules). The app's Best size sweep (`postflop_best_size`) covers the exact postflop case; MC dynamic sizing needs an API operation first (noted for Kevin) |
| "Solve a flop" multiway from a full-tree line (nash `subtree`) | Lab viewer.js, dynamic.js | `jobs/nash`, live | missing | W2: Create postflop calculation does this through `subtree_from` |

## 7. Ranges, equity and the range editor

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Paint / erase with a brush, weights 100/75/50/25/custom, right-click combos, suit filters, rules, top X%, text in sync, import GTO Wizard / solved node, copy HRC / Pio / GTOW, undo / redo, compare | Classic range-editor.js, Studio ranges.js | `range`, `gtow_range` | in app | `editor.js` |
| Shift+click: every better hand of the same kind | Classic range-editor.js | – | missing | W4 |
| Range % slider ranked by the hand's EV when known; "exact" fill mode | Classic range-editor.js | `range {fill, fill_mode, ranking}` | missing | W4 |
| Filter by edge… (Ctrl+E) | Classic range-editor.js | `filter_by_edge` | missing | W4 (in the editor when it has EVs) |
| Grid as weight / EVs | Classic range-editor.js | – | missing | W4 |
| Range warnings under range inputs | Classic rangewarn.js | `range` (`range_warnings`) | missing | W4 |
| "Lock this range" checkbox | Classic range-editor.js | – | obsolete | Lock dialogs always lock; unlock is its own command (W1) |
| Saved ranges: list, search, add, folders with "/" | Classic, Studio | `saved_ranges` | in app | `editor.js` |
| Saved ranges manager: new category, rename (F2), delete, copy / cut / paste, move (drag), import / export HRC ranges files, other library file | Classic range-editor.js, library-manager.js | `library_edit {kind:'ranges'}` | missing | W4 |
| Ranges library file chosen in settings | Classic prefs, Studio ranges.js | `fs.info` | missing | W4 + W5 (`settings.rangesLibrary`) |
| Range equity: 2 or 3 ranges, win / tie / lose, 3-way outcomes, equity by hand grid, copy report | Classic tool-ranges.js, Studio ranges.js | `equity {hero, villain, third, by_hand}` | missing (partial) | W4 (the editor's compare gives one 2-way number) |

## 8. Tools

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| ICM calculator: stacks, payouts (or structure), equities table | Classic tool-icm.js, Studio icm.js | `icm` | missing | W4 (`tools.js`) |
| ICM satellites: seats and seat value; bubble status; "folding into a seat" (gain when each player busts); use my tournament spot | Studio icm.js | `icm` | missing | W4 |
| Bubble factors tool: stacks, blinds, prizes, ICM / MTT ICM, KO / PKO, skip SB, moving button, from a saved hand; BF / RP heat grid; copy CSV / JSON; export | Classic tool-bubble.js, Studio icm.js | `bubble_factors`, `bubble_export` | missing | W4 |
| Structures manager: built-in and custom, categories, new / edit / rename / delete / copy / cut / paste / move / import / export / save, copy to custom, copy prizes | Classic library-manager.js | `library_edit {kind:'structures'}`, `structures`, `structure` | missing | W4 |
| API console (operation, JSON args from the schema, run, Ctrl+Enter, text and JSON) | Classic tool-console.js | `GET /api/operations`, any | missing | W4 |
| Memory dialog (process, free, total, cores, live sessions) | Classic memory.js | `GET /api/server` | missing | W5 (About / server dialog) |
| Memory monitor in the status line | Classic memory.js | `/api/server` | in app | `main.js` while something runs |

## 9. Hand histories, import and review

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| My hands (paste / drop, review push/fold and postflop, mistakes, leaks, stats, trend, replay) | app | `my_hands` | in app | `myhands.js` |
| Import hand-history files (multi-file, upload) into a browser: tournaments table, hands table with sort, filters (text, position, result, max bb, push/fold only), paging, import log, add files | Classic import.js | `import_hands {path | text, include_text}`, `fs` | missing | W5 (`importer.js`, `#/import`) |
| Open hand (Alt+O): an imported hand → the preflop setup | Classic import.js | – | missing | W5 → Preflop form (handoff) |
| Show history (text, copy) | Classic import.js | – | missing | W5 |
| Quick analyze (Alt+A): scope, ICM prizes, structure, KO bounty, EQDiff warn / mistake, max eff. bb, strict all-in, verdicts, per-hand Nash range / EQDiff grid | Classic import.js, Studio review.js | `review_hands` | missing (partial) | W5 (the app's `my_hands` covers the review; `review_hands` settings, verdict grid and bounty in Import) |
| Studio review: several files, a file on the server, bounty, "Solve this spot" → tournament form, Nash range grid with the hero's hand | Studio review.js | `import_hands`, `review_hands`, `fs` | missing (partial) | W5 |
| Import from tracker database (PT4 / HM2 filter → SQL preview, theta-tracker command, paste or read rows) and its settings | Classic tracker-import.js, preferences | `tracker_import` | missing | W5 |

## 10. Settings, help, update

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Preferences dialog (Ctrl+,) | Classic preferences.js | – | missing | W5: a Settings dialog over `settings.js` |
| Worker threads | Classic prefs | `/api/server` | in app (partial) | Postflop has Threads; preflop → W5 setting, W1 uses it |
| Refresh views every N s | Classic prefs | – | obsolete | The app's solver streams progress itself |
| Write the working file every N min (`autosave_seconds`) | Classic prefs, mclive.js | live create | missing | W5 setting, W1 passes it (`solve.js` has 300 s fixed) |
| Memory monitor on/off; info popup grid; only one sampling job | Classic prefs | – | obsolete | Memory shows only while running; the popup belongs to Classic's tree; one solve per page |
| FGS depth rules (table, 3-way depth, enable, default depth, HRC defaults, description) | Classic prefs | `fgs_depth` | missing | W5 setting, W3 reads it |
| Tournament equity unit (table equity / regular prizes) | Classic prefs | `display` | missing | W5 setting, W1 switch |
| Ask before leaving the page | Classic prefs | – | missing | W5 |
| Action colours, bet colormap, font colours, EV and range colours | Classic prefs colors page | – | obsolete | GUI.md: one fixed action colour scale everywhere, not themed (accessibility-checked) |
| Default hand config | Classic prefs | `hand_config` | obsolete | The app remembers its forms and has presets |
| Directories: dialogs start in, hand-history folder | Classic prefs | `fs` | obsolete | The app's path fields and file browser start in the theta folder and remember the last folder |
| Structure library file, ranges library file | Classic prefs | `fs.info` | missing | W5 settings (W3 / W4 read them) |
| Tracker database settings (PT4 / HM2, host, port, user, db) | Classic prefs | – | missing | W5 (with tracker import) |
| Help links to holdemresources.net (changelog, docs, Discord, FAQ) | Classic help.js | – | obsolete | HRC's site, not theta's |
| Keyboard shortcuts dialog (F1, ?) | Classic help.js | – | in app | `?`; the HRC key-mapping table is obsolete (no HRC keymap in the app) |
| About (version, release, update state, compat mode, server, cores, operations) | Classic help.js | `/api/server`, `/api/update` | missing | W5 |
| Learn topics (chip EV, ICM, FGS, satellite, bubble, PKO, mystery, engines, Monte Carlo, exploit, abstraction, Pio, EVs, rake, caps, review) and "Explain" buttons / tooltips | Studio learn.js, ui.js; Lab hover tips | – | missing | W5: a Help page (`#/help`) with the topics; W3 adds "?" links in the form |
| Update banner (available / rebuild / updating / restarting / updated / reload / unsupported / blocked / failed; Update now, Build and restart, Reload, Hide) | Classic update.js | `GET /api/update`, `POST /api/update/apply` | missing | W5 (beside the restart note) |
| Check for updates (Help menu) | Classic update.js | `POST /api/update/check` | missing | W5 |
| Home page: start cards, recent, tools list, version, folders | Classic home.js, Studio, Lab | `/api/server`, `fs/info` | in app (partial) | Start page; tools list, version, theta folder → W5 |

## 11. The first postflop page

| Feature | Old view / file | API | Status | Notes |
|---|---|---|---|---|
| Board, pot, stack, OOP / IP ranges, sizes per street ("a" all-in), cash preset, rake %, cap, accuracy, iterations, threads | postflop/index.html | – | in app | Postflop builder |
| Max bet and raises per street (`caps`) | postflop/js/postflop.js | `postflop_solve {caps}` | missing | W3 |
| Solve as a job with progress, Stop; done line | postflop.js | `jobs/postflop_solve`, `postflop_close` | in app | – |
| Line breadcrumb, node summary, actions, chance cards, grid, hover detail, both ranges at chance nodes | postflop.js | `postflop_node` | in app | – |
| Board shorthand ("J84dcs", "K72r", "K72tt", "K72m", rainbow / two-tone / monotone) | Lab board.js | – | missing | W3 (the app's board field) |

## 12. Keyboard shortcuts

| Keys | Old view | Status | Notes |
|---|---|---|---|
| Alt+M / Alt+N new hand, Alt+Shift+S start from file, Alt+V view, Alt+Shift+H start new, Alt+W close | Classic | obsolete | Their commands are obsolete or the Preflop page (P) |
| Ctrl+O open, Ctrl+S save, Ctrl+Alt+S save as | Classic | missing | W1 (Preflop), Postflop too |
| Alt+R run | Classic | in app | ⌘/Ctrl+Enter |
| F1, Shift+? shortcuts | Classic | in app | ? |
| Ctrl+, preferences | Classic | missing | W5 |
| Ctrl+C / Ctrl+V / Ctrl+Shift+C / Ctrl+Shift+V copy and paste range / strategy | Classic | in app (C) / missing | W1 |
| Alt+E edit range, Alt+L lock / unlock, Alt+B best response, Ctrl+D prune, Ctrl+Shift+D prune children | Classic | missing | W1 |
| Alt+Shift+A add branch, Ctrl+H B bubble factors, Ctrl+H E export strategies | Classic | missing | W2 (in the Hand menu with their keys where they do not clash) |
| Tree: Enter / double-click step in, Shift+F10 menu | Classic | missing | W1 |
| Range editor Ctrl+1..4, Ctrl+E, Ctrl+Z, Ctrl+B, F2 / Delete / Ctrl+C/X/V in the library | Classic | in app (1–4, ⌘Z) / missing | W4 |
| Alt+O open hand, Alt+A quick analyze (import) | Classic | missing | W5 |
| Ctrl+Enter in the API console | Classic | missing | W4 |
| Dock, tab strip, splitter, chart and menu keys | Classic | obsolete | Their widgets are obsolete; the app's widgets have their own keys |
| Grid arrows / Home / End / Enter / Space; segmented arrows; Esc / Enter / Tab in dialogs | Studio, Lab | in app | `rangeviewer.js`, `ui.js` |

## 13. Server routes and files

| What | Status | Notes |
|---|---|---|
| `/` (Classic index.html + ui-choice.js) | changes | `/` serves the app (redirect to `/app/`) |
| `/studio/`, `/lab/`, `/postflop/`, `/?classic` | removed | Redirect to `/app/#/preflop`, `/app/#/files`, `/app/#/postflop`, `/app/` |
| Classic, Studio, Lab and postflop assets in `src/http.rs` | removed | With the files |
| `/api/live`, `/api/jobs`, `/api/fs/*`, `/api/update*`, `/api/server`, `/api/operations` | stay | The app uses them (live, jobs, fs, server, operations; update after W5) |

## Counts

| Status | Rows |
|---|---|
| in app | 42 |
| missing (ported in this change) | 147 |
| obsolete (with reason) | 27 |

(Rows that are partly in the app are counted as missing: the missing part is ported. The 4 rows of section 13 are server routes, not features.)

## Status after the port (2026-12-16)

The tables above are the state before porting (the gate). After the five work streams:

- **Ported:** every `missing` row, by its stream (W1 `preflop.js`, `solve.js`, `nodecmds.js`, `pftree.js`,
  `boardview.js`, `rangeviewer.js`; W2 `handtools.js` and the Hand menu's modules; W3 `spotform.js`, `spot.js`,
  `cash.js`, `treeform.js`, `mttstacks.js`, `structpick.js`, `boardtext.js`, `postflop.js`; W4 `tools.js`, `icm.js`,
  `bubble.js`, `equitytool.js`, `structures.js`, `libmanager.js`, `apiconsole.js`, `editor.js`; W5 `main.js`,
  `files.js`, `filebrowser.js`, `library.js`, `importer.js`, `tracker.js`, `myhands.js`, `help.js`,
  `settingsdialog.js`, `about.js`, `update.js`), with these differences:
  - **Viewer saves (.hrcv) after the flop:** a viewer save keeps no strategies past its first street (neither the
    view nor `json_export` returns them); the board view says to open the complete save.
  - **KO bounty in My hands:** `my_hands` has no bounty argument (an API change, not made here); Import's Quick
    analyze takes the bounty through `review_hands`.
  - **Add or replace action / Create postflop calculation:** the branch's tree is "as the hand", push/fold or the
    nash `tree` / `postflop` JSON, and the calculation's postflop betting "as the hand" or one size a street, instead
    of Classic's embedded betting wizard page.
  - **Leaving with unsaved results:** the page asks before leaving or closing while a solve runs, and before a new
    solve replaces an unsaved full tree; it does not track "unsaved" after a solve ends.
  - **Classic's Ctrl+H chords** became Alt+Shift+A / B / E (Ctrl+H is the browser's history).
- **Obsolete:** the 27 rows marked so above.
- **Removed:** `web/index.html`, `web/js/` (Classic), `web/studio/`, `web/lab/`, `web/postflop/` and Classic's five
  stylesheets: 100 files, 25,156 lines. `/`, `/index.html`, `/?classic`, `/studio/…`, `/lab/…` and `/postflop/…`
  redirect to the app.
