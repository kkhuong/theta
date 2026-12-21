# Sims Library, 2026-12-20: the build, the starter set, the plan for the full library

The owner chose layout **A** (tree + detail) with **C's token search** on 2026-12-20, plus three details: the folded seats
before the action are one strip card ("U8–CO · Fold ×5"), preflop entries show exploitability as % of the pot, and
Re-solve from a reference pack starts from that pack's ranges. Mockups: `../sims_library_mockups_2026-12-20/`.

## What was built

- **Index and API** (branch `theta-library-index`): `theta_library::sims` (entries, the ante spelled out, Theta's
  library folder `index.json` `theta-library/1` and `favourites.json`, read-only reference packs read in place: Range
  Library packs and kk/1 GTOW / Octopi trees, the token search with near spots, the tree's counts). Operations
  `library_spots`, `library_spot` and `library_mark` (docs/USAGE.md "Sims Library", docs/operations.md).
- **UI** (branch `theta-library-ui`): the Sims home (Library | New sim, Continue, Favourites, Tournaments), the
  Library page `#/library` (tree, spots, detail; phone drill-down), a reference spot as a Sims screen with the
  settings strip and Re-solve from here, the grouped folded-seat card, Reference folders… (desktop: a folder panel,
  granted to the server and kept). docs/GUI.md "Library".
- **Starter set** (this folder, `library/`): Theta's own solves, below.

No GTO Wizard, Octopi or Range Library data is in this folder, the tests or the screenshots: `shots.mjs` makes
synthetic packs in the same formats (a hand-strength formula), and the reference sources are read from the user's
own folders only.

## Starter set (Theta's own solves)

`starter.mjs` solves, at low priority (`nice -n 20`, 6 threads), and writes `library/index.json` plus the setup
of each solve (`library/chipev_8max_25bb.json`, `chipev_8max_40bb.json`; Open solves it again from that setup, at
once from the solve cache when the same build solved it before). `library/runs.json` keeps the arguments, the time
and the exploitability of every run.

| Setting | Value |
|---|---|
| Format | MTT ChipEV, 8-max (U8 U7 LJ HJ CO BTN SB BB) |
| Depths | 25bb and 40bb, every stack equal |
| Blinds, ante | SB 0.5bb, BB 1bb, **BB ante 1bb, from the stack** (the BB posts it out of its stack: it starts the hand with 24bb behind at 25bb) |
| Tree | simple: open to 2bb; 3-bet to 6bb (40bb: 6.5bb); 4-bet and 5-bet all-in; flats against limps / opens / 3-bets / 4-bets / 5-bets 0, 1, 1, 1, 0 (closing flats allowed) |
| Postflop | none: a hand that is not all-in is checked down (the enumerated engine's preflop model, HRC's basic calculation) |
| Engine | enumerated (exact all-in equities, at most three players per pot), 1,000 iterations, 6 threads |
| Exploitability | the largest player's exploitability in bb ÷ the starting pot (0.5 + 1 + 1 = 2.5bb) × 100, "% pot" |

Spots listed from each solve: every seat's first-in decision (U8 … SB open), SB vs BTN open, BB vs BTN open, BTN vs
BB 3-bet.

| Spot | 25bb | 40bb |
|---|---|---|
| U8 open (first in) | R2 28.5% · F 71.5% | R2 28.8% · F 71.2% |
| U7 / LJ / HJ open | 32.1 / 35.2 / 41.5% | 31.0 / 35.7 / 41.8% |
| CO / BTN open | 47.1 / 56.4% | 47.8 / 57.4% |
| SB open (first in) | R2 86.1% | R2 91.3% |
| SB vs BTN 2bb | 3-bet 0.1% · call 81.6% · fold 18.4% | 3-bet 1.7% · call 80.8% · fold 17.6% |
| BB vs BTN 2bb | 3-bet 13.0% · call 87.0% · fold 0% | 3-bet 13.5% · call 86.5% · fold 0% |
| BTN vs BB 3-bet | all-in 6.6% · call 63.3% · fold 30.1% | all-in 6.2% · call 48.9% · fold 44.9% |
| Exploitability | **0.079% pot** | **0.098% pot** |
| Time (6 threads, nice 20) | 249 s (first run, shared machine) | 318 s first run; 177 s re-run |

Read with the model in mind: postflop is checked down, so every hand realizes all its equity. That is why the BB
never folds to a 2bb open here and the SB flats so much; a solver that plays postflop (GTO Wizard) has the BB folding
about a quarter of its hands. The starter set proves the pipeline (solve → index → Library → Open / Re-solve), not
a study answer; the full library's preflop entries need the postflop-aware model for depths above about 20bb (plan,
below).

Theta's version on the entries is the commit that solved them.

## Screenshots (real app, synthetic reference packs, the starter set as Theta's library)

`nice -n 20 node shots.mjs <theta-website>` starts the server on a temporary theta folder and shoots every screen at
1440x900, 1280x720 and 390x844 (touch, 2x) with the device audit of `../gui_merge_2026-12-16/smoke/device_audit.js`.

| Screen | 1440x900 | 1280x720 | 390x844 |
|---|---|---|---|
| Sims home | `png/home_1440x900.png` | `png/home_1280x720.png` | `png/home_390x844.png` |
| Library browser (MTT ChipEV › 8-max › 25bb, BTN vs BB) | `png/browser_1440x900.png` | `png/browser_1280x720.png` | `png/browser_390x844.png` |
| Search "BTN vs BB 35bb" (no exact hit: near spots) | `png/search_1440x900.png` | `png/search_1280x720.png` | |
| Reference spot opened (settings strip, U8–CO folds card) | `png/spot_1440x900.png` | `png/spot_1280x720.png` | `png/spot_390x844.png` |

Device audit of the last run: every screen at every size: sideways overflow 0, controls under 44px on touch 0,
text over text 0, cut text 0, contrast 0, page errors 0.

## Plan for the full library

Scope, in the chosen tree order (Format › stage › players › depth). One solve gives many spots: every seat's first-in
decision, the blinds against each open, the opener against each 3-bet (about 30 indexed spots per 8-max solve; the
starter set indexes 10).

| Part | Solves | Spots (≈) | Engine and model | Mac time (6 threads, nice) |
|---|---|---|---|---|
| MTT ChipEV: 8-max, 6-max, heads-up × 10 12 15 17 20 25 30 35 40 50 60 80 100bb | 39 | 900 | enumerated, checked down, at 10–20bb (15 solves); Monte Carlo with postflop betting above (24 solves) | 15 × 5 min + 24 × ~1 h ≈ 25 h |
| MTT ICM: near bubble, bubble, ITM, final table (9 to 3 left) × 8-max / 6-max × 8 depths, one stack and payout model per stage | ~100 | 2,500 | enumerated, ICM at the end nodes (≈2× ChipEV) | ~100 × 10 min ≈ 17 h |
| Bounty (PKO): 3 bounty-to-stack ratios × 8-max × 6 depths | 18 | 450 | enumerated, bounty equity (≈2×) | ≈ 3 h |
| Cash: 6-max 100bb / 200bb × 3 rake structures | 6–12 | 150 | Monte Carlo with postflop betting (a checked-down cash preflop is not fit for 100bb) | 1–2 h each ≈ 12–24 h |
| Postflop (later): SRP and 3-bet pot flops of the main spots, 0.05% pot target, flop cap 2,000 iterations | on demand | per flop | postflop engine | minutes per flop, solved when asked |

Compute: the checked-down parts (ChipEV to 20bb, ICM, Bounty) come to about **21 Mac-hours**; the deeper ChipEV
spots with postflop betting add about 24 h, Cash 12–24 h: about **60 Mac-hours** in all, a week of nights at low
priority (6 threads), or about half that with all 11 cores when the Mac is free. (ICM above 20bb wants the postflop
model too; that doubles the ICM line.) The starter times above were
measured while other jobs ran, so they err high; 300 iterations (the app's default) take about a third of the
1,000-iteration time and give roughly 0.2–0.3% pot. A cloud run is not needed: the Mac does it for free overnight.
(If it were wanted: one solve per 6 vCPUs on a 64-vCPU instance at ≈$2.3/h does the checked-down parts in ≈2.5 h (≈$6) and the rest in ≈8 h (≈$18),
auto-terminated; the Mac is free, so it comes first.)

Hosting and on-demand download:

1. **The index ships with the app.** An entry with its 13x13 is 3–5 KB of JSON; 4,000 spots ≈ 15 MB, ≈ 3 MB
   gzipped. Browsing, search, charts and favourites work offline ("Included").
2. **The solved hands download when opened.** An 8-max enumerated solve (1,408 decisions × ~3 actions × 169 f32)
   ≈ 2.8 MB raw, ≈ 1 MB compressed; ~160 preflop solves ≈ 160 MB in all. Host them as release assets of the public
   kkhuong/theta repo (or a separate `theta-library` repo): free and versioned. The index lists each file's URL,
   size and SHA-256. Opening one downloads it into the library folder ("↓ 1 MB" → progress → "Downloaded"), checks
   the hash and opens it; Remove deletes the download and leaves the entry listed.
3. **Still to build for that:** a save and load for enumerated hands, so Open is instant (today Open solves again
   from the setup: about 1–2 min at 300 iterations); a `library_download` operation (URL, hash, progress); a
   catalog script (this folder's `starter.mjs` grown to the table above) that solves, writes the index and the
   files, and a release step that uploads them.
4. **Reference packs are never hosted, bundled or committed.** Range Library packs and saved GTOW / Octopi trees stay
   in the user's own folders and are read in place.

Order: ChipEV first (the starter set's settings across all depths and 6-max / HU), then ICM by stage, then Bounty,
then Cash. Every run is saved under `results/` with its exact settings and ante.
