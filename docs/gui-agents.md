# Brief for agents extending the web GUI

theta has one GUI, the **theta app** (`crates/theta-server/web/app/`, served at `/app/`; `/` leads there). The
older interfaces inherited from pie-rs (Classic, Studio, Lab, the first postflop page) were merged into it and
removed on 2026-12-16 (refactor phase 5).

Read first:
- `docs/GUI.md`: the design principles (dense and calm, one fixed action colour scale, mixes drawn as mixes,
  keyboard first, accessible) and every screen.
- `docs/reference/server-and-gui.md`, "One interface uses the server": the app's modules and what each does.
- `docs/USAGE.md` §14: what a user does on each page.
- `theta ops` lists every operation with its JSON schema; `theta call <op> '<json>'` runs one.

Rules:
- Plain HTML/CSS/ES modules, no build step, no frameworks, no network dependencies, no `innerHTML`. Reuse
  `app/js/ui.js` (h, dialog, field, num, select, segmented, button, toast, runJob, store), `menu.js`,
  `settings.js`, `rangeviewer.js`, `range.js`, `actions.js` (the action colours). Never `window.alert`,
  `confirm` or `prompt`.
- The GUI calls API operations only (`api.js`) and never re-implements a solver rule; a missing capability is a new
  operation in theta-api (with its golden case), not page code.
- A new file in `web/` goes into `ASSETS` in `crates/theta-server/src/http.rs` (`every_web_file_is_embedded` checks).
- Test with `results/gui_merge_2026-12-16/smoke/` (jsdom against a running theta-website; add a page there for what
  you build) and, where the look matters, by eye in light and dark at 1440 and 1100 px. Run
  `node results/gui_merge_2026-12-16/coverage.mjs` after adding API calls: every operation and argument key the GUI
  sends must appear in a `golden_api` case.
- Update GUI.md, USAGE.md §14 and server-and-gui.md in the same change.
