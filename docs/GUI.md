# theta GUI: design

theta has one GUI: the **theta app** (`/app/`, files in `crates/theta-server/web/app/`; `/` leads there). The
older interfaces (Classic, the HRC-style application with menus and docks; Studio; Lab; the first postflop page) were
merged into it and removed on 2026-12-16 (refactor phase 5): every function they had is in the app or listed as
obsolete with its reason in `results/gui_merge_2026-12-16/inventory.md`, and their addresses lead to the matching
page. How to use the app: [USAGE.md §14](USAGE.md#14-gui-http-api-and-mcp-server); its modules:
[server and GUI](reference/server-and-gui.md).

## Principles

- **Dense but calm.** One light theme (no dark theme since 2026-12-16; the page says `color-scheme: only light`,
  so a Mac in dark mode leaves it, its form controls and scroll bars light): a light neutral background, hairline borders for structure, no
  shadows except on floating things (menus, dialogs, toasts), one accent colour (ink blue) for focus and the
  primary button. No gradients, no glass, no emoji, no hero banners, no filler copy. Text is left-aligned; numbers
  are tabular and right-aligned.
- **The grid is the hub.** Every page centres on a 13x13 hand grid; the legend, the hand panel, the per-combo
  table and the ranges are views of the same selection (hover or pin a hand, isolate actions).
- **A range never needs a scroll** (decided 2026-12-16). Every 13x13 grid (`app/js/fit.js`) takes the smallest of
  the width it is given, its largest size (640 px; 600 in the editor, 300 compact) and the height left under its top
  in the pane, page or dialog body it is in, so its bottom edge is inside the window at any window size (cells stay
  square; never under 240 px). A grid further down a list of ranges in a side panel keeps its size, never taller
  than what the panel shows, so one scroll shows it whole. Where a grid leaves room the legend sits beside it.
- **One action colour scale everywhere** (grid, legend, buttons, breadcrumb, tables), fixed and not themed:
  all-in `#6616bb`; bets and raises big→small `#b0574a #c9705f #da9083 #e4aba0`; call/check `#a5c9a2`;
  fold `#6da2c0`. A cell is split left→right from the most aggressive action to fold; a mixed hand is drawn as
  its mix, never as one colour. The cell's height shows the hand's weight in the range (reach), toggled with H.
- **A problem says what is wrong and what to do** (2026-12-24, `js/problem.js`, `showProblem`, `problemEl` and `toast` in
  `js/ui.js`): one plain sentence in the danger colour, one on what to do, in poker words (ranges, board, stacks, nodelock);
  no code names, no JSON, no "NaN", no bare status number. The technical text is behind "Details". The form's field is
  outlined and scrolled into view until it is edited (`named(argument, control)` gives a control its argument's API name, `data-arg`: `equity.payouts`, `bets.river.bet`; a closed
  section it is in opens).
  A flop report names the flops it left out because no hands can be dealt on them.
  An error toast stays 10 s, can be closed, and stays while its details are open; with a dialog open it is shown in the dialog.
  A solve a person or a limit ended is no error: the note says how accurate its strategy is ("Stopped. The strategy so
  far is accurate to 1.8 % of the pot."). Screens act on an error's `code`, never on its text; a new check in a form throws
  a `Problem` with `fix` and `field`.
- **Dialogs close the usual ways** (decided 2026-12-17): Escape, Cancel, × or a click outside the dialog on its
  backdrop (`ui.js`, for every modal dialog, the shared one and the bespoke ones). Only a press and a release both
  outside count, so a drag that starts inside (painting the range grid) and ends outside never closes it. A dialog
  that keeps Escape out (a run in progress) stays open. Only where real work would be lost does a click outside first
  ask "Discard changes?" in the app (Keep editing / Discard changes; option `dirty` of `dialog()`):
  - **asks:** the range editor (when its range differs from the one it opened with), and, once a field was edited,
    Settings, Save (the file name), a structure or saved range being written (New / Edit in the library manager),
    Fill the table from a hand history, and Set the strategy of a decision;
  - **closes at once** (option-only dialogs): Quick analyze, the Hand menu's exports, plots and runs' options, the
    flop report, turn cards, the quiz, Open, Run options, a frequency lock, the node menu's other dialogs, Generate
    stacks, a model from a hand database, pick or load a structure, and every question or message (decided 2026-12-17).
- **Keyboard first.** P / F / R / G / M / O / K / D / I switch pages, 1–9 take an action, Backspace steps back, Home
  goes to the root, ← → step through turn/river cards, ⌘↵ solves, Esc stops, ⌘S / ⌘O save and open, Shift+F10 or a
  right-click opens the node menu (with HRC's node keys: ⌘C / ⌘V, Alt+E, Alt+L, Alt+B, ⌘D), ⌘, opens Settings, ? lists
  every key. Composite widgets take one tab
  stop and move with the arrows; the grid announces the focused hand to screen readers.
- **Numbers formatted one way:** big blinds with 1 decimal ("12.5 bb"), frequencies as "43%" (one decimal in
  tables), EVs signed with 2 decimals, combos whole when they are whole.
- **Honest about cost.** The postflop builder shows the tree's memory live as sizes change; before a big tree
  (postflop over 1 GB or half the free memory; a Monte Carlo preflop tree over 500 MB) a dialog shows memory,
  free memory and threads and asks; when the server's storage auto will solve the tree in 16 bits or compact
  (f32 over the memory limit) the dialog adds a Storage row ("16bit · 11.6 GB") and judges the fit by that size. While a solve runs: progress, elapsed and remaining time, and the server's
  memory in the top bar.
- **The server does the work.** Range texts are parsed by `gtow_range` / `range`, HRC notation is produced by
  `range`; the app never re-implements a solver rule.

## Screens

- **Top bar** (the redesign, 2026-12-19): the Theta Solver logo (the bird + "Theta Solver", one-line
  form, `docs/design/brand/`; the brand is one switch, `BRAND` in `js/brand.js`, which also sets About's product line;
  the window and app are still named theta), the sections **Sims** (the home, Preflop, Postflop), **Play**, **Review** (Import)
  and **Tools** (Tools, Range editor, Files; Practice, My hands and Models are paused for now), then the breadcrumb (`main.js` `setCrumbs`): Sims ›
  Postflop › Ks7d2c on a solved spot, Sims › Preflop › the spot's name; a section of several pages shows its pages there
  as tabs (Tools: Tools · Range editor · Files). Then the server's memory while something runs, Settings, ? (keys; not on
  phones), the ⋯ menu (Settings, Help, keyboard shortcuts, Check for updates, About). Under it the restart note and
  the update line (`js/update.js`, design A, 2026-12-20): one line, "**Version 8** · you have 7 · <the release's
  title>  [Update now]  Hide", no sentence in it: what a button does is its tooltip (Update now: "Restarts theta;
  solves in progress stop"; Try again: how to finish by hand), a cut text's tooltip is the whole text. Other states:
  Updating theta · <step>; Update failed · <why> [Try again]; Files are version 8 · running 7 [Build and restart];
  Updated to version 8 · restart theta to use it; theta is now version 8 [Reload the page]; a copy that does not
  update itself, or cannot (`blocked`, `unsupported`), shows why and the commands (`git pull`, then `cargo build
  --release`). On phones the text takes two lines at most. The shell's rows are bar / restart note / update line /
  page, each child pinned to its row (`.app` in `app.css`), so a note never takes the page's row (before 2026-12-20
  a note without the other stretched into a tall block, `results/update_line_2026-12-20/`); a Sims screen on a phone
  drops the bar and keeps both notes above the page. The page keys (P, F, R, G, M, O, K, D, I, L for the Library) still open each page. Phones: the sections scroll inside
  the 44px bar; the breadcrumb is hidden, a section's tabs stay.
- **Sims home** (`js/home.js`, the design's Home board; 2026-12-19): four ways to start (Tournament spot: the
  tournament setup (the Quick MTT form); Postflop spot; Cash game: the cash form; Open a file: the system's Open panel, ⌘O, in the desktop app,
  the Files page in a browser), **Continue** (the last preflop and postflop spots, then the recent files: kind,
  format, "Saved · 21:40"; × removes a file from the list; in the desktop app the app's own list, kept across runs,
  with a Sims folder button) and **Tournaments** (each tournament solved in the Quick MTT form, by name: entries,
  places paid, the stages saved by players left; a click opens its last form, Add starts a new one, × forgets it;
  `js/simsstore.js`), then the version, the theta folder and Help. Phones: one column.
  Since 2026-12-20 (the Library's layout A) two entries on top: **Library** (the formats as chips with their spot
  counts, a search box that opens the Library with the query) and **New sim** (the four ways to start as chips), and
  on the right **Favourites** (starred Library spots, source and state) above Tournaments.
- **Library** (`js/simslibrary.js`, `#/library`, key L; 2026-12-20, layout A with C's token search,
  `results/sims_library_mockups_2026-12-20/`). Ready-made solutions from theta's library folder (Settings
  `libraryFolder`, '' = `library` in the theta folder) and read-only reference folders (Settings
  `libraryReference`; Range Library packs, saved GTOW and Octopi trees, read in place and never copied; in the
  desktop app chosen in a folder panel, granted to the server and kept, `desktop_choose_reference_folder`). Three
  panes: the tree (search; Favourites, Downloaded; Format › stage › players › depth with counts; the sources as
  switches; Reference folders…), the spots (breadcrumb or the search's tokens, All | Downloaded | Theta only; ★,
  spot, source, Expl as % of the pot, ante, state; when nothing matches, near spots grouped as other depths, other
  stages, other formats) and the spot (Open, Re-solve…, Remove for a download; the 13x13 and each action's
  frequency; Source, Format, Expl, the ante spelled out, Tree, Version, State, File; Same spot, other sources).
  Phones: a drill-down (format, stage, players, then depths as chips and rows with a small chart). A reference spot
  opens as a Sims screen at `#/library?spot=ID` (strategy only: no EV, EQ or EQR in a pack), a Theta spot opens its
  file on the Preflop page; both get the one-line settings strip under the decision strip (adapter `below`) with
  **Re-solve from here**: a Theta spot's tree in the spot form; a reference spot solved at once (`library_spot`
  resolve: its stacks, ante and sizes, the line locked to the pack's ranges). Model: `js/librarymodel.js` (tested in
  node by `crates/theta-server/tests/sims_library.rs`, synthetic answers only).
- **Sims screen foundation** (2026-12-19; the design's Study board: the whole hand on one screen). Every Sims page
  (postflop, preflop, ICM, reports) is built on two modules and does not change them; a page writes an adapter.
  - `js/simsmodel.js` (no DOM, no imports; tested in node by `crates/theta-server/tests/sims_model.rs`): `bb(x)`
    ("1.2bb", "0.125bb"), `pct(f)` ("43.5%", "<0.1%"), `signed(x)`, `orderActions(list)` (most aggressive first,
    the app's action colours; each `{ kind: allin|bet|raise|call|check|fold, size }` gets `index`, `color`, `ink`),
    `postflopLabel` / `postflopShort` (Check, Call 1.2bb, b20 (1.2bb), r33 (4bb), All-in 37.7bb), `postflopNode(raw,
    { pos, stack, pot0 })` (a postflop_node answer as the screen's **node**, below), `stripCards(line, { cur })`,
    `cellView(cell, actions, { view, height, layout, combos })`, `CLASS_NAMES`, `classOf`, `unblocked`, `cardText`.
  - `js/simscreen.js`: `createSimScreen(adapter)` returns `{ el, open(path), play(i, token), goTo(i), back(),
    onKey(e), refresh(), fit(), node, line, cur, sel, dispose() }`. It draws the layout (strip on top; the grid card
    sized to the window so the 13x13 grid is square and never scrolls; a middle and a side column of panels;
    container breakpoints: under 1100px the panels go under the grid, at 640px and under the phone layout: sticky
    compact strip, panels as tabs, the action bar at the bottom), the decision strip (‹ Sims, the spot card with
    Change, street cards, seat cards with every action and its frequency, the action taken marked, a dashed card
    for what comes next; click a card to go there, an action of the current card to play it, another action of a
    past card to take that line; hovering a past card previews its range), the grid (views EV, Equity, EQR,
    Strategy; Normalized | Range height; Vertical | Horizontal; remembered), a card picker at a chance node, and
    the panel shell. Keys: 1-9 play an action, Backspace / ← back, → forward, Home the first decision. Also exports
    The strip groups seats that folded one after another into one card ("U8–CO", "Fold ×5" with how often all of
    them fold; `groupFolds` in simsmodel.js; click it to show the seats) so an 8-max line fits at 1280px. An adapter
    may give `back()` (the ‹ card) and `below()` (a line under the strip); a page may also set `screen.back` and
    `screen.below`. Also exports
    `seg(options, value, onPick)`, `cardChip(id)`, `handPanel(ctx, { evLabel })` (the Hand panel: mix, Action /
    Frequency / EV, EV / EQ / EQR tiles, Each combo), `ev2`, `pc1`.
  - **adapter**: `root()`, `prefixes(path)` (the paths from the root to it), `child(path, token)`, `stepOf(path)`
    (its last token), `node(path)` → Promise of a node, `strip(line, cur)` → cards (usually `stripCards`),
    `spot()` → `{ title, sub, sub2, tag, tagTip, tagEl? }` (tagEl: a node shown in place of the tag, the preflop page's
    cEV | ICM | Both), `edit()` (Change: back to the setup), optional
    `cardTools(node)` / `streetTools(card)` → `[{ label, title, run }]`, `onNode(node, step)`, and `panels`:
    `[{ id, title, tab?, column: 'mid' | 'side', when?(node), draw(ctx) → Node }]` with `ctx = { node, sel, cell,
    setSel, line, cur, screen, open, play, step }`.
  - **node**: `{ type: decision | chance | terminal, path, actor, actorKey, other, street, board[], pot, potStart,
    toCall, behind { key: bb }, stacks [[pos, bb]], spr, actions [{ label, short, kind, freq, ev, token, color,
    index }], cells { AKs: { combos, share, strategy[], ev, equity, eqr, actionEv[] } }, hands [{ combo, cls,
    weight, strategy[], ev, equity, eqr, actionEv[] }], values { key: { ev, eq, eqr, combos } } }`; a chance node
    has `cards`. Strategy arrays are in the answer's own action order (`action.index`). A preflop adapter fills the
    same shape (`street: 'preflop'`, no board).
  - CSS: section "Sims screen" of `app.css`, classes `sm-*`.
- **Desktop app** (`crates/theta-desktop`, 2026-12-18; designs "Desktop app: File menu" and "Desktop app: Save panel"):
  the native File menu (desktop.js receives its items; each page lists what applies with `fileActions`), theta's
  Format / Precision sheet before the system's Save panel, the Sims folder autosave, drops and Finder opens routed to
  their page (`files.js` routeOpen, `file_kind`), and the close
  button's unsaved dot. The browser build keeps the in-page dialogs (`isDesktop()` false). Screens:
  `results/desktop_files_2026-12-18/`.
- **Preflop on the Sims screen** (`js/simspre.js` on the foundation, model `js/simspremodel.js` tested in node by
  `crates/theta-server/tests/sims_preflop.rs`; the design's Study, StudyIcm and Main boards; 2026-12-19): a finished
  solve, an opened file or the last solve opens the Sims screen. The strip: ‹ Sims, the spot card (the spot's name,
  "8 of 2,891 left · 436 paid", the blinds as 2M/4M(4M); for an ICM solve the **cEV | ICM | Both** switch, else cEV;
  Change), a card per decision (position, stack at the start of the hand, the player's name from the tournament
  setup, every action most aggressive first with its frequency: All-in 41.25bb, Raise 2.3bb, Call 2.3bb, Fold), the
  players still to act as dashed cards, and the end of the line (HAND OVER: BB wins 2.5bb, an all-in; or FLOP with
  the pot and Study the flop: Postflop with the two ranges). The grid of the player to act (the foundation's views;
  EV in bb, under ICM CSTE: EV × chips in play ÷ prizes left, the server's factor (`icm_units` of nash); EQ
  where the server has it; theta's preflop EQR only with Settings > Advanced), the head (pot, every stack behind by
  position). Panels: **Hand** (CSTE under ICM), **Table** (each seat: what it did on this line, the blinds posted,
  folded seats greyed, the player to act marked, the stack behind; the pot), **ICM pressure** (ICM solves: risk
  premium and bubble factor of every player calling every other player's all-in, bubble.js `compute`, heat-coloured
  by the risk premium, the player to act's row outlined) and, with Both, **cEV vs ICM** (each action's frequency under
  ICM and under chip EV and the change; the selected hand's). cEV shows the chip EV solve of the same spot on the
  whole screen (solve.js startCompare, solved the first time it is asked for). The current card's Lock and Tree open
  the full browser below at that decision (locks, node menu, best response, quiz, exports, the tree); its "Sims
  screen" button comes back; Change goes to the tournament setup (Quick MTT) or the form. Store `preflop.view`
  'classic' keeps the three panes only (the older smoke pages set it).
- **Tournament setup** (`js/simstourney.js`, the design's Tournament board; the Quick MTT form's inputs and model,
  `tourneyform.js` quickParts and `tourney.js`, laid out in cards; 2026-12-19): the Sims home's Tournament spot and a
  tournament of its list open it (Sims › Tournament setup); Quick MTT | Tournament | Cash on top (the other two open
  the form in the three panes, whose "Tournament setup" button comes back). Navy band: players left, places paid,
  entries, the prize everyone left is sure of ("locked up each") and the next pay jump ("+$300K next jump, 8th to
  7th"). Tournament: the name, Open spot file… and Full form…, entries, prize pool, places paid, players left with − and
  + (44px), the stage buttons Bubble (paid + 1), FT bubble (the table + 1) and Final table, a slider from the final
  table to the entries (log scale), where the table stands. Payouts: Standard / Lobby ladder, WSOP (15 % paid), Day 1
  flight, the paid share or the pasted ladder, the ladder as bars (the place on the bubble dark) and its first ten bands
  with each one's share of the pool. This table: Chips | Big blinds, players, the blinds in one field (100/200(200)
  with a BB ante, 100(25)/200(25) everyone antes, 100/200 none; K and M accepted; a typo is shown and changes nothing),
  blind first / ante first for a BB ante, each seat's player (optional name) and stack with its bb, the other tables
  (average or listed stacks, Generate). ICM equity: each seat's $ equity (`icm`, Malmuth-Harville) updated as you
  type while every stack left is known and at most 20 are left; for a bigger field the equities come with the solve.
  The bar at the bottom: the model line, the memory line, Solve (⌘↵), Stop and the progress. Editing one input never
  changes another one the user typed: players left (typed, − / +, a stage, the slider) keeps the stacks; the blinds
  field changes only the blinds and the ante.
  The slider's marks (final table, in the money, the entries) sit at their places, the first flush left and the last
  flush right; a mark that would touch the one before it drops to a second row. Phones: the title row "‹ Tournament
  setup" with the tournament's name under it and Change (Quick MTT | Tournament | Cash) replaces the site header, as
  on the other Sims screens; ‹ goes to the Sims home.
- **Preflop**: spot on the left (Quick MTT, tournament or cash; presets; stacks by seat; SB, ante and who posts it — BB ante
  (blind first by default, ante first one click away; the order matters only when the BB is short of blind + ante)
  or everyone, always from the stack; Chip EV / ICM / FGS / satellite; PKO, KO, mystery bounties; push/fold or a
  full tree), sticky Solve bar with progress and Stop (in Fast mode the solve runs the server's Fast iterations or
  samples, the convergence line starts "Fast: accurate to … % of the pot", and Exact solves the hand again in Default
  mode). Middle: the line as a breadcrumb (click a step to go
  back), node info (who acts, pot, stack behind), the actions as colour-keyed buttons with frequency and EV, the
  strategy grid with its legend. Right: the hand panel (actions, combos), node locking (set a frequency — filled
  by EV — or paint an action's hands with the range editor; locks listed, unlock all; EV change since the lock),
  the ranges of every player who has acted, the equity table, replies before/after a lock; "Flop after Call …" opens
  Postflop with the pot, stack, both ranges and the folded players' ranges of a line that reaches the flop 2-way.
  **Stale result** (2026-12-17, `app/js/stale.js`, `spot_fingerprint`): after an edit of the spot (a field, Tournament ->
  Cash, push/fold -> full tree, a seat's model) the result on screen is compared with the form; when the spot is no
  longer the one solved, a line under the Solve bar says so and the page root gets `data-stale="true"` (accuracy,
  iterations and the study mode do not count). Postflop does the same (and a pack spot opened into the form).
  **Quick MTT** (2026-12-17, `app/js/tourneyform.js` on the model `app/js/tourney.js`): the quick tournament form,
  one section in GTO Wizard's order: players left, places paid and entries large at the top with where the table
  stands; players left, entries, prize pool; payouts (standard ladder 12.5 %, WSOP 15 %, Day 1 flight, or the
  lobby's ladder pasted: `payout_ladder`); the field (average, generated at Solve, or its stacks pasted; Generate
  fills the list); the table in chips or bb by position; blinds and ante (BB ante blind / ante first, every player,
  none); the model line (MTT ICM over the field, or ICM at a final table). Open spot file… loads a GTOW ICM spot
  file; Full form… hands the spot to the Tournament form.
  Since the merge (2026-12-16) the form also has what HRC's hand wizard had, in folding sections so the default form
  stays short: a name, up to 10 seats with a ⋯ per seat (duplicate, delete, move) and button moves, a chips column and
  a stack summary, "From a hand history…", the BB ante order (blind first since 2026-12-16, or ante first), straddles, a splash pot (bb; $ on the cash form; what it is in the tooltip), dead small blind, moving button, FGS depth
  (auto from the Settings' rules, manual, 3-way, blinds up), satellite valued by FGS, structures (pick, load, save,
  typical curve), the PKO share, MTT stacks (typed, pasted, generated, with the server's summary and a distribution
  chart), the engine (Monte Carlo or enumerated for any tree, hands dealt: until it has settled or a number, stop at a CI, play after the flop) and the
  betting tree (quick, HRC simple, advanced by position or scripted preflop; postflop off / simple / advanced;
  abstraction; check nodes; players per pot; HRC settings files; Preview of the tree with counts and memory per
  street). Sizes are checked as they are typed (`sizing_notation`); "?" beside a section opens its Help topic.
  The browser has a **Grid / Tree** switch (the decision tree as a treegrid with a strategy column), a ▾ on each past
  step of the line, the unit of a tournament (prize money, table equity, regular prizes), grid displays EV vs fold,
  EV vs best and Continuation, run options (more hands: until it has settled, a number or to a CI, reset, sampling, CFR+ / fictitious play, seed),
  the CI and convergence, a live refresh while sampling and a planner with a smaller sample target. Node commands
  work on push/fold and full (Monte Carlo) trees alike, from the node menu (right-click a cell, an action, a line
  step or a tree row): copy / paste range and strategy, edit range, lock / unlock as played, set strategy, frequency
  lock, best response, prune, prune children, reset strategies / regret. A postflop decision of a full tree is shown
  on a board (typed or picked; classes averaged by reach, a per-combo table). The side panel adds the players
  (exploitability, stack details, seat chance; click a seat to go to its decision), the table, the hand's settings
  and **Compared with chip EV**.
  **EQ (and EQR)** (2026-12-16; `nash` / `load` detail `eq`, computed by the server): the node header shows the
  range's EQ at a preflop decision, the hand panel each class's EQ. EQ is against one or two other players still in
  the hand (more: blank). **Preflop EQR is hidden by default** (2026-12-17: GTO Wizard has no preflop EQ or EQR):
  no EQR in the header, hand panel, tooltips or the grid's display menu unless Settings > Advanced > "Show EQR
  before the flop" is on (then as before: under chip EV and where the first action is a fold). The help topic
  "EV, EQ and EQR" explains both pages.
- **Hand ▾ menu** (Preflop, `app/js/handtools.js`): Save (viewer `.hrcv`, setup `.json`, download, rename);
  Export (CSV, grid as PNG / HRC HTML / CSV, range, strategies, to Pio, self-play hand histories); Analyse (quick
  graph, the four node plots, line EV sampling, bunching, bubble factors); Postflop (create a postflop calculation,
  change the abstraction, add postflop strategy data); Tree (add or replace an action, solve the selected branch);
  the hand's history. Items that do not apply are greyed with the reason as their title. Charts use a categorical
  scale of their own, never the action colours.
- **Postflop on the Sims screen** (`js/simspost.js` on the foundation, 2026-12-19): a finished solve, an opened file
  or the last solve opens the Sims screen: the strip (‹ Sims, the spot card "BTN vs BB · 37.7bb" with cEV / ICM and
  Change, the street cards with board and pot, a card per decision: position, stack behind, every action with its
  frequency, bNN / rNN sizes), the grid of the player to act, and the panels Runout hotness (if the street closes
  here: the call, a check behind or both checks; every turn card from postflop_turn_cards on the flop, every river
  card from postflop_river_cards on the turn; colour by either player's EV or the first player's bets; a click shows the card,
  Go to the turn / river opens it; Full report: the Turn cards dialog), Equity (both players' equity curves from
  postflop_study, hover shows both hands at that percentile; EV, EQ, EQR, combos and the pot), Hand and Insights
  (postflop_why for the class against the check or call, or the fold: value, bluff, denial, called by better, split, costs and the gain
  of each bet or raise, `*` where the action is taken under 5 % and the split is rough). Above the grid a note says how exact the solution is at this very decision (`js/fromhere.js`, words in `js/fromheremodel.js`; postflop_accuracy_at; asked once a decision is looked at for half a second, on a flop on a click, as it holds the spot), warns
  where almost nobody gets here (the marks of the rare spots before the flop), and on a turn or river has "Solve on from here" (postflop_solve_on; to the accuracy the hand was solved to, which it says; no button where the decision is that exact already): accuracy before and now, here and of the
  whole hand, and the actions whose frequency moved; in a hand above 1 % also that the hands that get here are that loose hand's (`ranges_text`). Above any answer that is not good (here, before the flop, 3-way, reports, My hands, Practice, Play's review) a note says so in
  everyday words with the button that helps (`js/qualitynote.js`, words in `js/qualitymodel.js`; the verdict is the server's: reference/quality.md); a good answer has none. The current card's "Try a size" (`js/othersizes.js`; postflop_other_sizes) takes other bet sizes for this decision and shows each action's
  frequency and EV with the sizes of the tree and with the new ones. The current card's Lock and
  the setup's full browser (locks, best response, quiz, exports) are one click away; Change goes to the setup, whose
  "Sims screen" button comes back; the page's ⌘ / Ctrl keys (Solve, Save, Open, undo / redo of locks) work on the Sims
  screen too. The form names the players by position (Out of position / In position: BB, SB,
  BTN ...; from a preflop line, its seats).
- **3-way** (`#/multiway`, "3-way" in the Postflop page's head; 2026-12-24; `js/multiway.js`, model `js/multiwaymodel.js`, settings
  `js/multiwaysettings.js`): a pot three or four players see. The form is the 2-way one's parts (`spotparts.js`: board, ranges; payouts,
  bunching, Advanced) with a position, stack and range a player, sorted into the order they act in; tournament stacks are entered by
  seat. Tree size and time are counted as the form changes. The result opens on the Sims screen: the strip with every player's decision,
  the grid (EV and strategy: the 3-way solver gives no equity and no EV per action), the hand, and *Players* (what each has left, the
  range that is here, EV, and what each could gain by changing alone). *Nodelock* on the current decision: a range per action, as
  solved to begin with, and the whole spot is solved again. The server keeps no open 3-way spot: a solve writes its file into the work
  folder and each decision is read from it by its line, so the page finds the last solve again after a reload. Save…, Open…, the files
  page and the Sims home know the kind. A preflop line three or four players see the flop of hands over the same way as a 2-way one
  (Study the flop; Flop after ...), with the solve's rake and bet limits, as a 2-way flop does. Players keep the names their file or call
  gave them ("A", "BU"), in the result, the nodelocks and the next solve; the position beside a name is the form's.
- **Stacks, pots, who acts, all-in** are never worked out in the page: every screen shows the `table` of the answer (preflop and 3-way) or
  `pot_start`, `behind`, `spr` (2-way). What an answer lacks is added to the answer, from the engine's state.
- **Auto sizes** (`js/autosizing.js`, model `js/autosizingmodel.js` tested in node by
  `crates/theta-server/tests/auto_sizing_model.rs`; 2026-12-23; `#/autosizing`, from the Postflop page's Auto sizes
  button): settings bar, size menu and max sizes on the left; the stat strip, Chosen sizes, First decisions (full menu
  against chosen sizes) and EV, EQ, EQR on the right. The colours are per decision, so a size's shade differs between
  the full menu's bar and the chosen one's. Contents: USAGE.md, `postflop_auto_sizing`.
- **Sims reports** (`js/simsreport.js`, model `js/simsreportmodel.js` tested in node by
  `crates/theta-server/tests/sims_report_model.rs`; 2026-12-19; the design's StudyReport, TurnReport and RiverReport
  boards): the FLOP card's Report (or a flop decision's Report tool) opens the flop report under the strip, the TURN
  and RIVER cards of a line that deals that card (`streetTools`) the turn and river reports; the open street card is
  marked, Report again, Esc, × or any strip card closes it (`screen.overlay(el, { street })`, the foundation's one
  addition). Left: the line as a tree: the earlier streets as steps (board, "BB Check · BTN b20 · BB Call"; a click
  opens that street's report), the report's street, OOP's first decision and, after its check, IP's (position, stack
  behind, SPR, pot, the mix over the flops or cards shown, each action at its frequency); OOP's check goes to IP's
  decision, IP's bet to the next street's report after OOP calls (on the solved flop; on the line's turn card).
  Right: EV | EQ | EQR (the shown player's, GTO Wizard's pot-share EV: both players' EVs add up to the pot; EQR = EV /
  (EQ x pot)), Flops | Textures (turn and river: Cards | Groups), the rank picker (three slots on the flop, one on
  the turn and river; a pair needs both), Pairing and Connectivity on the flop; Flops: one column per suit pattern
  (turn and river: per card group as postflop_turn_cards: overcards, pairs the top card, pairs a lower card, flush
  cards, straight cards, blanks; a card can be in two), its share of all flops or cards, an All row (weighted) and a
  mix bar per flop or card, sorted by board, by any action chip's frequency or by the number (click again to turn
  the order); a row opens that flop (the solved one on the Sims screen, another in the setup) or that card on the
  Sims screen. Textures / Groups: the weighted mix, each action's frequency, both players' EV, EQ and EQR per
  group. A flop the settled-root check flagged has the amber `!` and amber numbers, the averages that include it too,
  the title "N unsettled"; a turn or river report carries its solve's verdict (Unsettled, or Not checked for a solve
  run without the check). The flop report's set (N solved, 13, 44, 95, 184, 1,755) and Solve N flops run it through
  report_queue with the report settings (the settle check stays on), the rows filling in as flops finish, Stop;
  Settings… opens the report dialog (accuracy, sizes, Insights, best size, compare, CSV, and an Advanced section from
  `reportsettings.js`: a player model for one of the two with trust, IP's raise against a lead, device, solve again, and whose bet and
  which sizes Best size compares; both ways to run a report use them, and a report against a model carries "Against nit"). Best size solves both players at
  equilibrium: it does not take the player model, and says so where one is chosen; under a payout model its losses are prize money.
  Patterns… (`patterns.js`, model `patternsmodel.js`, operation postflop_patterns): where each player bets most and least, in
  sentences, and a table by kind of flop; a kind opens its turn cards, a kind of turn card its river cards.
  Turn and
  river report: two reads each of postflop_turn_cards or postflop_river_cards (after "" and the check), every card weighted by how often it
  comes with these ranges (`ev_weight`). Reports are not saved to files for now
  ([reference/reports-parked.md](reference/reports-parked.md)). The setup's Flop report…
  opens the same page. Phones: the line above the report, one column, 44px controls. CSS: section "Sims reports" of
  `app.css`, classes `sr-*`.
- **Phones and tablets** (every Sims page; 2026-12-19; the design's PhoneHome, PhoneTournament, PhoneHandStudy,
  TabletSims, TabletTournament and LaptopSims boards, note "devices"; section "Phones and tablets" at the end of
  `app.css`). Phones (640px and under): a Sims screen (postflop, preflop / ICM, a report under the strip) drops the
  site header (`.app:has(...)`; the strip's ‹ Sims goes home), the strip is the sticky bar of compact cards, the
  panels are tabs under the full-width square grid, the actions sit in the bottom bar; every control a finger uses
  is at least 44px (segmented controls, the report's tabs, slots, selects, sorts and closers, the tournament setup's
  inputs, checkboxes' rows, stage chips, the home's links); the strip's own rows stay compact (28px tools, 26px
  actions: the bottom bar repeats them at 52px). Touch screens of any size (`pointer: coarse`, tablets) get the
  same 44px controls. No page scrolls sideways at 390x844 or 834x1194 (only the strip scrolls, inside itself).
  Tablets and small laptops: the panels under the grid, the report's line above the report. Checked with
  `results/sims_redesign_2026-12-19/phone_audit.js` (headless Chrome: page width overflow, every visible control
  under 44px, sideways scrollers).
  Polish pass (2026-12-19, `results/sims_polish_2026-12-19/`): the tournament setup's phone title row (above);
  short landscape windows (under 600px tall, 641-1099px wide: a phone or tablet held sideways, a laptop at 200%
  zoom) drop the site header, show only the action taken on past cards and put the grid on the left of its card with
  the head and the view switches beside it, the grid down to 200px with the hands' names only, so it stays whole; the
  grid is measured again when what sits above it changes height (a tablet turned to landscape kept it 40px past the
  bottom); `viewport-fit=cover` with the app clear of a notch and the status bar (`env(safe-area-inset-*)`), the
  bottom bars clear of the home indicator, the app `100dvh` tall (100vh on browsers without it); 44px on every touch
  screen for the logo, the top bar's sections, the players-left slider and the panels' and reports' text buttons; no
  key hints (⌘↵) and no keyboard-shortcuts button on screens without a keyboard; on touch the Sims selects are drawn
  by the page at 44px (Safari keeps its own select at a fixed height); under 900px the breadcrumb shows only the
  page's own name; the ICM pressure table sizes its columns to their numbers and the runout cards' text scales with
  them (a wide fallback font, Linux's DejaVu Sans, overlapped both); text at WCAG AA contrast (the greys of names, notes and zero-frequency
  rows; the app's third text colour `--text-3` is #6b6e74; the runout cards' ink is black or white, whichever reads;
  the Each combo cells are lighter). An all-in reads All-in (with the chips behind) everywhere a size is shown: the
  server tells an all-in from a bet by the stack the tree was built with (UPI's `set_eff_stack` keeps whole chips:
  37.71bb behind builds an all-in of 37, which read "b607"), and the screen and the reports also take a bet or raise
  that leaves under a chip (and a tenth of the stack) behind as the all-in (older answers and saved reports). The one
  size where the grid cannot stay whole: a phone-width window under 400px tall (a 1280x720 laptop at 200%, 640x360),
  whose phone layout needs the grid's 240px and the bottom bar.
  Checked in real browsers by `results/gui_merge_2026-12-16/smoke/devices.mjs` (Playwright; below, Testing).
- **FGS in the Postflop form** (2026-12-24): Model FGS takes the payouts, every stack behind in preflop order (the BB last; the
  two positions say who is in the hand), small blind, ante and who posts it, hands ahead (blank: automatic), moving button and
  dead small blind. A preflop FGS spot that reaches the flop fills them, seats included;
  one with a straddle becomes chip EV with a note, as the form has no straddle for the next hands.
  **Payouts and Advanced in the three setups** (2026-12-24, `preflopadvanced.js` on `preflopsettings.js`): the Tournament form has
  Chip EV, ICM, FGS, Satellite (seats, what one is worth, bubble cash, a target stack that wins a seat) and Continuation (a choice without settings; FGS
  suits most tables). *Advanced*
  is the section of the Postflop page (below) with the preflop settings: Algorithm (fictitious play or CFR+; Monte Carlo's sampling and
  boards per showdown; the seed; rare spots: solved when they are opened, or all after the solve; bunching), Values after the flop (the betting tree, exact flop solves, the leaf net, and their own
  settings, which show once one of the two is chosen), Betting tree (live caps on what goes in), Payouts (how a field's ICM is
  computed), Where it runs. The Quick MTT form shows only what counts for an exact push or fold solve. What is changed is kept with the
  form (`more`), goes with the spot, and comes back from its nash arguments. A hand solved with exact flop solves or the leaf net is
  solved in one go: its flop values are not kept, so Run options and nodelocks refuse it and say so. **Solved with** (beside Run
  options and on the Sims spot card): engine, accuracy, payouts, bunching, what follows the flop, device, the changed settings.
- **Postflop setup**: builder (board picker, pot and stack in bb with SPR, OOP/IP ranges as mini grids that open the
  range editor, paste, or take a range from the preflop node; bet-size presets with their memory: SRP, SRP with a flop raise, SRP two sizes, 3-bet
  pot, simple; the Raise % pot fields take raise sizes by level with `|` ("33,55 | a": first raise 33 or 55 %, later
  raises all-in; USAGE "Raise sizes by raise level"); rake and Washington presets; Chip EV or ICM; accuracy with the **Fast / Default** study-mode switch and **Accuracy holds for** (an opened file fills in its own accuracy, rule and iterations: its nodelocks and re-solves go there until something else is typed, and the next spot has your own again; each player, or the average of the two: one setting for every page, also in Settings, kept in `settings.accuracyOf` of this browser and put into every call that starts a new solve by `stoprule.js`; an open spot goes on by the rule it was solved by); "% of pot" blank by default: the street's
  default, 0.05 on a flop and 0.5 on a turn or river, shown as the placeholder, the rule in its tooltip; a form saved
  with the old 0.5 becomes blank once; "Max iterations" likewise blank: 2000 on a flop, 1200 on a turn or river, a form
  saved with the old 1000 becomes blank once).
  **Bunching effect** (2026-12-24, `bunchingform.js`, data in `postflopform.js`): On (marginal) / Off / Separable / Exact (from the turn
  on), and one line that says who folded and where that comes from. *8-max charts* is the default: the players' positions go to the
  solver as `seats`, which reads the folds from Theta's charts (U9 to BB, 2 to 9 players); the kind of pot and the
  stacks before the flop are read from the spot and can be set. *Players at the table* stands beside the positions, bunching on or off: heads-up (2) the big blind acts first. The positions are
  always sent, and a pair that cannot be is refused with what to change. Else the *Preflop line* the spot or a range came from ("From preflop…"
  puts the player on their seat too), a *Preflop file* or a *GTOW file*. Where the positions are missing (a file that has none) or
  impossible, Solve asks for them first: *Solve with these folds* or *Solve without bunching*; the form never leaves bunching out by
  itself. Changing a position to a seat that folded on the line drops the line's folds. A pill beside the accuracy and on the Sims spot card names
  what the solve used (Bunching, Bunching separable, No bunching), the folded seats, those left at random cards, or the reason. A file or
  pack spot opens with the setting it was solved with. The 3-way page and Auto sizes use the same section and send the same.
  **Payout model** (2026-12-24, `payoutform.js` on `payouts.js`): Chip EV, ICM, Satellite, FGS, Continuation. ICM and satellites take
  the *other tables* too (their stacks typed, pasted, or generated from players left and the average): the whole field's ICM. Satellite:
  seats, what one is worth, bubble cash, or a target stack that wins a seat. Bounties: knockout, mystery (the average envelope),
  progressive (one a player, the share paid at once, the average elsewhere). Stacks *as a list* (the two players', the others') or *by
  seat* (a table of every seat, the two players marked, a bounty beside each stack); FGS and Continuation play the next hands, so they
  are by seat, with the blinds, the ante and the button's rule. A line under the model says where the table stands ("40 left, 18 paid").
  Everything carries over from preflop and comes back from a saved spot; only a straddle under FGS and seats without a name do not, and
  the form says so.
  **Advanced** (2026-12-24, `advanced.js`; a page's settings are data: `postflopsettings.js`, `advancedmodel.js`): one section, closed at
  first, in groups (Betting tree, When the solve stops, Memory, Where it runs, Algorithm) with a search. The heading counts what is
  changed ("2 changed"); a changed setting has *Default* beside it, the section *Back to defaults*. Each has one line: what it does, what
  it costs; the field shows its default. A setting without effect here, or refused with another one, is disabled and its line says why
  ("Not used: tournament payouts need Theta's algorithm"). Every field has the API's name as `data-arg`; `showArg("equity.payouts")`
  opens and focuses it, which a mistake in the form does. A new setting is one entry in the list. A setting that only details another
  one (`under`) stays out of sight until that one is chosen; the search finds it.
  What the answer warns of (`answerWarnings`) stands as lines under the accuracy on the 2-way, 3-way and preflop pages, what asks to solve again
  in amber; the 2-way and 3-way pages have them under "Solved with" too.
  **Solved with** (`usedsettings.js` on `usedmodel.js`), under the accuracy line and on the Sims spot card: accuracy and iterations,
  payouts, bunching, device, storage, algorithm, and the other settings changed.
  Under Solve the accuracy line: "Fast · accurate to 1.4 % of the pot" (or Default), the simpler tree when Fast used
  one, and **Exact** after a Fast answer (the same spot in Default mode on the same handle: the server continues the
  Fast solve when it kept the tree, so the answer is Default's). An **Unstable** badge (amber) follows the accuracy
  line and the side panel's Exploitable when the spike guard flagged the solve (`accuracy_warning`: a last-iterate
  solve still spiking when its grace ran out); its tooltip has the numbers only ("Final 1.24% · Best 0.31% (it 340) ·
  Grace +250 it, 12.3 s"). While the guard extends a solve the progress line adds "spike guard to N it".  An
  **Unsettled** badge (amber) sits in the same places when a solve run with the settled-root check (`settle`) stopped
  at a limit with its first decisions still moving (`settle_warning`; tooltip "Moved 8.9 pts · Band 5 pts · 300
  it").
  The app's postflop solves send `settle: "early"` (2026-12-20, docs/USAGE.md "Early stop"): a solve stops at the
  accuracy or earlier once the street's first decisions have settled under the 0.5 % floor. A label first on the
  accuracy line says how it stopped: **Settled** (accent: the early stop; tooltip "Moved 0.2 pts · Band 2 pts · 0.09%
  of the pot · Floor 0.5% · Target 0.05% · 187 it") or **Target** (the accuracy reached; tooltip the exploitability, the
  target and the iterations, and how much the first decisions still moved; amber when they still moved more than the
  band, so the shown frequencies may not be final). The Sims screen's spot card shows the
  same label after the cEV / ICM tag (`stopLabel` in `js/simsmodel.js`). A limit, a cancel or an opened tree has no
  label (the Unsettled / Unstable badges and the accuracy text say those).
  A **device badge** follows them (2026-12-19, `deviceLabel` in `js/devicelabel.js`): **GPU** or **CPU+GPU** (accent;
  tooltip the kernel or the GPU's share), **CPU · GPU unavailable** (amber, `run.device_warning`: a GPU is there but
  the solve ran on the CPU; the tooltip is the reason and its fix, e.g. "no Vulkan driver (install the NVIDIA Vulkan
  ICD: libnvidia-gl-595)"), **CPU · GPU being measured** (grey; tooltip the class), **CPU · GPU not measured** (grey, since 2026-12-25: this computer has not measured this kind of solve; tooltip why the CPU and what
  measures it) and **CPU** (grey; tooltip "CPU:
  measured 1.8x faster than the gpu for turn/small/chipev on this machine"). No badge on a machine without a GPU.
  **Packs…** (fast packs) in the pane head: the server's packs
  (`fast_pack`) with how many spots are ready and the disk they take, Run pack (overnight; a job with progress and
  Stop), Clear, and Open on each spot (fills the form with exactly that spot and solves it: instant when ready).
  Browser like Pio's: board and line breadcrumb,
  actions, a deck to pick the turn/river at chance nodes (← → to compare cards), the matrix of the player to act
  with per-combo data, a sortable per-combo table (weight, equity, EV, each action) narrowed by the pinned hand,
  both ranges, the solve's game values. Node lock: as is, overall frequencies (filled per combo by EV gain), one
  hand class's mix, unlock; then before/after game values. A frequency typed is the one locked (`js/frequencies.js`): the actions
  left alone take the rest, more than 100 % is said; an action nobody takes has no EV, so every hand takes it as often. Undo and
  Redo bring a nodelock back on the hands it held. After every solve of the open spot again the accuracy line, *Solved with* and the
  labels are the new solve's.
  **What stays** (2026-12-26): the page keeps what the solve said (`postflop.solvedInfo`) and shows the open spot again after a
  reload only when board and pot are its own (a restarted server gives the same handles to other spots). A file opened leaves nothing
  of the spot before, has its own seats, and the form it fills counts as the solved spot, so an edit is said. What a file's request
  leaves out (sizes, cap) is filled as the server does.
  **EV, EQ and EQR** (2026-12-16, GTO Wizard's three numbers, computed by the server: `postflop_node`'s `values`,
  `class_values`, `eqr`; USAGE.md "EV, EQ and EQR"): the hand panel (hover or pin a hand) shows the class's EV, EQ
  and EQR for the player to act and, on the next line, the other player's EV, EQ and EQR with the same class (or
  "not in range"); the grid's display menu has **EQR** (a diverging heat around 100%, 0% to 200% end to end, the
  number in each big cell) beside EV and Equity; the per-combo table has EQ, EV, EQR columns (sortable; CSV too);
  "Ranges here" gives each range's EV · EQ · EQR. The Best response and Insights grids keep each class's EQ and EQR in the
  hand panel; the Study summary adds EV and EQR rows; the flop report table has OOP and IP EQR at the root. Under ICM
  EV is in $ and EQR comes from chip EV, shown beside it in bb (the combo table gets a Chip EV column). EQR uses
  GTO Wizard's pot P (2026-12-17: facing a bet, the street's starting pot plus the player's chips on it twice; with no
  bet outstanding the whole pot; USAGE.md "EV, EQ and EQR" for the general form), so it reads as in GTO Wizard. **EQR is shown only where it exists**: at decisions,
  and not at all (no column, display option, hand-panel part or "Ranges here" EQR) where the node has none, e.g.
  ICM without a chip EV; inside a node that has EQR a hand with EQ 0 shows "–". A help topic ("EV, EQ and EQR",
  linked from "Ranges here" and the combo table) gives the formula and worked examples, one facing a bet. Under a
  study filter the grid's class EQR is blank (each combo's is in the table).
- **Study tools** (2026-12-14 evening): under the postflop grid a "Study this node" section with tabs (Summary,
  Equity graph, Buckets, Hand categories; operation `postflop_study`); a click on a bucket, category or draw filters
  the grid, the hand panel and the combo table to those combos (rebuilt per class from the combos). Quiz (`Q`) on
  both pages: a dialog that deals hands, grades the choice and keeps a session score. Flop report dialog
  (`postflop_report` as a job: estimate, progress per flop with the partial table, averages by texture as stacked
  bars, click a flop to use it; Max iterations 0 = auto: each flop until its first decisions settle, under the
  server's safety cap). A flop whose first decisions had not settled when its solve reached the cap (the settled-root
  check, `settle_warning`) has an amber **Unsettled** badge after its name, tooltip with the numbers only ("Moved 8.9
  pts · Band 5 pts · 300 it"); the "Every flop" heading adds "N unsettled" (the flops in the tooltip). Side by side (`V`): a second grid with another player's range, hover synchronised.
  Combos display: each cell divided into its 4/6/12 combos, each with its own split. In the hand panel each combo
  card's colour blocks have a tip laid out like the app's other tips (the action's swatch and name, the combo, then
  frequency, weight, the action's EV, the hand's EV and EQ in a small table; after GTOpen 1.48.5). EV in cells: the hand's EV in
  the bottom-right corner on a translucent chip of the page colour (readable on any action fill), only in grids with room
  (cells ≥ 30 px) and the Strategy display; it is skipped where it would touch the isolate-action % at the bottom
  left. Study charts use two player colours (OOP blue `#2459c9`, IP orange `#c26a12`; checked for colour-blind separation and contrast), never the action colours; text stays in text
  colours; the graph has a legend, direct labels, a crosshair and a tooltip.
- **Exploit tools** (2026-12-14 night, `app/js/exploit.js`; ideas from GTOpen's Browse, reimplemented): a *Grid view*
  switch above the actions (Solved / Best response / Insights: tabs inside the panel, no new page). Best response draws each
  hand's best reply (pure per combo) with the action colours; Insights draws how often a hand bets with four reason colours
  (value teal `#2f8f83`, bluff `#c0703f`, denial `#7b68b5`, called by better (on the river Block) `#c9a33a`, costs in the text-3 grey; a view of
  its own with its own legend, never mixed with the action scale) and lists one line per kind of hand: gains to the
  right of a zero line, costs to the left, hover to preview the hands on the grid, click to keep them. The locks bar
  under the line: one chip per lock (who, where, mix; click to go, × to remove), Undo / Redo, and an amber "older
  solve" line with Re-solve when locks changed without a solve. Trust the read sits under the lock box in the hand
  panel: a 5 % slider, Solve, Sweep, and a small chart (EV against the read solid in the accent colour, worst case
  dashed in text-2; points clickable, a title on each).
- **Exploit ladder** (2026-12-20, `app/js/ladder.js`, model `app/js/laddermodel.js`; design B of
  `results/nodelock_ladder_2026-12-20/mockups/`): a fourth grid view, Ladder (`X`, or Exploit… in the lock box), in
  place of the grid. A setup row: the player to act in our position names, the leak (over-folds, over-calls,
  under-bluffs, bets / raises less: only those the decision allows; what each moves in its tooltip), the steps (`+5 +10
  +20`), "earlier nodes at theory", Run ladder (a job, `postflop_ladder`, the page's progress and Stop). Then one column per
  step, Theory first: the leak's frequency (`*` when the range could not fill the step), the other player's reply (a
  segmented switch when there are several: before this decision, after each action) as an action bar, its mix and a
  13x13 canvas by hand class (fixed size, never scrolls), both players' EV (Theory) or change (steps, green / red).
  Clicking a step opens its saved tree on the page without closing the spot (the locks bar shows the ladder's locks);
  Theory goes back. Below: the lines that change most (one row per line and action, the change in points per step).
  CSV / JSON export (`postflop_ladders`); a spot with several ladders has a picker. Ladders come back with a `.theta`
  file.
- **Paused** (2027-01-01): My hands with Practice, and player models, have known faults and are hidden: not in the top bar, under no key, on no
  form, in no report. `js/paused.js` has one switch for each; setting it to false brings all of it back. A saved link says that the page is
  paused. A spot solved with a player model still opens, says who plays as what, and has **Take it off and solve again**. What is written
  below of these pages holds with the switches back.
- **Player models** (2026-12-15, `app/js/models.js`; ideas from GTOpen's Manage models, evidence badges and Play as
  model): a Models page (`O`, `#/models`): the presets and saved profiles on the left (kind, measured / estimated
  counts), the editor on the right (preflop table: position × spot × fold / call / raise / all-in % and sizes;
  postflop table: street × tendencies), every number with its evidence badge (teal `n 412` measured, grey `est`,
  dashed `EQ` equilibrium; typing over a measured number makes it estimated), Copy, Delete, and "From a hand database…" (the program VAULT's) (filters,
  read-only, as a job). The Preflop setup has a Player models section (a model per seat, the hero, trust the read on /
  off with a 5 % slider); the side panel shows the decision's model numbers against what the seat plays and the
  equilibrium, and with trust the trust panel (Sweep runs `preflop_trust`). The Postflop side panel has a Play as model
  box (model, player, preflop raiser, Lock and solve, Off); the model is the first chip of the locks bar (accent
  border) and a click drops trust the read down over the grid (× or Esc close it).
- **Restart note** (top of the app): when the program on disk is newer than the running server (`binary_newer` in
  `/api/server`) or the page needs operations the server lacks, a quiet amber line asks for a restart (dismissable).
- **Files** (2026-12-14, `app/js/files.js`): Open… and Save… in the spot header of Preflop and Postflop. Save is a
  dialog with the format as a segmented control (theta `.theta` first and default; HRC `.hrcz` on Preflop; PioSOLVER's `.cfr` is parked,
  [reference/cfr-parked.md](reference/cfr-parked.md)), a one-line description of the chosen format, the file name (a bare name is in the theta folder; the
  extension follows the format) and, for `.theta` only, the precision (Exact f32 / Small strategy16) with what it
  means. A push/fold preflop solve saves its setup (`.json`) instead. Every save makes the folder of its name (`fileOut`); a hand opened
  that does not say what it is (chip EV) is a tournament with an ante or chips of 100 and more a big blind, else a cash game
  (`gameKind`). Open is a path field with the formats it takes
  (`.theta`, `.hrcz`, `.hrcv`) and the recent files (kind, name, format); a file of the other page is handed
  over to it (`app.pendingOpen`) and opens there. Recent files (`app.recent`, this browser, 12) also appear on the
  Sims home under Continue. The chosen format and precision are remembered. Both dialogs browse the theta folder
  (folders with size and date, Up, New folder, Upload from this computer, all files or only openable ones); Save asks
  before replacing a file and can also download a copy.
- **What Theta works on** (`app/js/running.js`): a solve belongs to the server (`GET /api/jobs`), not to the page that began it. While something
  runs, every page and every tab has "n running" in the top bar; its list has each one, whoever began it (another tab, the command line, an agent): what it solves (the server's `about`, pot and stacks in the page's unit), its time,
  how far and how good it is, Show and Stop. A call somebody waits for has Stop alone: its answer goes to them. A page
  that is opened or reloaded follows the solve its tab began (`postflop.job`, `multiway.job`, `preflop.current` in the tab's store; a new tab
  takes the last tab's), with the form, the progress and Stop, and shows the answer. A page that is left stops watching, never the solve.
  What the server does for the Postflop or the 3-way page is one state (`solvestate.js`: asked, running, silent, stopping, done, failed, lost); Solve, Stop, the progress bar
  and the top bar are drawn from it and keep nothing of their own. All pages watch by one loop (`follower.js`): a server that is away for a while ends nothing, the page says "Theta is not answering. Trying again…" for up to ten minutes
  and goes on when it answers; a Stop it did not hear is told again.
  A page's form and the solve it shows are one question, the one the server keeps, or the page says that the form has changed, also while it solves (`stale.js`,
  `formandsolve.js`): Show fills the form, and asks first where what was typed was never solved; a page with a solve at work opens no file; opened from elsewhere, the
  file is shown and the solve goes on in the list. A solve the server has no more (it was restarted) is said to be lost.
- **Back** with a dialog open closes the dialog and stays on the page (`main.js`).
- **Files** page (`D`, `app/js/library.js`): every file of the theta folder (four levels), newest first, search,
  kinds (preflop, spots, postflop with 3-way, hand histories, other: what the server reads in a `.theta` file, `fs/list`), Open (to the right
  page), Download, Import for hand histories, `⋯` Rename (`F2`), Move and Delete (`Del`, always asks), and a drop zone that uploads. The work
  folder (solves nobody saved, uploads) and the steps of ladders show with "Show Theta's own files" only.
- **Import** page (`I`, `app/js/importer.js`): hand-history files (several, from this computer or the theta folder)
  or pasted text (the import from a tracker, `tracker.js`, is hidden until it has read a real database: `trackerOffered`); tournaments and
  hands tables (sort, filters, pages of 400), the import log, Show history; **Quick analyze** (`review_hands`: prizes,
  KO bounty, warning and mistake thresholds, strict all-in) with a verdict per hand and the Nash range grid; Open in
  Preflop fills the spot form with the hand.
- **My hands** page (`M`, `app/js/myhands.js`; `my_hands`): hand-history files or pasted text (a hand read twice is
  kept once, "N repeated hands skipped" under the drop area), Review, then Mistakes / Leaks / You vs the solve /
  Trend. The Played column takes the action's colour (fold blue, check / call green, bet / raise red, all-in purple:
  the chart colours, darkened for text). Opening a mistake outlines its rows all the way round and replays the hand
  from the deal in the right pane: seats (players still in the hand outlined in the accent colour with card backs,
  folded seats faded), the actions step by step in bb with bets and raises told apart ("bets 2 bb", "raises to 7.5 bb";
  the chips on hover), and a last Result step (showdown or end of the hand, who took what,
  the cards shown, your result in bb, rake only where it can be rake). A graded postflop decision shows the hand's own
  action and theta's in bb (chips on hover), says when your size was graded as the tree's nearest one or the hand was
  solved in the smaller tree (2026-12-17). Each graded postflop decision shows theta's
  mix, an Odds block and a Why block per other choice. Odds (`decisions[].odds`, after GTOpen 1.53-1.54): one row each
  for pot odds, equity, the call's EQR, call − fold (bb), MDF and the folds a bluff needs: the number, a bar with a
  line at the number it is read against (equity and the call's share against the pot odds, the solve's continue share
  against MDF, the solve's folds against what a bluff needs), and the sum in the hand's own amounts; definitions in the
  rows' tooltips (formulas: docs/reference/my_hands_odds.md). Why (`decisions[].whys`, after GTOpen 1.52): your action
  against every other choice the solve has there, folds included; where yours is not the solve's best, the block
  against the best comes first, with a Best tag at that action; each block "louder over quieter: ±bb", yours marked, the kind of bet or call, then the
  parts (a call against the fold: Favourite; Underdog, gains; Chops; Underdog, loses; Favourite, loses). A result without `whys` shows the older
  Insights block (`decisions[].why`: the bet against the check). Open in Postflop fills the Postflop form, bet sizing included (the hand's sizes and common ones, the widest
  set whose tree fits in 70 % of the free memory, `treeMemory` of postflop/common.js). After GTOpen 1.46-1.49
  (results/gtopen3_2026-12-17).
- **Practice** page (`X`, `app/js/practice.js`, model `practicemodel.js`; `practice_round`, `practice_grade`,
  `practice_score`; after GTOpen 1.60.0, the redesign canvas's Practice board): your own decisions from the last My
  hands review (this session's, else the one My hands saves in the work folder as `practice/last_review.json`; My
  hands also has a Practice button). Left: Your leaks, grouped by Spot / Class / Position / Street, each with misses
  ÷ decisions and the EV lost at the table (worst first, a bar against the worst), Hands a round, Mix in hands you got
  right, Close ones only, Drill (the chosen leak) and Mix all. Middle: the strip (the spot, each street with its cards
  and actions, the seat to act and what it faces), your cards, the board, Pot / To call / Behind / Ante, the choices
  as buttons most aggressive first (keys 1-9); after a pick, the verdict (As Theta, or Miss · −Xbb), Theta's mix in
  words, what you played at the table, Theta's strategy for your cards (frequency "X% of the time", EV and cost per
  action), EV / EQ / EQR / pot odds, Open in Sims (postflop) and Next hand (Space). The round's end: As Theta, EV lost
  beside At the table, the misses table, New round and Repeat my misses. Right: This round (the count, a dot per
  hand, EV lost, At the table, Repeat my misses) and Lately (the last rounds, kept in this browser). Hand data stays
  on this computer.
- **Tools** page (`K`, `app/js/tools.js`): ICM (equities, satellites, folding into a seat), bubble factors (heat
  grid of bubble factors / risk premiums, copies, export), range equity (two or three ranges, outcomes, equity by
  hand), Badugi (`app/js/badugitool.js`: heads-up Play vs a quick or blueprint bot, review after each hand, last-round solve, ranking, and a suggested draw),
  structures (built-in and custom library) and the API console. Heat grids use a sequential scale of their own.
- **Settings, Help, About, updates** (the ⋯ menu): Settings (study mode Default / Fast, remembered on this device;
  threads, working-file interval, tournament unit, ask before leaving, FGS depth rules, library files, tracker
  database), Help (`#/help`: the topics and the keys),
  About (version, server, memory) and the update line (Check for updates, Update now, Build and restart).
- **Play** (`G`, `app/js/play.js`, model `app/js/playmodel.js`; redesigned 2026-12-18 from the approved design
  boards Play, PlaySetup and PhonePlay): Play vs theta, in the redesign's palette (navy `#00175A`, blue `#006FCF`,
  white panels on `#F4F4F4`; actions keep the action colours). Blinds are written one way everywhere: `100/200(200)`
  with a BB ante, `100(25)/200(25)` with an ante from everyone, `100/200` with none; amounts with no space (`7.3bb`).
  - **New match** form: Mode Session (a stack 10-200bb, every hand from it; ante No ante / Online / Live (BB ante) /
    Custom with the ante in bb, who posts it (Everyone, BB ante, BB ante with the ante first) and from the stack or on
    top; the blinds shown as `100/200(200)`) or Match (a heads-up freezeout: the structure HU turbo / HU hyper / Live
    (BB ante) from `play_structures`, or Custom; the starting stack in chips with its bb at level 1; Blinds Go up by
    time / Go up by hands / Stay the same, every N minutes or hands; whether theta's thinking counts toward the level
    clock; the levels table (level, blinds, when it starts, the stack in bb; the first 8, Show all); Custom levels are
    typed as `100/200(200)` (a level that does not read yet is marked and Deal waits; the others keep what you typed),
    + Add level, × removes one; Import CSV or JSON (`sb,bb,ante,ante_type` lines, `100/200(200)` lines or JSON); Save
    as my structure (kept on this device as Custom). theta thinks 1s / 3s / 6s / 10s (default 10s: theta tanks up to
    it). Deal; Resume last session.
  - **Header bar**: Play vs theta, Session or Match, the stack (bb or starting chips), chip EV, theta's time; hands and
    net; the **bb / Chips** switch (every amount on the page: seats, bets, pot, sizes, review, session; remembered);
    New session / New match (asks first when hands were played).
  - **Table**: the level strip (hand number, current blinds, next blinds, a bar and the time left in the level, Pause /
    Resume (`P`); by hands: the hands left; a session: hand and blinds). One felt per screen shape, you bottom centre:
    an oval on desktop (seats on an ellipse, `seatMap` places 2 to 9 seats; only heads-up is played), a tall felt on
    phones. Each seat is round (name, stack behind) with its cards peeking above it (theta's face down until a
    showdown), its last action this street tagged under it (Posts 1bb, Checks, Bets 2.25bb, Raises, Calls, All-in,
    Folds); the dealer button lies on the felt in front of the dealer's seat; bets sit toward the centre; one pot pill above the board. While theta
    thinks a ring around its seat fills toward its time and the tag counts the seconds ("Thinking 6.2s"); your move
    shows on the table at once. Seats, cards and chips scale with the felt on short windows. No SPR or street labels.
  - **Your move**: the bet panel (size chips: All-in, then theta's sizes largest first, named bNN after the flop and
    rNN when raising (the raise as % of the pot after calling); a chip selects its size, the slider, − / + by half a
    big blind, the size field in bb or chips (a size out of range marks the field and turns the button off), the button
    "Bet 1bb · b33", "Raise to 6bb" or "All-in 38bb" in the chosen chip's colour) beside the passive buttons (Check, or
    Call with the amount and Fold). Keys: F fold, C check / call, A the all-in size, 1-5 a chip, B the size field,
    Enter bets, N or Space the next hand, P pause. After a hand: the result (and the all-in equity and EV), Review,
    Next hand; a paused match only Resume; the end of a match its winner, Session and New match.
  - **Side panel** (beside the table; under it below 1180px; on phones a full-screen sheet opened from the level
    strip's Review, closed with Table): Review (‹ Hand n ›, both hands, the result; your decisions with street, action
    in our notation, verdict (Best, In mix, Small mistake, Mistake, or **Unsettled**: a decision whose solve had not
    settled is shown with its numbers but not graded, no EV loss, no best action; the tooltip gives how much it still
    moved) and counted loss; the chosen one: the line with the board, pot and amount to call, your combo and verdict,
    the legend, the 13x13 grid of theta's strategy for your range there (square, cell height = the class's weight, your
    class outlined; it fits the window), Action / Frequency / EV for your combo, the EV loss line and the source),
    History (the PokerStars hand history, Copy), Session (blinds, hands, bb/100 ± 95%, all-in EV, net, EV loss,
    decisions, the biggest mistakes (each opens its review), a match's results by level and by stack, theta's thinking
    times, Copy all hand histories, New session / New match).
  - Phones (390px): the whole screen with no scrolling (level strip with Review, the felt, the bet panel with five
    chips, the slider, the field and the bet button, the passive buttons at the bottom), tap targets 44px or more. The
    session id is remembered: the page resumes it.
- **Ranges (range editor)**: the grid on the left, sized to the window; beside it the brush and the tools in tabs
  (Select: rules and top %; Text: the text box, import and copy; Combos; Saved; Compare; EVs when given), remembered
  in this browser, so nothing that edits the range sits under the grid (a right-click on a hand opens Combos, ⌘B
  Saved, a compare Compare). The dialog version uses the window's height. Paint and erase with a brush (100/75/50/25/custom), right-click a hand for its 4/6/12
  combos, suit filters (only ♠, no ♥, ♦♦ suited) on a hand or the range, rules (pairs, suited, offsuit,
  broadways, connectors, gappers, Ax, invert), top X% by the server's ranking with % and combos live, a text box
  in sync both ways (HRC, Pio, GTO Wizard), import from a GTO Wizard saved tree or a solved node, copy as HRC /
  Pio / GTO Wizard, saved ranges (`theta-ranges.json`: folders, search, save as), undo/redo, compare two ranges
  (both / only this / only the other). The same editor opens as a dialog wherever a range is an input. Since the
  merge: shift-click paints a hand and every better one of its kind, the top-% fill can be exact or grow/shrink the
  range (ranked by EV when the editor was given EVs, with Filter by edge ⌘E and an EV view of the grid), range
  warnings, and Manage… for the saved-ranges library (categories, rename, copy / cut / paste, move, import, export,
  another library file).

## Advanced sections of the smaller pages (2026-12-24)

`pageadvanced.js` draws the lists of `pagesettings.js` as the Postflop page's Advanced section; what is changed is kept with the page's
own settings. **Auto sizes**: the all-in as a size like the others, raises fixed, rounds, sizes dropped below a use. **My hands**:
accuracy and iterations of the flops, bunching, no explanations (faster), the flop ranges by role. **Play**: the first button, each deck
twice with the cards swapped, fixed iterations, how a size Theta did not expect is answered. **Play as model**: streets, accuracy,
iterations. **A model from VAULT**: until a day, your own hands, corrections by raise size.
Beside them: **Bonus…** in the nodelock box (`incentives.js`, postflop_incentives: a bonus in bb on an action while solving; the box says
when a spot has one), **Within (bb)** for Practice's close hands, **Remove** on a ladder, the first hand number and date of self-play
histories, **Nutted, equity from** in Study, **Solve further…** on a 3-way spot, and Settings > **This computer** (`tunesection.js`, tune:
what was measured, every automatic choice and where it comes from, Measure, Forget).

## What is typed

Amounts, lists of amounts, bet sizes, a lobby's payouts and blinds are read by `js/typed.js` alone (table: `tests/typed.mjs`) and go to the server as numbers; ranges are
read by the server (`js/rangetext.js`, `gtow_range`). The rule: read whole, or refused with the reason and the place; a text with two readings is never guessed.

- **American numbers, in English, only** (the owner, 2027-01-01): a point is the decimal point, always (12.500 is 12.5); a comma stands between thousands, in groups of
  three (1,000, 12,500, 1,000.50). 12,5 and 1.000,50 are refused: "Use a point for decimals: 12.5." `$1,000` and `2.5K` are read.
- In a list (`readList`) a comma with a space after it, a space, a semicolon or a new line separates; a bare comma does where it cannot stand between thousands (50,30,20).
  "500,300,200" can be read in two ways and is refused. Where a comma was taken for one between thousands the field says what it read ("Read as 20 · 15,100": `listField`).
  A list of sizes (`readSizes`, `sizesIn`: "33,125") never reaches 1,000: every comma separates, and "2,5" says "Read as 2 · 5".
- A lobby's payouts (`readLobby`: "1  $1,234,567", "10-12  $40,000", "4th-6th  900", "1 | 25%") go to `payout_ladder` as places and prizes.
- What is typed and not read stays in its field, marked, and nothing starts beside it (`js/refusals.js`). The `value` of a refused number field
  (`num()`) is not to be had: reading it throws the refusal, so `Number(x.value) || 50` never goes by the 50; a preview catches it and says it, and
  listens by `atEveryEdit(fields, look)`, as a refused field sends no `input`. A form keeps the last good number of each field, so its
  numbers go to the server, or to another page, through `argumentsOf(form, build)` only: it gives the arguments or the refusal. `smoke/refused.mjs` finds every field, button, menu and key by itself
  and fails for any request that carries a number which is no longer on the screen (`node run.mjs refused-preflop`, in parts of a minute or two; one part: `refused-preflop@2`).
- An ante behind the blinds is the big blind's where it is as big (1000/2000/2000, 1000/2000(2000)) and everybody's where it is under half the big blind (100/200 (25)); one in between is asked for: 100/200 BB ante 100, or 100(100)/200(100).
- A number field is `num` (ui.js), never `<input type="number">`, which drops what it does not expect. The app writes its own numbers with `plain` and `listText`, so that
  they are read back; what is no number leaves a field empty, and stands as "?" in a list, which no form takes.
- A field with something unread in it is marked (`checked`, `data-unread`). A page calls `readable(form)` before it solves; `dialog` does it before its main button.
- `dialog({ accept })` does what the button is for while the dialog is open: refused, it stays with what was typed and says why.

## Types (scripts/check-app-types.sh)

The app is plain JavaScript modules, served as they are; TypeScript only checks them, on a developer's machine and in CI (lint and the page part). Types stand in
JSDoc comments and in `crates/theta-server/types`:

- `operations.d.ts`: `Arguments` and `Answers` of every operation, made by `theta-api/tests/app_types.rs` from the JSON Schemas and from the shapes
  of the golden answers (`tests/golden/shapes`). `call`, `run` and `runJob` take the operation's name and know both. A field the app reads and no golden
  answer has: let a golden case show it.
- `server.d.ts`: files, jobs, live sessions, updates; held to a running server by `theta-server/tests/app_types.rs`.
- `ui.d.ts`: what `h` (ui.js) takes.
- `unchecked.txt`: the files that are not held to it yet. It only gets shorter: `scripts/check-app-types.sh FILE.js` lists a file's faults, `--lower` takes the
  clean ones off. A name or an import that does not exist fails in every file. A new file starts checked.

In code: `/** @import { Answers } from '#types/operations' */`, then `@param {Answers['postflop_node']} node`. `any` needs its reason on the same line.

## What the app covers (2026-12-24)

Every operation and argument of the API has a line in `crates/theta-server/tests/data/app_coverage.tsv`: the module of the app that
sends it, or the reason why the app does not have it. `crates/theta-server/tests/app_coverage.rs` fails when one is added without a
line, when a line names a module that does not send it, and when a name is gone. The list to read:
`node tests/app_coverage.mjs OPS_JSON web/app/js tests/data/app_coverage.tsv --markdown` (OPS_JSON from `theta ops --json`).

## Borrowed ideas (ideas only; no images, logos or CSS were copied)

- **PioSOLVER**: bet sizes as short text per street ("33,75", "a"); a live memory figure while building the tree;
  strategy browser with board + line, per-combo (suit-level) table; stepping through turn/river cards with arrows;
  node locking that re-solves the rest of the tree.
- **HRC** (from the decompiled views in pie-rs/re and its docs): the hand setup's order (table, equity model and
  payouts, betting); ranges per action at every decision; range editor gestures (click-drag painting, right-click
  for details); convergence shown during the solve.
- **GTO Wizard** (public help pages): the line as a horizontal breadcrumb; action totals that filter the grid
  when clicked (isolate); cell height by range weight; hover a hand for its combos; sortable combo table narrowed by
  the selected hand; numbers keys for actions; overall-frequency locks filled by EV order.
- **GTO Wizard** (public pages, again): the equity graph (equity against share of range), equity buckets, hand
  categories with strategy per category, range and nut advantage, the trainer's verdicts and EV loss, side-by-side
  ranges, combo-level cells, flop reports by texture.
- **PioSOLVER aggregate reports**: one tree solved on a weighted set of flops, first actions by texture.
- **GTOpen** (github.com/MatthewPDingle/GTOpen, Apache-2.0; its docs and web code read, nothing copied): best response
  without a re-solve, trust the read (restricted Nash response) with its sweep chart, the Insights split of a bet's gain,
  lock chips with undo / redo and the older-solve banner, freezing the line, scaled frequency locks, the restart note.
- **Deepsolver / Poker Academy**: one-click default trees (our size presets); before/after EV table after a lock.

## Testing, and what is not yet seen on screen

Devices and engines (2026-12-19, `results/sims_polish_2026-12-19/`): `smoke/devices.mjs` (in the GUI merge folder; npm
package `playwright-core`, an optional dependency of the smoke folder; Chromium falls back to the installed Google
Chrome) walks every Sims page state (home, tournament setup, its preflop solve, a postflop solve, its turn after a bet
and a call with the all-in, the flop report under the strip) in Chromium, WebKit and Firefox at phone (360x780,
390x844, 430x932, 844x390), tablet (834x1194, 1024x1366, both ways round; touch, `pointer: coarse`), laptop
(1280x720, 1440x900), desktop (1920x1080, 2560x1440) and 200% zoom sizes, and runs `smoke/device_audit.js` in each:
sideways scroll, text over text, cut or "…" text, WCAG AA contrast, touch targets (44px; the strip's compact rows
counted apart), the range grid square, whole and not scrolled to, all-ins never written as a bet size, runtime errors;
once per engine keyboard focus visible on 30 Tab stops and the grid holding still while the panels fill in.
`DEVICES_QUICK=1` is the web gate's set (the smoke page `devices`: Chromium at five sizes, WebKit at a phone, Firefox
at a laptop; about 1.5-2 minutes); `DEVICES_SHOTS=dir` saves a PNG of each, `DEVICES_WIDE_FONT=1` swaps in Verdana (as wide
as Linux's DejaVu Sans, the fallback of WebKitGTK without Helvetica or Arial).

Quick MTT (2026-12-17, `results/tourney_form_2026-12-17/`): `smoke/pages/tourney.mjs` (jsdom: standard ladder 12.5 %
and WSOP 15 %, a pasted ladder, Open spot file… with the shortest table and the MTT spot with the fewest left, every expectation read from the spot file; a seat fewer keeps the BB's side; Solve sends the spot's `theta_request`), the layout
view `preflop-quick` (headless Chrome, a1_ladder_24 solved; screenshot in that folder), and
`crates/theta-server/tests/tourney_form.rs` (every GTOW ICM spot file through the form's model: its request equals the
`theta_request`, and players left, places paid, seat names and model are the file's; in node). Both read their
expectations from the spot files, so a rebuilt fixture does not break them.

One light theme and ranges that fit (2026-12-16, `results/ui_light_ranges_2026-12-16/`): `smoke/layout.mjs` (in
the GUI merge folder) renders the app in headless Chrome over the DevTools protocol at 1280x720, 1280x800, 1440x900
and 1920x1080 and checks that the main range grid of each view (Ranges page, the editor dialog from every opener,
Preflop and Postflop with and without side by side, Tools equity, Play review, Import's Nash grid) and the
editor's brush, tabs and every tab's panel show whole with every pane at the top, that every grid is square and
no taller than its pane shows, that the document never scrolls, and that with the system in dark mode the page
stays light with no dark rule, no switch, and a stored theme forgotten.

GUI merge (2026-12-16, refactor phase 5; `results/gui_merge_2026-12-16/`): `smoke/run.mjs` loads the app's modules
in jsdom against a running theta-website, one node process per page, and drives every page and dialog (29 pages,
about 500 checks; any runtime error fails the page). All pass. Not seen on screen yet: everything the merge added (the
spot form's folding sections, the tree view, the node menu, the board view, the side panel's new sections, the Hand
menu's dialogs and charts, the Tools, Files and Import pages, Settings, Help, About and the update line, the file
browser in Open / Save). The list of what to look at by eye is in that folder's README.

Earlier passes:

`results/gui_2026-12-14/smoke.mjs` loads the app's modules in jsdom (no browser) against a running theta-website
(`node smoke.mjs all|ranges|preflop|postflop|turn`, with jsdom installed next to it) and drives the flows: the
range editor (link with a range, rules, undo, suit filter, top 10%), a preflop final-table solve (walk, lock a
frequency, replies before/after), postflop river and turn spots (solve, walk, chance card, ← →, Backspace, lock at
the root with game values and replies before/after). All pass with no runtime error.

Visual pass (2026-12-14 afternoon, headless Chrome driven over the DevTools protocol; screenshots in
`results/gui_2026-12-14/shots/`): start page, preflop (empty and after a final-table ICM solve), postflop (empty and
after a Kh7d2c solve) and the range editor, in light and dark, at 1440 px and preflop at 1024 px. Fixed then: grid
labels were white on the empty part of cells whose fill (by weight) did not reach the label (now the label takes the
fill's ink only where the fill covers it); seat names now follow theta's convention counted back from the BB (U9 U8
U7 LJ HJ CO BTN SB BB) in the spot form, the breadcrumb, the strategy title and the equity table; range text in the
postflop spot column no longer breaks inside a hand ("KJo+"); help text uses "their". Second pass: the range editor in a dialog (it opened scrolled to the
bottom because focus moved to its text box: dialogs now focus without scrolling and open at the top), the
frequency-lock dialog (fine), 1100 px (the 13-card deck overflowed the 260 px spot column: columns may shrink and the
labels get smaller under 1200 px) and 820 px (the columns stack; fine). Not checked: the desktop app (Tauri).

Study tools pass (2026-12-14 evening; `results/gui_study_2026-12-14/`, settings in its NOTES.md): EV in cells, the
study tabs (summary, equity graph with hover, buckets and hand categories filtering the grid), the combos display,
side by side (postflop, and preflop at a decision after an all-in), the quiz (postflop and preflop) and the flop
report (in progress and done), light and dark at 1440 px. Found and fixed then: `postflop_node` leaves out per-hand
and per-class EV and equity whenever a hand of the 1326 has no value (blocked by the board): the app now fills them
from the players' 1326 rows (`enrichNode` in postflop/decision.js); bucket names were blank; `[hidden]` lost to `display`
rules (now `!important`); the legend under a study filter gives the filtered combos' frequencies.

GTOpen-inspired tools pass (2026-12-14 night, stream W23; jsdom only, no browser): `node smoke.mjs exploit` (a river
spot: Best response and Insights views, an Insights line previewed and pinned, lock as is without solving, the chip, Undo,
Ctrl+Shift+Z, Re-solve, trust the read Sweep with its chart points, a chip's go and ×, the Blockers tab, grid filters
with include / exclude / suits and Clear, the three height modes) and `node smoke.mjs hands` (My hands: paste, Review,
mistakes, replay with →, Leaks, You vs the solve, Trend, Open in Postflop) and `node smoke.mjs report` (a tiny
spot on 13 flops twice: By hand class, Compare, Best size). Not seen on screen yet: the WHY bars and
reason colours, the trust chart, the lock chips bar and older-solve line, the restart note, the Blockers grid, the
combo columns, the breadcrumb ▾ branch menus, the report's Group by / Compare / Best size tables and the My hands page.

Reports and preflop pass (2026-12-15, stream W28 "reports", after GTOpen): the flop report dialog runs reports through
the server's queue (`report_queue`): Run reads "Add to queue" while a report runs, waiting reports are listed with ×,
STOP stops the running one only; "Takes about / roughly" under the form; Standard report sizes (a tick box, on by
default) replaced the Tree select (since 2026-12-19 a Tree select again: GTO Wizard sizes, the default, Standard
report sizes, Setup form sizes; results/report_sizes_2026-12-19); "In short" (a folding block on top of an open report; flops in it are links). The
Postflop page has **Turn cards…** at the turn card after the flop and at a turn decision (dialog: kinds of turn card,
click a kind for its cards, a card to go there; `turncards.js`). The Preflop page shows the memory check under the
form (RAM needed of total and free, GPU memory: none, solves on the CPU; red when it does not fit), "Reached" beside
the decision, and on a decision reached under 0.1 % a note with the action that led off the solution and **How to study
this line** (its "Open player models" raises the `theta:player-model` window event for the player-model flow). Cash
Advanced tree: Re-raises add the callers' money, Opens / 3-bets / 4-bets by seat.
