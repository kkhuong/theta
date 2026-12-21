# GTO Wizard on a phone: where it is weak, and how theta should beat it

Read-only study, 2026-12-17. Signed in to app.gtowizard.com (Kevin's account). We looked at patterns only and copied nothing.
Screenshots are in this folder. File names start with a step number; the ones without `_430` are 390 px wide.

## Method (read first)

- Chrome would not open a 390 px window. `resize_window` reported 500x844 (Chrome's minimum width is 500) and the
  window actually stayed 1700x959. To get the real phone widths, the app was loaded in a **same-origin iframe of
  exactly 390x844, then 430x932**, on a blank `app.gtowizard.com/robots.txt` page. CSS media queries see the true
  390/430 width, so this is GTOW's real responsive layout.
- Limits of that harness: the user agent is desktop Chrome with a mouse. Hover popups fire on tap, touch-only code
  paths aren't exercised, and there's no iOS Safari toolbar or safe area. A UA-sniffed "get the app" prompt can't be
  ruled out, though none appeared.
- Measurements came from the DOM (`getBoundingClientRect` / computed `font-size`), not from eyeballing pixels.
- The Trainer was opened but not played, because a played hand would be saved to his stats. No solve was run.
  "AI Solve" and "Create Solution" were never pressed, and nothing was saved.
- UI state that changed: the grid-view mode got cycled. It has been put back to **Strategy**, which was checked on
  the desktop layout. Some state may not be exactly as it was:
  - the phone layout's lower-panel tab was "Compare EV" and is now "Summary";
  - the flop-report view was switched from chart to list in the phone layout;
  - the loaded Study spot is back on his custom 6-handed ICM spot.

## Does app.gtowizard.com have a phone layout?

Yes, it's a real responsive layout, not a shrunk desktop page. Below roughly 500 px wide:
- there is a bottom tab bar;
- the hamburger opens a full-screen grid of tiles;
- the line (spot strip) becomes a full-screen list of seat cards;
- the board picker is a bottom sheet;
- the 13x13 grid sits on top with a tabbed panel under it.

No screen asked to use an app instead. The menu has an **Install App** tile. It is a PWA: the manifest says
"GTO Wizard", `display: standalone`, 7 icons, and a service worker is active.

**There is no native GTOW solver app.** GTOW's only App Store app is **PokerArena: Play & Learn Poker**
(https://apps.apple.com/us/app/-/id6742486598). It is a heads-up play app with an analyzer "powered by GTO Wizard",
for iPhone/iPad only, rated 4.8 from 230 ratings when we fetched it. Its reviews are about the game, not the study UI:
- a bug where a timeout auto-folds the out-of-position player (the developer replied it's being fixed);
- requests for formats other than heads-up;
- one unverified "rigged" complaint.

No Google Play listing for GTOW or PokerArena turned up, and no public reviews of GTOW's mobile study UI were found.
Nobody else has written down the phone pain points below.

## Measured numbers (390 px unless noted)

| Thing | Measured | Note |
|---|---|---|
| Root font | 12.5 px (GTOW scales `rem` down) | 213 of 225 text nodes on Study are 11 px; 12 px at 430 |
| Strategy grid cell | 29x31 px (390), 32x35 (430); labels 10.7 px | fills the width, roughly square |
| **Ranges tab grids** | **two grids side by side, cells 14.6x10.8 px, labels 6 px** (6.45 px at 430) | unreadable without pinch-zoom |
| Spot strip (line) | 258 of 828 px visible (31%); 253 of 996 after an 8-max line | the current node can sit about 1,100 px off-screen |
| "Take action" button | 81x24 | |
| Seat card in the line | 25–29 px tall | |
| Top tabs / lower-panel tabs | 26 px tall | the lower panel has **8 tabs**, about 50% visible (384 of 716–810 px) |
| Bottom nav bar | **31 px tall** | its icons change per section: 5 / 4 / 3 / 7 / 6 |
| Line-builder action rows | about 23 px tall, full width | the next seat's card appears right under your finger |
| Board-picker card | about 25x40 px | |
| Practiced-hands table | 378 of 1,256 px visible (30%) | the hand, position and EV-loss columns are off-screen |
| Trainer start bar (43 px) | covered by a 41 px "Read guide" snackbar | the main button is hidden |

## Taps for common tasks (measured in the 390 harness)

| Task | Taps | What breaks |
|---|---|---|
| Open a library spot (MTT 8-max ChipEV 40bb) | 5: spot label → Solutions library → MTT → stack row → X | a 162-row, 9-column stack table in 11 px text. The sheet doesn't close on pick, and changing a picker tab already swaps the spot behind it |
| Line to BTN-vs-BB single-raised-pot (SRP) flop c-bet node (8-max) | **14**: Take action, 5 folds, BTN open, SB fold, BB call, 3 flop cards, BB check, collapse | the card list scrolls by different amounts after each pick; **3 of my 5 "fold" taps missed**. The grid is hidden the whole time |
| Turn report from that flop node | 6 taps + 1–2 swipes | after a strip reset, "Take action" was off-screen to the right |
| One hand's EV/EQ/EQR | 2 taps + 1 swipe | the cell tap shows a hover popup over about 36 cells with frequency only, no EV. Then the Summary tab in the 8-tab strip, then a sideways swipe for EQR (fits at 430) |
| Both players' ranges | 1 tap | 6 px labels |
| Start the Trainer | 4: menu → Trainer → dismiss toast → Start | the Start button sits under the toast |
| Check payouts and ICM setup | 2: ⋮ → Show info | good |
| Bubble factors | 2: ⋮ → Bubble factor | good |
| Review a practiced hand | 5: menu → Sessions → row → Show hands → row | the hand list shows only Date / Result / Format |

## The 10 biggest phone pain points

1. **Building a line costs about 14 taps and the targets move.** "Take action" opens a full-screen list of seat
   cards. Each action row is about 23 px tall and the list scrolls a different amount after every pick, so taps land
   on the wrong card (3 of 5 folds missed). The next seat's options appear right under the finger, so a double tap
   chooses the next seat's action. The strategy grid is hidden while you pick.
   `11a_line_builder_fullscreen_cards_390.png`, `11c_line_builder_after_flop_390.png`, `20_line_builder_turn_placeholder_390.png`
2. **The breadcrumb is a sideways strip with only 31% visible, and the current node scrolls out of view.** After the
   strip reset, "Take action" was about 1,100 px to the right of the screen and you have to swipe to find it. Seat
   cards are 25–29 px tall. `19_breadcrumb_strip_scrolled_to_start_current_node_offscreen_390.png`, `12_postflop_btn_cbet_grid_K72r_390.png`
3. **The Ranges tab is unusable: two 13x13 grids side by side with 6 px labels.** Cells are 14.6x10.8 px, and the
   other half of the screen is empty. It's the same at 430 (6.45 px).
   `14_postflop_ranges_tab_6px_390.png`, `27c_430_ranges_tab_6px_and_combo_table.png`
4. **Hand detail is a hover popup, not a sheet.** Tapping a cell opens a magnified cell that covers about 6x6
   neighbours and shows frequency only, no EV. It stays after the finger moves (sticky hover). EV/EQ/EQR per combo is
   in a separate "Summary" table, and at 390 the EQR column is cut off (`virtual-list` 384 of 438 px).
   `05_preflop_cell_tap_popup_390.png`, `06_preflop_combo_table_390.png`, `13_postflop_strategy_plus_ev_grid_390.png`
5. **There are too many tabs, and they are small and scroll sideways.** There are 4 top tabs plus 8 lower-panel tabs
   (Hands, Summary, Filters, Actions, Actions chart, Range compare, Blockers, Compare EV), 26 px tall, about half
   visible. The strip auto-scrolls when tapped, so the tab under the finger moves. Tapping the "Strategy" label
   silently cycles through hidden modes (Strategy → Strategy + EV → EV → …), and the menu of 6 modes never shows on
   the phone. `03_preflop_actions_chart_tab_390.png`, `04_preflop_actions_tiles_390.png`, `13_postflop_strategy_plus_ev_grid_390.png`
6. **Wide tables are clipped and need sideways scrolling.**
   - Practiced hands: only 30% of the table is visible. Date / Result / Format show; hand, position and EV loss are
     off-screen, so every row reads "10/6/2026 ✓✓ MTT".
   - The session detail card is clipped on the right ("Correc", "Inaccu", "Blunde").
   - The Breakdown table truncates class names ("No made h…", "BDFD 2 ca…") and hides its Summary column.
   - Screenshots: `23a_practiced_sessions_table_cut_390.png`, `23b_session_detail_clipped_right_390.png`,
     `23c_practiced_hands_table_30pct_visible_390.png`, `15_postflop_breakdown_hand_classes_390.png`
7. **Picking a spot is a desktop filter form in a sheet.** You get chip rows (many locked), then a 162-row stack
   table with 9 columns of 11 px numbers and no highlight on the current depth. The sheet doesn't close after a pick
   (an extra X tap), and switching picker tabs already reloads the spot behind it. The custom-solution list has a
   checkbox, a star and an info icon about 16 px apart on every 32 px row, so mis-taps are likely.
   `10a_picker_custom_solutions_list_390.png`, `10b_picker_library_cash_filters_390.png`, `10c_picker_library_mtt_stack_table_390.png`
8. **Main buttons get covered, or move under your finger.**
   - Trainer: the "Read guide" snackbar sits exactly over the SETTINGS / START TRAINING bar, and the oval table
     takes about 60% of the screen.
   - Solution builder: **NEW SOLUTION and Create Solution share the same bottom-right spot**, so a double tap queues
     a solve.
   - Screenshots: `22a_trainer_setup_table_dominates_390.png`, `22b_trainer_setup_start_button_under_toast_390.png`,
     `26a_icm_builder_tournament_details_create_button_under_finger_390.png`
9. **Labels are ambiguous at phone size.** The same tile shows "Bet 19%", "(1.1)" and "56.1%", mixing a size in %
   of pot, bb, and a frequency. Raises read "Raise 15% (2.3)" or "Allin 466%".
   - Preflop raises are "Raise 2" (meaning raise-to).
   - The ante shows as "0.17 Per player" for a 1bb BB ante.
   - Stacks are before posting in the builder (SB 23.6) but behind in Study (SB 22.93).
   - The aggregate flop report lists Bet 72% / Bet 19% / Check while the node sheet lists Bet 19% / Check.
   - Turn-report tiles show one unnamed percentage each.
   - Screenshots: `16a_flop_aggregate_report_chart_390.png`, `17_node_actions_bottom_sheet_390.png`,
     `21_turn_runout_report_390.png`, `26c_icm_builder_hand_details_stacks_390.png`, `08_icm_payout_info_sheet_390.png`
10. **Navigation changes with the section, and the bars are small.**
    - The bottom bar is 31 px tall, icons only, with 5 / 4 / 3 / 7 icons in Home / Study / Trainer / Sessions. The
      Analyzer has its own 6 labelled tabs, so the app looks like two different products.
    - Reports open half-hidden: the fixed Actions panel takes about 45% of the screen, leaving 5 flop rows (list) or
      about 18 bars (chart, out of 1,755 flops, with a 10 px scrubber).
    - Screenshots: `09a_hamburger_menu_top_390.png`, `16b_flop_aggregate_report_list_390.png`,
      `25a_analyzer_hands_list_mobile_native_390.png`

Also noticed:
- Root text is 11 px (12.5 px root).
- Nested scroll areas: the class table scrolls inside a panel that scrolls inside the page.
- Payouts are typed one row at a time (no ladder paste), and the stack table doesn't open at the current depth.
- At 430 the stack row and the combo table fit, but the strip, the tabs and the Ranges labels are just as bad.

## What GTOW does well on phones (worth matching)

- **Analyzer section** (Hands / Uploads / hand view) is built for phones:
  - card rows show hand, position, street, board and won/lost;
  - a labelled bottom bar;
  - a hand view with a "Hand evaluation" summary, EV loss, street steps and big prev/next buttons.

  `25a_…`, `25b_analyzer_hand_view_390.png`, `25c_analyzer_uploads_390.png`
- **Practiced-hand review card**: a street-by-street history in a vertical list, with EV loss next to the mistake
  (`24_practiced_hand_review_card_390.png`).
- **Show info sheet**: setup, stage, payout ladder and advanced options, readable at full width, in 2 taps
  (`08_icm_payout_info_sheet_390.png`).
- **Bubble factor matrix**: a 6x6 heatmap showing risk premium and bubble factor for each pair. It fits at 430
  (`28_430_icm_bubble_factor_matrix.png`). It doesn't say which axis is hero.
- **Actions tiles and Actions sheet**: big frequency numbers plus combos (`04_…`, `17_…`).
- **Board picker sheet**: 4x13 four-colour cards, moves on after 3 cards, shuffle button, and shortcuts to the flop
  and turn reports (`11b_flop_card_picker_sheet_390.png`).
- **Hamburger menu**: large tiles of about 85 px grouped Play / Study / Practice / Analyze / Account
  (`09a`, `09b`).
- **State in the URL** (spot, line, board) and the last spot reopens. The PWA can be installed. Pinch-zoom is
  allowed (maximum-scale 3).
- **Turn report as a card grid with a preview**, and the flop report list has search (`21_…`, `16b_…`).

## 10 ways theta's phone layout should beat it

Theta's mobile rules already say: 390 first, tap targets of 44 px or more, a square full-width grid, hand detail in
a sheet, the main action at the bottom, no sideways page scroll, numeric keypads. These ten add concrete targets.

1. **Fixed action bar at the bottom.** The node's actions are 48–56 px buttons in the thumb zone. Each button shows
   the size (preflop "to 2.2bb", postflop b33), how often it's taken ("bets b33 56% of the time") and its EV. Tapping
   one moves down the line in place: the grid stays visible and nothing shifts. Target: the SRP flop c-bet node in
   about 6 taps instead of 14, using "fold to BTN" and "BB call" presets. A long-press undoes.
2. **A vertical, collapsible line that always shows where you are.** The current node is pinned at the top: a
   one-line summary like "BTN open 2.1 · BB call · K♠7♦2♣ · BB x" that you tap to expand, with each step tappable
   to jump back. Never a sideways strip.
3. **One range grid at a time, full width with square cells** (about 28–30 px at 390, labels of 11 px or more). A
   segmented control switches OOP / IP / Compare. Compare shows split cells or a diff colour, never two tiny grids.
4. **Hand detail in a bottom sheet.** Tapping a cell opens a sheet with:
   - the mix;
   - EV / EQ / EQR;
   - the combos by suit;
   - the "Why" section.

   The tapped cell stays visible above the sheet. No hover popups.
5. **Tables become cards on phones.** Combo lists, hand classes, sessions and practiced hands show the 3–4 key
   fields (hand, mix, EV, EQR or EV loss) with a tap to expand. Nothing scrolls sideways.
6. **Four tabs at most, each 44 px or taller:** Strategy / Ranges / Classes / Reports. Everything else goes into the
   hand sheet or an options sheet. View modes are a visible segmented control, not hidden cycling.
7. **Plain poker labels:**
   - bNN for postflop sizes, "to Xbb" preflop;
   - "X% of the time" for frequencies, never next to a size;
   - "BB ante 1bb";
   - the stack always marked as before posting or behind;
   - every report tile says which action its number is.
8. **Reports sized for a phone.** The turn and river report is a 13-rank by 4-suit heat grid with a stacked action
   bar per card (13x28 px fits 390), next to the strategy view (theta's "hotness beside the chart" rule). The flop
   report is a searchable list whose rows show the numbers. The summary panel collapses so the list gets most of
   the screen.
9. **Trainer built for one thumb.** A compact seat strip instead of an oval table, answer buttons of 56 px or more at
   the bottom, nothing ever covering the main button, and a review list showing hand, position and EV loss as card
   rows. GTOW's hand-review card is the model.
10. **ICM setup and safe buttons.**
    - Numeric keypads (`inputmode="decimal"`).
    - Paste a payout ladder ("8-9 $130.79" ranges), presets, stacks in chips with bb worked out from the blind level.
    - Editing one field never wipes another (the GTOW bug).
    - "New" and "Solve" never share a screen position, and Solve shows the run count / credits before it starts.
    - One fixed bottom nav with labels, 56 px tall plus the safe area, the same in every section.

## Sources

- PokerArena App Store listing (GTO Wizard developer; heads-up game, analyzer "powered by GTO Wizard"): https://apps.apple.com/us/app/-/id6742486598
- Searches for a GTOW solver app on App Store / Google Play or published mobile-UX reviews found none (2026-12-17).
