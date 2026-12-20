# Dialogs close on a click outside; the last two grids that needed a scroll (2026-12-17)

The UI only (`crates/theta-server/web/app/`); no operation, golden or engine changed.

## 1. A click outside a dialog closes it (Kevin)

- `js/ui.js` listens once, for the whole page: a press and a release both outside a modal dialog's box (on its
  backdrop) do what Escape does, the dialog's own `cancel`. So it works for the shared `dialog()` and every bespoke
  `<dialog>` (Hand menu work dialogs and runs in handkit.js, the flop report, turn cards, the quiz, Open / Save, the
  range editor) without code in each. A dialog that keeps Escape out stays open (a Hand-menu run in progress).
- A press inside released outside (painting the range grid and letting go off the dialog), or a press outside
  released inside, does nothing.
- Changes (Kevin's answer, same day: ask only where real work would be lost): the range editor asks when its range
  differs from the one it opened with (`dirty()`); a form whose fields are the work (`dialog({ dirty: true })`:
  Settings, Save, New / Edit structure or saved range, Fill the table from a hand history, Set the strategy) asks once
  the user edited a field (input / change events; not search boxes, not the file browser's view toggles, marked
  `data-no-dirty`). Every other dialog is option-only (Quick analyze, exports, run options, the flop report, …) and
  closes at once. The question is a dialog of the app (Keep editing / Discard changes; Escape or a click outside the
  question keeps editing). Escape, Cancel and × behave as before. The full list is in `docs/GUI.md`.

## 2. Play review and Import's Nash grid

Both now come before the details in their side panels, so they show whole without a scroll at 1280x720 and up:
Play's review shows the decision list, the spot and your hand, theta's grid, then the action table; Import shows the
hand's header, the Nash grid, the verdict, then the players. `layout.mjs` now requires both grids in view.

Found on the way: a range grid exactly 300 px wide at 1x drew into a 300 x 150 canvas buffer (a new canvas is 300 x
150 and only the width was compared), so it showed squeezed and cut (Play's compact grid at 1280x720). Fixed in
rangeviewer.js and editor.js (both sides compared); `layout.mjs` now checks that every grid's buffer is square and of
its shown size.

## Checks

- `results/gui_merge_2026-12-16/smoke/pages/w6-dialogs.mjs` (jsdom, 19 checks): backdrop click closes; drag in→out and
  press out→in do not; a dialog that refuses Escape stays; a bespoke one closes; the untouched editor closes at once; a
  drag that paints and ends outside keeps it; the changed editor asks, Keep editing, a click outside the question,
  Discard; an edited Settings form asks, then closes.
- `layout.mjs` "dialogs" (headless Chrome, real mouse events at 1280x800): backdrop click closes the editor; a drag
  from the grid to outside paints and keeps it; then a click outside asks; Discard closes.
- `layout.mjs` full run: 50 view/size lines, all pass (`layout.txt`); Play review 300 px and Import Nash 267-307 px,
  both in view at every size.
- Full jsdom smoke on a fresh server: 30 pages, 29 pass at once; `w1-mc` "reset strategies" is flaky under load (it
  waits 60 s for a toast): with this branch 1 pass of 2 reruns, with main's own web files 2 passes of 3 and 1 fail,
  so not this change. The machine's load average was 50-140 (other agents) during these runs; under that load
  `exploit` also failed: its smoke clicked Sweep while the re-solve still ran (the older-solve line hides as the
  re-solve starts) and Sweep is ignored during a solve; the page now waits for the solve to end first (the app is
  unchanged).
- theta-server tests (49 pass), `scripts/check-docs.sh` pass. `scripts/slot.sh verify c` not run: the disk had 10 GB
  free (the guard is 25 GB) and it builds every workspace test binary.

Screenshots (800 px wide, 1280x720): `before_*` (round 1: the grid under the details) and `after_*` of Play review and
Import.
