# theta GUI: design

The default interface is the **theta app** (`/app/`, files in `crates/theta-server/web/app/`). The older
interfaces stay one click away ("Other views"): Classic (every HRC-style function, menus and docks),
Studio, Lab and the first postflop page. How to use the app: [USAGE.md §14](USAGE.md#14-gui-http-api-and-mcp-server).

## Principles

- **Dense but calm.** A light neutral background (dark theme: near-black), hairline borders for structure, no
  shadows except on floating things (menus, dialogs, toasts), one accent colour (ink blue) for focus and the
  primary button. No gradients, no glass, no emoji, no hero banners, no filler copy. Text is left-aligned; numbers
  are tabular and right-aligned.
- **The grid is the hub.** Every page centres on a 13x13 hand grid; the legend, the hand panel, the per-combo
  table and the ranges are views of the same selection (hover or pin a hand, isolate actions).
- **One action colour scale everywhere** (grid, legend, buttons, breadcrumb, tables), fixed and not themed:
  all-in `#6616bb`; bets and raises big→small `#b0574a #c9705f #da9083 #e4aba0`; call/check `#a5c9a2`;
  fold `#6da2c0`. A cell is split left→right from the most aggressive action to fold; a mixed hand is drawn as
  its mix, never as one colour. The cell's height shows the hand's weight in the range (reach), toggled with H.
- **Keyboard first.** P / F / R switch pages, 1–9 take an action, Backspace steps back, Home goes to the root,
  ← → step through turn/river cards, ⌘↵ solves, Esc stops, ? lists every key. Composite widgets take one tab
  stop and move with the arrows; the grid announces the focused hand to screen readers.
- **Numbers formatted one way:** big blinds with 1 decimal ("12.5 bb"), frequencies as "43%" (one decimal in
  tables), EVs signed with 2 decimals, combos whole when they are whole.
- **Honest about cost.** The postflop builder shows the tree's memory live as sizes change; before a big tree
  (postflop over 1 GB or half the free memory; a Monte Carlo preflop tree over 500 MB) a dialog shows memory,
  free memory and threads and asks. While a solve runs: progress, elapsed and remaining time, and the server's
  memory in the top bar.
- **The server does the work.** Range texts are parsed by `gtow_range` / `range`, HRC notation is produced by
  `range`; the app never re-implements a solver rule.

## Screens

- **Start**: three ways in (Preflop, Postflop, Range editor), the last spots, the classic interface.
- **Preflop**: spot on the left (tournament or cash; presets; stacks by seat; SB, ante and who posts it — BB ante
  or everyone, always from the stack; Chip EV / ICM / FGS / satellite; PKO, KO, mystery bounties; push/fold or a
  full tree), sticky Solve bar with progress and Stop. Middle: the line as a breadcrumb (click a step to go
  back), node info (who acts, pot, stack behind), the actions as colour-keyed buttons with frequency and EV, the
  strategy grid with its legend. Right: the hand panel (actions, combos), node locking (set a frequency — filled
  by EV — or paint an action's hands with the range editor; locks listed, unlock all; EV change since the lock),
  the ranges of every player who has acted, the equity table, replies before/after a lock; "Flop after Call …" opens
  Postflop with the pot, stack and both ranges of a line that reaches the flop heads-up. Solving reuses Studio's live sessions.
- **Postflop**: builder (board picker, pot and stack in bb with SPR, OOP/IP ranges as mini grids that open the
  range editor, paste, or take a range from the preflop node; bet-size presets with their memory: SRP, SRP with a flop raise, SRP two sizes, 3-bet
  pot, simple; rake and Washington presets; Chip EV or ICM; accuracy). Browser like Pio's: board and line breadcrumb,
  actions, a deck to pick the turn/river at chance nodes (← → to compare cards), the matrix of the player to act
  with per-combo data, a sortable per-combo table (weight, equity, EV, each action) narrowed by the pinned hand,
  both ranges, the solve's game values. Node lock: as is, overall frequencies (filled per combo by EV gain), one
  hand class's mix, unlock; then before/after game values.
- **Study tools** (2026-12-14 evening): under the postflop grid a "Study this node" section with tabs (Summary,
  Equity graph, Buckets, Hand categories; operation `postflop_study`); a click on a bucket, category or draw filters
  the grid, the hand panel and the combo table to those combos (rebuilt per class from the combos). Quiz (`Q`) on
  both pages: a dialog that deals hands, grades the choice and keeps a session score. Flop report dialog
  (`postflop_report` as a job: estimate, progress per flop with the partial table, averages by texture as stacked
  bars, click a flop to use it). Side by side (`V`): a second grid with another player's range, hover synchronised.
  Combos display: each cell divided into its 4/6/12 combos, each with its own split. EV in cells: the hand's EV in
  the bottom-right corner on a translucent chip of the page colour (readable on any action fill), only in big grids
  (cells ≥ 46 px) and the Strategy display; it is skipped where it would touch the isolate-action % at the bottom
  left. Study charts use two player colours (OOP blue `#2459c9` / dark `#5b8ae6`, IP orange `#c26a12` / dark
  `#c97f2e`; checked for colour-blind separation and contrast), never the action colours; text stays in text
  colours; the graph has a legend, direct labels, a crosshair and a tooltip.
- **Files** (2026-12-14, `app/js/files.js`): Open… and Save… in the spot header of Preflop and Postflop. Save is a
  dialog with the format as a segmented control (theta `.theta` first and default; HRC `.hrcz` on Preflop, Pio `.cfr`
  on Postflop), a one-line description of the chosen format, the file name (a bare name is in the theta folder; the
  extension follows the format) and, for `.theta` only, the precision (Exact f32 / Small strategy16) with what it
  means. A push/fold preflop solve saves its setup (`.json`) instead. Open is a path field with the formats it takes
  (`.theta`, `.hrcz`, `.hrcv`, `.cfr`) and the recent files (kind, name, format); a file of the other page is handed
  over to it (`app.pendingOpen`) and opens there. Recent files (`app.recent`, this browser, 12) also appear on the
  start page under Continue. The chosen format and precision are remembered. Classic's Save As lists "theta Save
  (.theta)" first (and "theta Strategies (.theta, 16-bit)"), Studio's save dialog proposes `name.theta`.
- **Ranges (range editor)**: paint and erase with a brush (100/75/50/25/custom), right-click a hand for its 4/6/12
  combos, suit filters (only ♠, no ♥, ♦♦ suited) on a hand or the range, rules (pairs, suited, offsuit,
  broadways, connectors, gappers, Ax, invert), top X% by the server's ranking with % and combos live, a text box
  in sync both ways (HRC, Pio, GTO Wizard), import from a GTO Wizard saved tree or a solved node, copy as HRC /
  Pio / GTO Wizard, saved ranges (`theta-ranges.json`: folders, search, save as), undo/redo, compare two ranges
  (both / only this / only the other). The same editor opens as a dialog wherever a range is an input.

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
- **Deepsolver / Poker Academy**: one-click default trees (our size presets); before/after EV table after a lock.

## Testing, and what is not yet seen on screen

`results/gui_2026-12-14/smoke.mjs` loads the app's modules in jsdom (no browser) against a running theta-server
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
from the players' 1326 rows (`enrichNode` in postflop.js); bucket names were blank; `[hidden]` lost to `display`
rules (now `!important`); the legend under a study filter gives the filtered combos' frequencies.
