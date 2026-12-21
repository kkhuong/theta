# Sims Library mockups, 2026-12-20

Mockups only (no feature code) of a **Library** of ready-made solutions in Theta's Sims tab, after our decisions of
2026-12-20: the Sims home gets two entries, **Library** and **New sim** (today's Tournament spot / Postflop spot / Cash
game / Open a file), with the user's own sims under **Continue**; all formats (Cash, MTT ChipEV, MTT ICM by stage: near
bubble, bubble, ITM, final table; Bounty) for 8-max, 6-max and heads-up; browsing format → players → depth → spot, with
search and favourites; Theta's own solves plus a local Range Library and saved GTOW / Octopi packs as read-only
**reference** sources; every entry shows source, exploitability, ante structure, tree and version; an opened spot looks
like a solved sim with **Re-solve from here**; a small core ships with the app, the rest downloads on demand.

**All data is placeholder.** The 13x13 mixes are synthetic (a hand-strength formula in `lib.js`), counts, sizes,
accuracies, pack dates and names are made up. No GTOW, Octopi or Range Library numbers are used. In the product the
reference packs are read from the user's own folders (a configured path, "Reference folders…" / "Sources…"), never
bundled with Theta or committed to this public repo.

Static HTML on the app's own `app.css` (the redesign's Sims palette, `sm-*` Sims screen classes) plus `lib.css` /
`lib.js` (shared fake data and builders). Screenshots: `node shots.mjs` (Playwright on the installed Chrome, exact
viewports, with the device audit of `../gui_merge_2026-12-16/smoke/device_audit.js`). Open any `.html` in a browser;
narrow the window under 640 px for the phone layout.

## Shared by all options

- Source badge: **Theta** (navy) or **REF · GTOW pack / Octopi pack / Range Library** (dashed gold, tooltip
  "Reference · read-only · your … folder (not shipped with Theta)"). Exploitability "—" where a pack gives none.
- Download state: ● Included (ships with Theta) · ● Downloaded · ○ ↓ 36 MB (downloads on open, then cached) · a progress
  bar with % while downloading · ● Local (reference folder).
- Ante always spelled out: "BB ante 1bb · from stack", "0.125bb each · from stack", "No ante" (cash).
- Seats are the last n of U9 U8 U7 LJ HJ CO BTN SB BB (8-max U8…BB; heads-up SB vs BB). Preflop sizes in bb, postflop
  as bNN.
- The opened spot is the Sims screen (decision strip, grid with EV / Equity / EQR / Strategy, Hand panel with EV / EQ /
  EQR, Table, ICM). The current decision card gets **Re-solve from here** next to Lock and Tree; ‹ goes back to the
  Library. New in the strip: the seats that folded before the action are one card ("U8–CO · Fold ×5"), so an 8-max line
  fits at 1280 px; it would open into the separate seats on click.
- Light theme, grids never scroll (the Sims screen grid is sized like `fit.js`), no prose in panels (definitions in
  tooltips), title "theta", brand Theta Solver.

## The options

| | Home | Browser | Spot opened | Phone browser |
|---|---|---|---|---|
| **A · Tree + detail** | `png/a_home_1440x900.png` | `png/a_browser_1440x900.png` | `png/a_spot_1440x900.png` | `png/a_browser_390x844.png` |
| **B · Cards + filters** | `png/b_home_1440x900.png` | `png/b_browser_1440x900.png` | `png/b_spot_1440x900.png` | `png/b_browser_390x844.png` |
| **C · Search first** | `png/c_home_1440x900.png` | `png/c_browser_1440x900.png` | `png/c_spot_1440x900.png` | `png/c_browser_390x844.png` |

Every page is also shot at 1280x720 (`*_1280x720.png`) and the homes at 390x844 (`*_home_390x844.png`).

**A · Tree + detail** (`a_*.html`). Home: Library card (format chips with counts, search) beside New sim (the four
starts); Continue; Favourites and Tournaments on the right. Browser: three panes. Left, the tree in the chosen order
(Format › ICM stage › Players › Depth, counts on every node), Favourites, Downloaded, and the four sources as
checkboxes with "Reference folders…". Middle, the spots at that depth as a table (★, spot, source, Expl, ante, state;
All / Downloaded / Theta only). Right, the selected spot: Open / Re-solve… / Remove (the download), its 13x13 and
totals, every setting, and **Same spot, other sources** (GTOW / Octopi frequencies side by side). Spot: a one-line
**settings strip** under the decision strip (source · Expl · ante · tree · version · state · ★ · Re-solve from here).
Phone: the tree becomes a drill-down (‹ MTT ICM › Bubble › 8-max › 25bb, depth chips) and rows with a small grid.

**B · Cards + filters** (`b_*.html`). Home: the Library entry holds four format tiles (with their stages / tables);
New sim as four tiles; Favourites as cards with their range. Browser: three filter rows (Format + stage, Players +
Depth, Source + Favourites / Downloaded) over a grid of cards, each with its 13x13, the action totals, Expl / ante /
version, source and state. Spot: a **Library spot** panel at the top of the side column (all settings, a full-width
Re-solve from here, Compare sources, Similar spots). Phone: the active filters as chips (Filters · 4), one card per row.

**C · Search first** (`c_*.html`). Home: the Library entry is a large search field with recent searches and format
chips. Browser: the query is read into tokens (BTN vs BB · 25bb · MTT ICM · Bubble, each removable), facets with counts
on the left, results grouped **Matches / Other depths / Other stages** in a table that shows every setting as a column;
the selected row opens in place (13x13, totals, the difference of each reference pack, Open / Re-solve… / Compare
sources). Spot: source and accuracy in the spot card; its **Settings** opens the same sheet over the screen. Phone:
tokens in the search box, rows grouped by match.

## Recommendation

**A**, with C's search inside it. A is the only layout that is the requested browse order (format → players → depth
→ spot) on screen at once, shows the most spots per screen with every setting a click away, and its detail pane is the
natural home for "same spot, other sources" (Theta vs a GTOW / Octopi pack), which is where the reference sources earn
their place. Its tree turns into a clean drill-down on a phone. Take from C: the tree's search box reads a query into
tokens and, when it has no exact hit, lists the near spots (other depths, other stages) the way C's results do. For the
opened spot take A's settings strip: always visible, one line, no panel lost, and Re-solve from here sits in it and on
the current card. B looks best as a gallery but shows about 12 spots per screen and squeezes the settings; C is the
fastest when you know the spot, weakest for exploring.

Open points for the owner: grouping the folded seats into one strip card (new; today each seat has its card); the
exploitability unit for preflop entries (shown as % of the pot here); whether Re-solve from a reference spot starts from
the pack's ranges (reads them, never writes the pack).

## Device audit (`node shots.mjs`)

No sideways scroll, no cut or overlapping text at any size, except: the open Settings sheet of C covers the grid on
purpose (counted as overlap); the contrast flags are the app's own styles (the breadcrumb "›", the faded next-street
card of the Sims screen) and the gold ★ on a selected row (4.25:1, an icon); the one "small" control on phones is the
text input inside a 44 px search box.
