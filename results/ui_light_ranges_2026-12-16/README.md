# One light theme, and ranges that fit the window (2026-12-16)

Kevin's two asks for the theta app (`crates/theta-server/web/app/`, also the desktop app):

1. Remove dark mode completely: one light theme.
2. "If you click edit [the range chart] is too big and I need to scroll down when I was editing. I should never need
   to scroll down to see a range or edit a range."

The UI only: no operation, golden or engine changed.

## 1. Dark mode removed

- Gone: the theme button in the top bar, the `T` key and its line in the shortcuts (and Help, which lists them),
  `js/theme.js` (and its entry in the server's embedded files), the `themechange` events and their listeners
  (`main.js`, `rangeviewer.js`, `editor.js`), the sun / moon / auto icons, the `?theme=` address parameter, and
  every dark rule of `app.css` (the base tokens, the study player colours, the hand-tool chart colours, the heat
  scales: the `:root[data-theme="dark"]` and `@media (prefers-color-scheme: dark)` blocks).
- The light colours are the ones light mode had, unchanged: action colours, heat scales, chart and player colours.
- `index.html` says `<meta name="color-scheme" content="only light">` and `:root` says `color-scheme: only light`, so
  a Mac in dark mode leaves form controls and scroll bars light (and Chrome's forced dark mode leaves the page alone).
- A theme stored by an older version (`pie.pref.theme` in the browser's storage) is removed on load and never read.
- Desktop app: the window is created with `.theme(Some(tauri::Theme::Light))` (`crates/theta-desktop/src/main.rs`),
  so its title bar and the webview stay light under a dark system; `tauri.conf.json` has no theme setting.
  `crates/theta-desktop/check.js` now reports the page's `color-scheme`, background and whether the webview still
  sees a dark system. Not compiled here (Tauri is outside the workspace and the disk was short); the builder call
  is Tauri 2.12.7's `WebviewWindowBuilder::theme`, read in its source.

## 2. Range grids that fit the window

**How.** `js/fit.js` sizes every 13x13 grid from the window's height as well as its width: the side is the smallest
of the width the grid is given, its largest size (640 px; 600 px in the editor; 300 px compact) and the height left
under its top in the pane, page or dialog body that scrolls it, measured as if that were scrolled to the top (a
dialog body counts up to its max-height). Cells stay square; never under 240 px (17 px cells, labels readable).
One window listener and one ResizeObserver (the box, its scroller and the scroller's children) measure again on any
size change, a note added above the grid, a pane resized. A grid further down a list (the ranges of every player in
a side panel) is not shrunk for nothing: it keeps its size, never taller than what the panel shows, so one scroll
shows it whole. Where the grid leaves room for it (wide windows), the legend sits beside the grid instead of under it.

**Range editor** (`js/editor.js`, the Ranges page and the dialog every range input opens): the grid on the left,
its column as wide as the fitted grid; beside it the brush (always) and the other tools in tabs: Select (rules, top
%), Text (the text box, its format, warnings, import and copy), Combos, Saved, Compare, and EVs when the editor was
given EVs. The tab is remembered; a right-click on a hand opens Combos, ⌘/Ctrl+B Saved, a compare Compare. The
dialog may use the window's height (`dialog({ tall })`, body up to `100vh - 150px`) and focuses the grid, so the
brush keys work at once.

## Checks

`results/gui_merge_2026-12-16/smoke/layout.mjs`: headless Google Chrome over the DevTools protocol (no npm package),
a fresh browser context per view, each view at 1280x720, 1280x800, 1440x900 and 1920x1080. With every pane at the top
it checks that the view's main grid (and in the editor the undo / redo / clear bar, the brush, the tabs and each
tab's panel; in a dialog its header and its primary button) is inside the window and inside every box that clips it;
that every grid on the page is square, has cells of 15 px or more and is no taller than what its pane shows; that the
document never scrolls; and, with the system in dark mode (emulated), that no stylesheet rule mentions
`prefers-color-scheme` or `data-theme`, the page is light, `color-scheme` is `only light`, there is no switch and `T`
does nothing, and a stored dark theme is ignored and forgotten. The jsdom smoke's `home` page checks the same theme
points without a browser.

Server: `THETA_THREADS=4 THETA_WEB_DIR=crates/theta-server/web theta-server http --addr 127.0.0.1:8793` (fast-test
build), macOS 26, M3 Pro, the machine shared with other agents.

| View (what) | 1280x720 | 1280x800 | 1440x900 | 1920x1080 | Before (main grid) |
|---|---|---|---|---|---|
| Ranges page (editor) | pass, 563 | pass, 600 | pass, 600 | pass, 600 | cut at 1280x720 (bottom 746); text box and tools under the grid |
| Editor dialog (Postflop range Edit, Preflop "Edit a range…", node menu Edit range, Tools, …) | pass, 496 | pass, 576 | pass, 600 | pass, 600 | grid cut by the dialog body at 1280x720 to 1440x900 |
| Editor dialog with EVs (EVs tab) | pass, 496 | pass, 576 | pass, 600 | pass, 600 | as above |
| Preflop strategy grid after a final-table solve | pass, 469 | pass, 549 | pass, 640 | pass, 640 (legend beside) | cut at 1280x720 and 1280x800 (bottom 881) |
| Preflop side by side | pass, 326 x2 | pass | pass, 376 x2 | pass, 616 x2 | fitted already (width-bound) |
| Preflop lock "Edit a range…" (editor dialog over a solve) | pass | pass | pass | pass | cut, as the dialog |
| Postflop strategy grid after a river solve (+ OOP / IP compact ranges in the side panel) | pass, 433 | pass, 513 | pass, 640 | pass, 640 | cut at 1280x720 and 1280x800 (bottom 917) |
| Postflop side by side | pass, 326 x2 | pass | pass, 376 x2 | pass, 616 x2 | fitted already |
| Postflop builder, Edit on a range (editor dialog) | pass | pass | pass | pass | cut, as the dialog |
| Tools, range equity (two compact grids) | pass, 300 x2 | pass | pass | pass | fitted already |
| Play vs theta, Review grid (compact, side panel) | pass, 300 | pass, 297 | pass, 300 | pass, 300 | whole, below the decision list (one scroll) |
| Import, Quick analyze Nash grid (side panel) | pass, 267 | pass, 267 | pass, 307 | pass, 307 | whole, below the hand details (one scroll) |
| Theme with the system dark | pass (6 checks) | | | | dark page, a switch, `light dark` |

Numbers: the main grid's side in px. Full output: `layout_after.txt`; the run on the old page: `layout_before.txt`
(only its grid lines; the old editor has no brush section or tabs to find). Not measured in a browser, same viewer
code so the same fit: Compared with chip EV (side panel), the saved-ranges manager's preview, the boardview of a full
tree and the exploit views (they draw on the main strategy grid). The Tools page's equity-by-hand table is a heat
table, not a range grid (13 rows of 34 px, about 455 px; whole under the results, one scroll).

Other gates: theta-server's tests (49 pass, fast-test), the jsdom smoke `node run.mjs` (29 pages, 502 checks, all
pass, 0 runtime errors), `scripts/check-docs.sh`.

## Screenshots (800 px wide)

- `before_ranges_1280x720.png` / `after_ranges_1280x720.png`: the Ranges page (the before shot is dark: headless
  Chrome followed the Mac's dark mode, as the app used to).
- `before_preflop_1280x720.png` / `after_preflop_1280x720.png`: Preflop after a final-table solve.
- `before_editor-dialog_1280x800.png` / `after_editor-dialog_1280x800.png`: the range editor dialog.
- `after_preflop_1920x1080.png`: a wide window, the legend beside the grid.

## For Kevin to decide

- The range text box is now a tab (Text) beside the grid instead of always under it.
- At 1280x720 / 1280x800 the Preflop and Postflop grids are 430-550 px (cells about 32-41 px): the EV-in-cells
  numbers show only from 46 px cells, so they disappear there; the legend sits under the grid (the action buttons above
  carry the same frequencies and EVs).
- Play's review grid and Import's Nash grid fit whole but sit under the review / hand details in the side panel, one
  scroll down; moving them up would rearrange those panels. (Done 2026-12-17: both come first now,
  `results/ui_dialogs_2026-12-17/`.)
