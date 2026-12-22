# The update line: design A and the shell's rows (2026-12-20)

The owner chose design A for the update line under the top bar: one line, **Version 8** · you have 7 · <the release's
title>  [Update now]  Hide, with no sentence in it. What a button does is its tooltip (`title`), and the same for the
other states. Doing it, a layout bug of the shell showed up and is fixed here.

## The bug

`app.css`: `.app { display: grid; grid-template-rows: var(--bar-h) 1fr; }` with four children (top bar, restart note,
update line, page). Only two rows were named, so whichever note was shown second in the DOM order took the `1fr` row
and stretched: with the restart note hidden, the update line was a 381px blue block at 1568x773 (a real desktop window),
309px at 1280x720, 688px at 1920x1080, and the page started under it (`before_home_*`, `before_home_available_1568x773`).
With both notes shown, the restart note stretched instead. On the Sims screens only the Sims home showed it: the
solve screen's page was taller than the row, which hid the stretch at some sizes but not at 1920x1080 (198px).
On phones the Sims screen drops the bar and set `grid-template-rows: minmax(0, 1fr)`, one row for three children:
the restart note was squashed to 9px and drawn under the update line (`before_solve_restart_phone_390x844`), and the
update line alone to 9px (`before_solve_available_phone_390x844`).

Fix: `.app { --bar-row: var(--bar-h); grid-template-rows: var(--bar-row) auto auto minmax(0, 1fr); }` with each child
pinned to its row (`.app > .bar { grid-row: 1 }`, `.restart-note` 2, `.up-line` 3, `.main` 4). A hidden note leaves
an empty `auto` row (0px). The three phone / short-landscape overrides that drop the bar (`.app:has(.sm-host ...)`,
`.app:has(.ts-host ...)`, the 600px-tall landscape rule) now set `--bar-row: 0px` instead of replacing the rows, so
the notes keep their rows above the page there too.

## Design A

`js/update.js` `draw()`:

| state | line | tooltip |
|---|---|---|
| available | **Version 8** · you have 7 · title [Update now] Hide | Update now: "Restarts theta; solves in progress stop" (or "Builds the new version; restart theta after") |
| available, manual copy | **Version 8** · you have 7 · title · `git pull`, then `cargo build --release` | the server's instructions |
| rebuild | **Files are version 8** · running 7 [Build and restart] | the text: "Updated without a restart, or its build failed"; the button: what it does |
| updating | **Updating theta** · step | |
| restarting | **Updated** · restarting… | |
| updated | **Updated to version 8** · restart theta to use it | "The program running is still version 7" |
| reload | **theta is now version 8** [Reload the page] | "This page is from the version before" |
| blocked | **Version 8** · you have 7 · title · why · `git pull`, then `cargo build --release` | the whole instruction |
| unsupported | **Version 8** · you have 7 · title · can't install here: why | "Get the new version from its repository" |
| failed | **Update failed** · why [Try again] | Try again: the server's `recover` text |

The text is cut with "…" before the buttons are (its tooltip is the whole text); on phones it takes two lines at
most. On touch screens the line's and the restart note's buttons are 44px. The confirm dialog when a solve is running
is unchanged. The warning notes' text (restart note; failed, blocked, unsupported) was `--warn` #9a6a00 on its tint,
3.87:1 (under WCAG AA, found by the device audit once the restart note was visible); now #7a5300, 5.6:1.

## Screenshots

`before_*` the app as on main (da7cd10), `after_*` this branch; Google Chrome through Playwright, theta-website
(fast-test) with a scratch root. The update states are not real: the browser answers `GET /api/update` (and adds
`binary_newer` to `GET /api/server` for the restart note) itself, with Playwright's `page.route`; nothing in theta or
its update path changed for this, and no version file is read. Names: `{home,solve}_{state}_{device}_{size}.png`:

- views: `home` the Sims home; `solve` the Sims screen of a small postflop solve (Kh7d2c, pot 6.1bb, 37.71bb behind,
  BB vs BTN, 40 iterations; no ante: a postflop spot);
- states: `available`, `restart` (available under the restart note), `updating`, `failed`;
- sizes: `phone_390x844` and `tablet_834x1194` (touch, mobile emulation), `laptop_1280x720`, `desktop_1920x1080`;
  plus `home_available_1568x773`, the same desktop window;
- after only: `after_tournament_restart_phone_390x844` (the tournament setup, which drops the bar on phones) and
  `after_solve_restart_phone_landscape_844x390` (the short-landscape rule).

`*_measures.json`: per shot the bar's, notes' and page's top and height, the notes' overlap, sideways scroll, the
line's text, and what the device check's audit (`../gui_merge_2026-12-16/smoke/device_audit.js`) found in the notes
(contrast, text over text, cut text, touch targets under 44px). Before: 8 of 33 states with findings (the restart
note's contrast; on the phone's Sims screen the notes over each other). After: 33 of 33 pass.

Repeatable: `SMOKE_SERVER=http://127.0.0.1:PORT/ SHOTS=. PREFIX=after node shots.mjs` (`ONLY=phone,bug` for some
sizes), against a theta-website started with `THETA_WEB_DIR` at the web folder to shoot.

## Checks

- jsdom smoke (`../gui_merge_2026-12-16/smoke`, `node run.mjs`): w5-shell 30, home 25, sims 40, simspre 42, tourney
  19 checks, all pass.
- `DEVICES_QUICK=1 node devices.mjs`: run once with a real restart note showing (the server binary was rebuilt under
  it): every failure was the note's contrast, fixed above; after: Chromium and WebKit pass (40 page states).
- The same 33 states in Playwright's WebKit (`ENGINE=webkit`, the desktop app's engine): all pass (shots not kept).
- `scripts/check-docs.sh`, `scripts/test-affected.sh`.
