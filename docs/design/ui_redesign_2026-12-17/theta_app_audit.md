# theta app: UI/UX audit (2026-12-17)

What a player sees today, page by page, measured in a real browser. It feeds the redesign; no code was changed.

## How it was run

- Server: the existing build `/Users/kkhuong/Code/.theta-target/fast-test/theta-website` (18:14 today, newer than the
  last web change at 17:31, so the embedded pages are current), `http --addr 127.0.0.1:8861`, a scratch `--root`
  (`root/` here) holding two hand-history fixtures. No rebuild. The server and Chrome were stopped at the end.
- Browser: headless Chrome 159 over the DevTools protocol (`harness/c.mjs`, a small client reused from
  `results/gtopen3_2026-12-17/shot.mjs` and `results/gui_merge_2026-12-16/smoke/layout.mjs`), viewport 1440x900 and
  1920x1080, light theme.
- Spots used: Quick MTT 8-handed 10bb each, 128 left of 1,000, 125 paid (3 from the money), BB ante 1bb blind first,
  MTT ICM, push/fold; the Final table preset (push/fold, ICM); the 1-3 No Limit cash preset (9-max, 100bb); the
  Postflop default spot (Kh7d2c, pot 6bb, 97bb behind, the default ranges, SRP sizes, chip EV, no ante setting on
  that page); a 13-flop report of that spot; My hands on `crates/theta-study/tests/data/review/random_7.txt` (40 hands)
  and `crates/theta-api/tests/data/my_hands.txt` (3 hands, 2 postflop spots); one Play hand at 40bb, no ante.
- **Load caveat:** other agents were building at the same time (load average 31-45 on 11 cores, 6-6.5 GB swap used,
  under 1 GB RAM free). Every solve time below is inflated by that and only tells you about the feedback, not
  theta's speed. For the same reason I did **not** run the 40bb BTN vs BB Ks7d2c postflop solve (the app estimated a
  2.6 GB tree with about 400 MB of RAM unused); the solved-node screenshots use the default 97bb Kh7d2c spot.
- Screenshot names: `page_state_size.png`, all in this folder. 75 PNGs.

## The three tasks: clicks to an answer

Counted on the shortest path that works today. "Fields" = things typed. GTO Wizard figures are [Reasoning] (how its
library flow goes), not measured here.

| Task | Path | Clicks | Fields | What else it takes | Wait | Screens |
|---|---|---|---|---|---|---|
| 1. BTN vs BB 40bb SRP on Ks7d2c: what does BB do vs b33? | **Packs** (shortest): Postflop · Packs… · Open on an "SRP BTN vs BB 40bb" row · type Ks7d2c · Solve · Check · Bet 2 (33%) | 6 | 1 | Knowing Packs… exists (a text button in the pane head); the pack's BB range has no pocket pairs (see flags) | tree ≈ 2.6 GB (not run); the 0.9 GB default spot took 228 s under load | `postflop_packs-dialog_1440x900.png`, `postflop_pack-opened-SRP-BTNvBB-40bb_1440x900.png`, `postflop_solved-OOP-vs-IP-b33_1440x900.png` |
| | **Type it**: Postflop · board · pot · stack · OOP Paste · IP Paste · Solve · Check · Bet 2 (33%) | 6 | 3 | Both ranges copied from outside theta; pot (6.1bb) and stack (37.7bb) worked out by hand, ante included; "OOP/IP", never BB/BTN | same | `postflop_builder-default_1440x900.png` |
| | **From preflop**: Preflop · Tournament · players 8 · 8 stacks · Full tree · Solve · BTN (Players table) · Raise · SB Fold · BB Call · Flop after Call → · board · Solve · Check · b33 | ~14 | ~10 | Two long solves (the 9-way full tree alone is 842 MB, Monte Carlo 10M samples) | minutes + minutes | `preflop_tournament-fulltree-form_1440x900.png`, `preflop_cash-BTN-open-BB-call-flop-handoff_1440x900.png` |
| | GTO Wizard [Reasoning] | ~4 | 0 | pick the 40bb solution, BTN vs BB, pick the flop, click check, click b33 | instant | |
| 2. Push/fold at 10bb, 8-max, ICM, 3 from the money | Preflop · Quick MTT (first visit lands on Tournament) · Players left = 128 (you add paid + 3 yourself; the banner then confirms "3 from the money") · Big blinds · 8 × stack = 10 · Solve → U8's jam range; any other seat +1 click (the seat name in the Players table, found only through its tooltip) or one Fold per seat | 4 (+1 a seat) | 9 | No "every stack = X"; the stack boxes show "1" while 10 is typed; EV only in $ or % | 3.8 s | `preflop_quickmtt-filled-10bb-3fromITM_1440x900.png`, `preflop_quickmtt-filled-10bb-3fromITM-scroll_1440x900.png`, `preflop_quickmtt-solved-10bb-3fromITM_1440x900.png`, `preflop_quickmtt-btn-decision-hover_1440x900.png` |
| 3. Review my last session's biggest mistakes | My hands · drop the file (or click + file picker, or paste) · [payouts typed as a list for ICM] · Review · click the top mistake · ← → through the replay | 4 | 0-1 | Only ≤15bb push/call decisions and ≤12 heads-up postflop spots (with assumed ranges) are graded; no session or tournament picker; rows are named by hand number | 4 s for 40 push/fold hands; 23 s with 2 postflop spots | `myhands_reviewed-mistakes_1440x900.png`, `myhands_replay-mistake_1440x900.png`, `myhands_replay-postflop-why_1920x1080.png` |

## Top 15 problems, ranked by how much they hurt a player

1. **No spot-first way in.** Postflop asks for OOP/IP ranges, pot and stack as raw numbers; there is no "BTN vs BB ·
   40bb · SRP" picker, so the most common study question needs ranges from outside theta plus ante arithmetic. The only
   ready-made BTN-vs-BB ranges hide behind "Packs…", cover 12 flops and need an overnight run.
   `postflop_builder-default_1440x900.png`, `postflop_packs-dialog_1440x900.png`
2. **The result on screen silently disagrees with the form.** Edit the spot (or switch Tournament → Cash, Push/fold →
   Full tree, or open a pack) and the old strategy stays up with no "out of date" mark; while a new solve runs the old
   one stays too. Seen: the Cash form beside the Final table grid; the Postflop form at Ks7d2c, 6.1/37.7bb, 786/677
   combos beside a Kh7d2c, 6/97bb, 239-combo strategy. A player can study the wrong spot without knowing.
   `preflop_cash-form_1440x900.png`, `postflop_stale-result-vs-form_1440x900.png`, `preflop_tournament-fulltree-form_1440x900.png`
3. **My hands misses most of an MTT pro's mistakes.** It grades only short-stack jams/calls (≤15bb) and up to 12
   heads-up postflop spots whose ranges are assumed, so opens, flats and 3-bets at 20-60bb (where the leaks are)
   never show. The mistakes table names hands by 12-digit id with no position, stack or stage, and at 1440 the
   Cost column is cut off as soon as a postflop row appears.
   `myhands_empty_1440x900.png`, `myhands_reviewed-mistakes_1440x900.png`, `myhands_replay-postflop-why_1440x900.png`
4. **No real feedback while solving.** The centre keeps "No solve yet / Build a spot" for the whole solve; progress is a
   60 px bar and "269.28% exploitable · 0 it" at the bottom of the left pane; the ETA stayed "~32 s" while 3 min 35 s
   went by (solve took 228 s); the flop report said "roughly 15 s" and took about 4 min; My hands shows
   "Iteration 10: exploitable for 18.751% of the pot". Load inflated the times, but the estimates never corrected.
   `postflop_solving-progress-10s_1440x900.png`, `postflop_solving-progress-3m35s-eta32s_1440x900.png`, `reports_flopreport-running_1440x900.png`
5. **Quick MTT's table can't show what you type.** The chip-stack boxes are 40 px wide: 50,000 shows as "5", and in
   big blinds 10 shows as "1" (at 1440 and 1920). Eight separate boxes, no "every stack = X", blinds stay in chips
   while stacks switch to bb. `preflop_quickmtt-form-table-chips-truncated_1440x900.png`,
   `preflop_quickmtt-filled-10bb-3fromITM-scroll_1440x900.png`, `preflop_quickmtt-btn-decision-hover_1920x1080.png`
6. **EV / EQ / EQR are not where GTO Wizard puts them, and not always right.** Postflop's node header has pot and
   to-call but no range EV/EQ/EQR (they sit in the right panel and below the fold). Preflop under ICM EVs are only
   $ or % (no bb), so "+28.89 $ vs fold" has no feel; the header says "EQ –". At a turn-card node the Study summary
   keeps the previous decision's EV 1.92 / 4.08 and EQR 74% / 133% while "Ranges here" on the same screen says EV 3.57
   / 2.43. At a call/fold node the summary prints "Most aggressive with top pair, top kicker 0%, … least with ace high
   0%, nothing 0%". `postflop_solved-root-OOP_1440x900.png`, `postflop_turn-card-picker_1440x900.png`,
   `postflop_solved-below-grid-study_1440x900.png`, `preflop_quickmtt-btn-decision-hover_1440x900.png`
7. **Engine words instead of poker words, raw errors on screen.** "exploitable", "Iterations", "game value", "Tree
   memory", "Home / Fast", "blueprint", "Engine enumerated, 300 iterations", "GPU memory: none (solves on the CPU)",
   the Players table's EXPLOIT column, Import's DIFF% / EQDIFF, and a raw API message with backticks when you pick
   "Lobby ladder": "missing field `text` (the payout table), or `entries` and `prize_pool` …".
   `preflop_quickmtt-lobby-ladder_1440x900.png`, `postflop_solved-lock-panel_1440x900.png`, `play_hand-finished_1440x900.png`, `import_empty_1440x900.png`
8. **Position names break the U9…BB rule in three places.** Tools' bubble-factor grids say "UTG … BU" (right under an ICM
   table that says LJ … BB); My hands' replay labels an 8-handed table "EP, EP, LJ …"; Postflop and the flop report
   only ever say OOP / IP. `tools_icm-default_1440x900.png`, `tools_bubble-default_1440x900.png`, `myhands_replay-mistake_1440x900.png`
9. **Thin ranges are unreadable by default.** Cell height = weight, so "BB facing b33 after checking" (35.6 combos,
   2.7% of hands) is a grid of slivers; "Normalized" looks the same; only "Full" reads. The switch is a text button
   that cycles Weight → Normalized → Full with no hint.
   `postflop_solved-OOP-vs-IP-b33_1440x900.png`, `postflop_solved-OOP-vs-b33-normalized_1440x900.png`, `postflop_solved-OOP-vs-b33-fullheight_1440x900.png`
10. **Forms put everything up front in one long scroll.** Tournament form 1,984 px in an 856 px pane, Cash 1,993 px,
    Postflop builder 1,658 px; nine "Player models" dropdowns sit above Solve on every preflop form; the first visit
    opens Tournament, not Quick MTT, with the Final table preset and a push/fold tree even for 22-31bb stacks; the
    centre's "Pick a preset on the left" text shows on Quick MTT, which has no presets.
    `preflop_tournament-form-default-firstvisit_1440x900.png`, `preflop_tournament-form-models-scroll_1440x900.png`, `preflop_quickmtt-form_1440x900.png`
11. **Lists typed as text where a control belongs, in three different styles.** Payouts as a one-line comma list that
    is cut off ("30818, 17098, 12113, 9485, 7847, 67…"); bubble-factor stacks as a comma list in chips with no seat
    names; the ICM tool's payout textarea; My hands' "Payouts (ICM), 1st first" free text; the lobby ladder as paste-only.
    `preflop_tournament-form-payouts-scroll_1440x900.png`, `tools_bubble-default_1440x900.png`, `tools_icm-default_1440x900.png`
12. **Tools don't update live and don't say they're stale.** ICM: LJ changed 12 → 20, the table still says 12.0 and
    $10.31 until Calculate. Equity has no board (preflop only). `tools_icm-after-edit-not-recalculated_1440x900.png`, `tools_equity-default_1440x900.png`
13. **The screen isn't used.** Grids stop at 640 px; at 1920 the centre column has ~600 px of empty space while the
    side panels stay at 300-320 px with 300 px mini-grids and clipped tables (Players' GAIN / EXPLOIT cut at both
    sizes); the legend and combo table fall below the fold at 1440; a 9-handed line wraps to two rows and pushes the
    grid down. `preflop_quickmtt-btn-decision-hover_1920x1080.png`, `postflop_solved-root-hover_1920x1080.png`, `preflop_cash-BTN-open-BB-call-flop-handoff_1440x900.png`
14. **Too many top-level pages, two pairs doing the same job.** Nine tabs (Preflop, Postflop, Ranges, Play, My hands,
    Models, Tools, Files, Import) with keys G/O/K/D that don't match their names (and D listed twice on Home). My hands
    and Import both take hand histories and grade jams, with different tables and words; Files overlaps Open….
    `home_default_1440x900.png`, `import_empty_1440x900.png`, `myhands_empty_1440x900.png`
15. **Locking and exploit tools are buried and their colours clash.** "Lock this decision" sits below the hand panel and
    two range grids in the right pane; the only blue button in view is Play-as-model's "Lock and solve". The Why view's
    denial purple is close to all-in purple and its value teal sits beside check green; range mini-grids are drawn in
    the check green. Leaving Postflop and coming back resets the line to the root.
    `postflop_solved-lock-panel_1440x900.png`, `postflop_why-view_1440x900.png`, `postflop_side-by-side_1440x900.png`

## Correctness and trust flags found on the way (not UI, but they bite through the UI)

- **The 40bb fast pack's BB calling range has no pocket pairs.** `crates/theta-study/data/packs/mtt-40bb.json`, item
  "SRP BTN vs BB 40bb", `oop_range`: 125 entries, zero pairs (the IP range has 22+). The pack's 3-bet range only has
  AA-TT, 99 94.5%, 66 25.5%, 55 52%, 44 20.5%, so 22, 33, 77, 88 are in neither line. For comparison, [GTOW] ChipEV
  40bb 8-max, 1bb BB ante, custom tree, BTN opens to 2.1bb (not the pack's 2.3bb library tree): BB calls 22 100% of the
  time and 55 20.9% of the time, 3-bets 77 and 88 to 8.4bb 100% of the time (`poker-coach/tools/range_query.js`,
  `reports/charts/gtow/full_8max_40bb_2026-12-07.json`). Different open size, but folding 22 100% of the time is not
  plausible: likely pairs dropped when the pack was built. Visible in `ranges_editor-dialog-from-postflop_1440x900.png`.
- **Cash preset defaults solve preflop with every flop checked down**, 150 iterations. The 9-max UTG range that comes
  out folds A8s-A2s and opens A7o/A5o (Tree view, `preflop_cash-treeview_1440x900.png`); the only warning is faint text
  "exact preflop solve; flops are checked down". A player will read it as theory.
- **Study summary EV/EQR at chance nodes** (problem 6) and the "0%" bullet at call/fold nodes.
- **Hand-history replay words**: "charlie raise 2.0 bb" for a flop bet, "You raise 7.5 bb" for a river bet; sizes in
  chips ("Bet 625 (50%)", "All-in 6850") next to stacks in bb; the hero's 7.5bb river bet is graded as "Played All-in
  6850" (mapped to the nearest tree action without saying so). WHY reads backwards: "Value +0.78 from Ace high,
  Nothing" (the villain hands that pay). `myhands_replay-postflop-why_1920x1080.png`
- "Ranges at this node: Nobody has acted yet: every player still holds every hand" at the BTN after five folds.
  `preflop_quickmtt-btn-decision-hover_1440x900.png`

## Page by page

### Home (`home_default_1440x900.png`, `home_default_1920x1080.png`)
- Goal: get to the thing I want to study now. Today: a text menu of 11 links plus two empty "Your last … spot will be
  here" cells. No "Quick MTT", "Push/fold", "Review hands" or "BTN vs BB" starting points; no recent solves with board
  or stacks; "Open a file" and "Files" both use D. Most of the 1920 screen is empty. Calm and readable, but it's a
  site map, not a launcher.

### Preflop
- Goal: a range for a seat in a tournament spot (jam, open, call a jam) or a cash spot.
- First visit opens **Tournament** with Final table preset and push/fold tree
  (`preflop_tournament-form-default-firstvisit_1440x900.png`); Quick MTT is one click away and is the better form.
- **Quick MTT** (`preflop_quickmtt-form_1440x900.png`): the big "40 players left / 125 places paid / 1,000 entries"
  banner is the best thing on the page, but players left and entries then appear again as inputs right below it. The
  standard ladder (12.5% paid, 1st 17,986, min cash 200) is generated, good. Table: broken narrow inputs (problem 5).
  Field average 25bb is a default you can't see the effect of. Lobby ladder shows a raw error until you paste
  (`preflop_quickmtt-lobby-ladder_1440x900.png`). Nine model dropdowns before Solve.
- **Tournament** (`preflop_tournament-form-payouts-scroll_1440x900.png`, `…-models-scroll`): payouts as one cut-off
  comma line; "Field avg stack (bb) — when more are left than seated"; Chip EV / ICM / FGS / Satellite as equal
  choices; Push/fold default regardless of depth; Full tree adds "Engine Monte Carlo, 10M samples" and "Betting tree
  quick sizes, postflop one size" collapsed rows (`preflop_tournament-fulltree-form_1440x900.png`). The memory line
  takes ~2 s to update (245 MB → 842 MB) after switching tree.
- **Cash** (`preflop_cash-form_1440x900.png`): stacks in $, "Give everyone this stack" exists here (not in Quick MTT),
  rake rules, bet steps, "Preflop exact / Full hand (Monte Carlo)", iterations 100/150/300/1000. Solved in 40 s under
  load; the ETA started at "~15 s" and drifted to ~22 s, never right.
- **Solved view** (`preflop_quickmtt-solved-10bb-3fromITM_1440x900.png`, `preflop_tournament-finaltable-solved_1440x900.png`,
  `preflop_cash-solved-9max-100bb_1440x900.png`): action buttons with % and EV, grid with EV per cell, hand panel with
  combos. Good bones. Problems: unit select "Prizes ($)" with no bb; "EQ –"; "Reached 100.0%"; Players table's columns
  clipped (EV, GAIN, EXPLOIT) and in $ with 2 decimals ("12,604.41"); jumping to a seat's decision is a link-styled seat
  name with the hint only in its tooltip; legend under the fold at 1440; "Flop after Check →" is a plain text link
  next to Quiz (`preflop_cash-BTN-open-BB-call-flop-handoff_1440x900.png`); a 9-handed line wraps to two rows.
- **Tree view** (`preflop_cash-treeview_1440x900.png`): HRC-style table with ranges as text. Fine for power use.

### Postflop
- Goal: "what does X do here on this board", then walk lines and test exploits.
- **Builder** (`postflop_builder-default_1440x900.png`, `postflop_builder-betsizes-scroll_1440x900.png`): board picker
  (52-card grid + text box with shorthand like K72r: good), pot and effective stack as bare numbers, ranges as mini-grids
  labelled OOP/IP with Edit/Paste/From preflop…, five size presets, one size list per street for both players, "Bets +
  raises a street", "Max bet", rake, Chip EV/ICM, "Study mode Home / Fast", "% of pot 0.5", "Max iterations 1000",
  "Threads 0". Tree memory shown live ("Tree ≈ 888 MB · 4.4 GB free"). No positions, depth or pot type.
- **Solving**: problem 4 (`postflop_solving-progress-*`).
- **Solved node** (`postflop_solved-root-OOP_1440x900.png`, `postflop_solved-root-hover-KQo_1440x900.png`): actions as
  buttons ("Bet 2 (33%) 85.1% · EV 3.44"), the Solved / Best response / Why switch and Quiz sit in the same row as
  the actions and look like actions; the board appears twice (line and header); hand panel is strong (class EV/EQ/EQR
  for both players, every combo with its mix and EV); the right panel's "Ranges here" mini-grids are 300 px with tiny
  labels.
- **Walking** (`postflop_solved-OOP-vs-IP-b33_1440x900.png`): Check → Bet 2 (33%) → BB's reply reads "Call 53.9% · Fold
  46.1%". The grid is slivers (problem 9). Breadcrumb with ▾ branches works.
- **Below the grid** (`postflop_solved-below-grid-study_1440x900.png`, `…study2`): legend, Study this node (Summary,
  Equity graph, Buckets, Hand categories, Blockers) and the combo table with EQ / EV / EQR, sortable, CSV. Excellent
  content, all below the fold.
- **Turn** (`postflop_turn-card-picker_1440x900.png`): 4x13 deck, ← → to compare, Turn cards… by kind. Good. Summary
  EV/EQR stale here (problem 6).
- **Locks** (`postflop_solved-lock-panel_1440x900.png`, `postflop_lock-set-frequencies-dialog_1440x900.png`): the Set
  frequencies dialog is clear (targets per action, Least EV loss / Scale / Least exploitable with a sentence each).
  Getting there means scrolling the right pane past the hand and two ranges.
- **Why / side by side** (`postflop_why-view_1440x900.png`, `postflop_side-by-side_1440x900.png`, `postflop_side-by-side_1920x1080.png`):
  Why's colours clash with the action scale; side by side shows three grids, two of them the same IP range; the Copy
  button overlaps the "IP range" heading at 1440.
- **Packs** (`postflop_packs-dialog_1440x900.png`, `postflop_pack-opened-SRP-BTNvBB-40bb_1440x900.png`): exactly the
  "library" a player wants (BTN vs BB 40bb SRP and 3BP, push/fold 10/15bb), presented as a long list in a dialog with
  "0 of 26 spots ready", "Run pack (overnight)". Open fills the form; nothing tells you the spot isn't solved yet.

### Flop report (`reports_flopreport-dialog_1440x900.png`, `reports_flopreport-running_1440x900.png`, `reports_flopreport-done_1440x900.png`)
- Lives in a modal over Postflop. Flop sets read like engine options ("44 flops standing for all 22100", "47 flops (a
  subset of the 1755)"). Estimate "roughly 15 s", real about 4 min. The result is the best study output in the app:
  per-flop table with OOP EQ, EQR both sides, stacked bars per action, and **In short** in the player's own language
  ("bets b33 54% of the time, bets b75 23% of the time"), flops as links. It deserves a page, not a dialog.

### My hands (`myhands_empty…`, `myhands_reviewing-progress…`, `myhands_reviewed-mistakes…`, `myhands_replay-mistake…`, `myhands_leaks…`, `myhands_replay-postflop-why…`)
- Drop zone + paste box + "CHECK AGAINST" (payouts free text, push/fold up to 15bb, postflop spots 12, two checkboxes
  and a paragraph explaining the method). Review is quick for jams (4 s / 40 hands).
- Mistakes worst first: hand id + timestamp, street, spot, cards, played, theta, cost. Missing position, stack, players
  left, tournament. Leaks groups by street/spot/line/hand/position: good idea, but with only two groups here.
- Replay: seat list with stacks, action list, graded decisions, WHY bars, "Solve in Preflop" / "Open in Postflop". The
  Nash range is a line of text, not a grid. Seat labels "EP, EP" (problem 8). Reviewing a second file leaves the first
  file's results up until the new ones arrive.

### Import (`import_empty_1440x900.png`, `…_1920x1080.png`)
- The same drop zone, folder button and paste box as My hands, plus tracker import, a tournaments table, DIFF% /
  EQDIFF columns and Quick analyze (the same push/fold check). A player won't know which of the two to use.

### Play (`play_new-game-form…`, `play_table-first-decision…`, `play_theta-thinking…`, `play_hand-finished…`, `play_review-river-decision…`)
- Clean setup; the Ante control overflows its box ("Custom" outside the border). Started instantly. Table is plain:
  theta's hidden cards and empty board slots are the same light-grey boxes; actions in three rows under the table with
  keyboard letters (good). Hand review lists each decision with best / in mix / mistake and EV loss, and the grid of
  "theta's strategy for you here (blueprint)" whose heading runs past the panel edge. "Next hand" is a full-width
  blue bar.

### Tools
- **ICM** (`tools_icm-default…`, `tools_icm-after-edit-not-recalculated…`): per-seat stack boxes (LJ … BB), payouts
  textarea "50, 30, 20", ICM table with bars, bubble-factor heat grid labelled UTG … BU, "Folding into a seat" (very
  useful). Not live.
- **Bubble factors** (`tools_bubble-default…`): stacks as one comma list in chips with "In action order, ending with the
  blinds", big blind, prizes list; grid labelled CO/BU/SB/BB; formula in plain text. A different input model from the
  ICM tab next to it.
- **Equity** (`tools_equity-default…`): two range text boxes + mini grids + Calculate; no board; Win orange vs Lose blue
  reuses the OOP/IP study colours; the by-hand grid is below the fold.

### Ranges (`ranges_editor-empty…`, `ranges_editor-top22-text…`, `ranges_editor-dialog-from-postflop…`)
- The strongest page: paint/erase with weights, rules, top-%, text in sync (HRC/Pio/GTOW), import from a GTOW tree or a
  solved node, saved ranges, compare. Two snags: "Top 22%" is HRC's all-in ranking ("33+, A2s+, A4o+, A3o:0.977, KTs+,
  KJo+, QJs": A3o before QTs/K9s), which is wrong for an open or calling range and only labelled "ranked by HRC's
  order"; cell labels become unreadable where a partial fill crosses the text (dialog screenshot).

### Models (`models_default_1440x900.png`)
- A dense table of preflop % by spot with "est" / "EQ" badges and a postflop tendencies row. Fine as an advanced tool;
  it does not need a top-level tab.

### Files, Settings, Help, shortcuts (`files_default…`, `settings_dialog…`, `help_page…`, `shortcuts_dialog…`)
- Files: clear. Settings mixes a study choice (Home / Fast, unclear names), machine settings (threads, "Working file
  every (min)"), display (tournament equity as $ / % only), an HRC FGS depth-rule table with blank header cells, and a
  tracker command line. Help topics are thorough; the shortcuts dialog is complete and well laid out.

## What to keep

- **One action colour scale and mixed cells drawn as mixes**, most aggressive left; EV per cell; grids that never
  scroll; light, calm, tabular numbers.
- **Keyboard first**: 1-9 to take actions, Backspace / Home on the line, ⌘↵ solve, Esc stop, ← → through cards, page
  letters, the ? dialog. Play's F / C / B keys.
- **The line as a breadcrumb with ▾ branches**, and clicking a seat to jump to its decision (make it visible).
- **Quick MTT's standing banner** (players left / places paid / entries / "3 from the money") and the generated
  standard ladder; MTT ICM over the whole field; push/fold answers in seconds.
- **The postflop hand panel** (class EV / EQ / EQR for both players, every combo's mix and EV) and the **combo table**
  with EQ / EV / EQR columns, sort and CSV.
- **Study tabs** (summary, equity graph, buckets, hand categories, blockers) and filtering the grid from them.
- **Flop report table and "In short"** (already in b33 / "X% of the time" language), the **turn card picker** and
  Turn cards by kind.
- **The Set frequencies lock dialog** (Least EV loss / Scale / Least exploitable with one-sentence explanations), lock
  chips with undo / redo, Best response and Why as ideas.
- **The range editor** as a whole (paint, weights, text sync in three formats, GTOW import, saved ranges, compare).
- **My hands' replay from the deal with WHY**, mistakes worst first, Leaks grouping; Play's per-decision review.
- **Honesty about memory** before a big tree (move it to one quiet line), and the restart / update notes.
- Tools' "Folding into a seat" table; the Packs idea (a ready library of the spots Kevin plays).

## Files

- Screenshots: this folder, `page_state_size.png`.
- Harness: `harness/c.mjs` (CDP client), `harness/helpers.js` and the small step scripts next to them.
- Scratch theta folder used by the server: `root/`.
