# GTO Wizard UI patterns, as a reference for theta

Studied 2026-12-17 in Kevin's logged-in GTOW (Chrome, read-only browsing, own tab group, closed at the end).
Screenshots: `NN_*.png` in this folder. GTOW is dark themed; theta is **light only** and its **range grid must never scroll** (1280×720 and up), so every "theta" note below means "the pattern, in theta's own light design", not GTOW's look.

Spots used:
- `theta icm b_ft_6`: ICM preflop, CoinPoker PGT Mini Final Cut, 6 left, 54bb avg (today's fixture solve).
- Kevin's existing paid flop report: BB vs BTN SRP, 22.88bb, ChipEV, all 1,755 flops. I drilled into A♥J♦8♥, then the J♥ turn and the J♥ river reports.
- GTOW library: MTT ICM, 8-max, near bubble, avg 40bb, unequal stacks.

---

## 1. ICM / tournament setup (Custom Solutions builder)

**1.1 Wizard with a left rail of live summaries.** The builder is a full-screen modal. The left rail has a Cash / Tournaments switch and three steps: Tournament Details, Hand Details and Bet Sizes. Under each step a one-line summary of its current values updates as you edit (e.g. "₮1,050 Sunday Grand · ICM · STD", "Preflop · 7-max"). A bar fixed at the bottom holds:
- Show/Hide betting tree;
- Load (a preset name chip; a save icon appears as soon as the preset is modified, plus ✕ and ▾);
- **Create Solution**, with a ⚡ fast-engine button.

"Edit solution" (the pencil on a solution) reopens the builder pre-filled from that solve, with a "Pre-fill" badge. "Switch to old version" stays as an escape hatch. *Why it works:* you always see the whole spot in three lines, and re-running a variant means one click. *Theta:* make the preflop/ICM form a stepper with the same live one-line summaries, and offer "Edit this solve" from any result. Screens: `13_builder_tournament_details_payout_table`, `19_builder_library_preset_loaded`, `20_…`, `25_…`.

**1.2 Payout table editor.** Inputs: Entrants, Places Paid, Format (STD/PKO), KO Payout %, Preset name. Below them a Place | Prize | % table:
- the % column is computed and greyed (read-only);
- places with the same prize collapse into one row ("8 – 9", "10 – 11");
- actions: Add Place, Clear, Save preset.

Model is a ChipEV / ICM pill at the top right. *Why:* amounts are what you type from a lobby, and the % column is the sanity check. *Theta:* theta currently shows one summary line ("Standard ladder, 12.5 % paid: N paid, $X · 1st · min cash"). Keep that line, and add the grouped Place/Prize/% table under it, editable when the ladder is "Lobby ladder". `13_…`, `19_…`.

**1.3 Prize designer ("Configure Prizes").** A dialog with:
- a bar chart of prize by place;
- a vertical **Steepness** slider (Top-heavy ↔ Flat; a tick marks the default);
- Entries, Places Paid and Buy-in fields;
- the Place/Prize/% table on the right.

Everything redraws **live while dragging or typing**. At 108 paid, equal-prize places collapse into widening bands: 10–11, 12–14, 15–19, 20–26, 27–36, 37–51, 52–74, 75–108. Apply / Cancel.
- *Why it works:* you see the shape of the ladder, and one slider replaces 100 typed numbers.
- *What doesn't:* no guardrails. At top-heavy the min-cash fell to $0.53 on a $5.49 buy-in. The y-axis rescales on every drag, so two shapes can't be compared. There is no overlay of a real ladder.
- *Theta:* chart + steepness + grouped table, all recomputed on each input. Theta's 250 ms debounced `payout_ladder` call already fits this. Add guardrails (min-cash ≥ buy-in, 1st ≤ a set share of the pool) and a ghost overlay of the real/lobby ladder.

Screens: `14_prizes_dialog_default`, `15_prizes_dialog_steepness_flat_live`, `16_prizes_dialog_108_paid_grouped_places`, `17_prizes_dialog_topheavy_geometric_buckets`.

**1.4 Real-tournament payout library.** The left list holds sites: All, My Presets, GTO Wizard, GG, PokerStars, CoinPoker, WPN, Winamax, iPoker, 888, PartyPoker, WPT Global, Chico, Ignition, Unibet, Events. The middle is a sortable table (Buy-in, Name, Format, Players), with "Search by name or tournament ID" and a Filter. Clicking a row fills Entrants, Places Paid, the ladder and the preset name. It also changed Hand Details (the table size went to 7-max). "Setup from Hand: Upload (NEW)" pre-fills the form from a hand history. *Why:* real ladders without typing. *Theta:* theta has structures (HRC JSON, SharkScope) and VAULT payouts. Show them as a searchable list next to the form (VAULT events first, then saved structures, then standard ladders), one click to fill. `18_builder_site_tournament_library`, `19_…`.

**1.5 Players-left slider with an ITM marker.** "Players Left 7 / 274" plus a slider on a compressed scale (ticks 2 … 10 20 30 50 62 75 125 200 274) with an **ITM** flag at places paid (62). You see at once how far the spot is from the bubble.

Other controls on this step:
- Avg Stack is computed (greyed) when everyone is at the table, and editable otherwise.
- SB/BB, and Ante (Per player / BB ante).
- Table Size as chips 2–9; a Default Stack with reset.
- Stack rows with drag handles (reorder), position pills and a Profile dropdown.
- Rotate Stacks ◀ ▶, and Paste Clipboard.

*Theta:* the slider with the ITM (and FT) markers and the live avg stack. Rotate-stacks is a cheap win for "same table, next hand". `20_builder_hand_details_players_left_itm`, `21_builder_players_left_20_avg_updates`.

**1.6 Stack distribution of the field, with live chip ranks.** This section collapses.
- Automatic / Manual, with a **Spread** slider (Top-heavy ↔ Even) that generates the other tables' stacks.
- The "My Table" list shows each seat's **chip rank among all players left**, and the ranks update live. At Even: HJ 1, CO 2, UTG 16 … BB 20. At top-heavy: HJ 3, CO 5, UTG 8 … BB 16.
- Empty state: "No stacks yet — add a stack for each remaining player."

*Why:* your rank in the field is the quickest read of your ICM pressure. *Theta:* the same, plus a pay-jump line ("next jump at 61 left: +$X"). `22_stack_distribution_even`, `23_stack_distribution_topheavy_live_ranks`.

**1.7 What does NOT update live in GTOW, and where theta can beat it.** The builder never shows ICM equity, $EV, bubble factors or risk premiums. You see BF/RP only after solving (1.9 / 5.4). The solved spot's Summary modal (ⓘ) lists only places 1..players-left, and its "Prize pool" is the sum of those (3,932.97 against the real 7,499.45). That is easy to misread. *Theta:* recompute per-seat ICM equity ($ and %), $ at risk and the BF/RP matrix on every keystroke in the setup form. Theta's `bubble_factors` operation and fixed-scale heat table already exist. Label truncated pools explicitly. `12_solution_summary_modal_payouts`.

**1.8 Player profiles (exploit presets).** A dialog listing preset player types with coloured dots and incentive summaries ("Fish: Check −6% · Call +4%", "Nit: Fold +7% …"), a Default/Custom switch, and Create New Profile. *Theta:* only relevant once theta has nodelock presets. Note the one-line incentive summary format. `24_builder_player_profiles`.

**1.9 Bet sizes per position.** Fixed / Presets. An "Other positions" default card, override cards per position (UTG, BTN, SB, BB) and "Add New". Call toggles (Limp, CC 2b, CC 3b+). Sizes as ×-multipliers with ⋮ menus. A betting-tree strip at the bottom previews the tree. *Theta:* the default-plus-override card pattern suits tree_rules (depth/stage rules plus per-node edits). `25_builder_bet_sizes_per_position_tree_preview`.

---

## 2. Runout reports ("hotness")

**2.1 Reports live in the card picker.** When a street closes, a modal card picker opens. It has two buttons, **REPORTS: TURNS** and **RIVERS**, so the overview of all runouts is one click from picking a single card. *Theta:* put "All turns / All rivers" in theta's card picker. `50_turn_card_picker_modal`, `65_river_card_picker_reports_turns_rivers`.

**2.2 Card picker.**
- The board, with locked flop cards and an empty slot.
- Delete and **shuffle (random card)** buttons.
- A type-ahead field ("Kd", "Type the turn, then Enter").
- A 4×13 grid in a 4-colour deck (♠ grey, ♥ red, ♦ blue, ♣ green); dead cards dimmed with a lock icon.
- CONFIRM.

*Theta:* typing plus a grid plus random, and Shift+Arrow to step through street cards. `50_…`.

**2.3 Turn report: one tile per card.** 49 tiles, each with a card chip in suit colour. The **Show** selector picks Strategy (actor) / EV (BB, BTN, BB vs BTN) / EQ / EQR.
- **EV, BB vs BTN:** each tile is split, BB's EV on the top half and BTN's on the bottom, each half heat-coloured red → yellow → green. Which turns favour whom jumps out (e.g. on A♥J♦8♥ the K/T turns are red for BB, the 6-2 turns green).
- **Strategy:** each tile is a stacked bar of the actor's actions, with a big number for the sort metric (check %).
- Order (Check ↓, any action or metric) and Group (Turns / Suits / Pairing / Ranks).
- Board cards greyed at the end.

*Why it works:* it is a heat map of the runouts in poker shapes. Ranks and suits are visible, and the colour says "good card for me". *Theta:* this is the "hotness" view. Build it on theta's runout solves.

Screens: `51_turn_report_ev_heat_tiles_bb_vs_btn`, `52_turn_report_show_metric_menu`, `53_turn_report_strategy_tiles_sorted_check`, `55_turn_report_grouped_by_rank`.

**2.4 Hover → preview, click → expand, study icon → drill.**
- Hovering a tile fills the right panel: the card, a large stacked strategy bar, BB/BTN EV, EQ% and EQR%.
- Clicking pops the tile out larger with the exact mix (J♥: Check 24.0, Bet 33% 5.9, Bet 75% 70.0, All-in 0.2).
- The study icon opens that turn's full strategy (in a new tab).
- Group-by-rank shows 100%-stacked horizontal bars per rank (J at the bottom: BB leads trips).

*Theta:* hover for the preview and click to pin, with the drill-down in a split pane rather than a new window. `54_turn_report_hover_preview_J`, `57_turn_report_tile_click_expands_detail`, `58_turn_strategy_J_drilldown`.

**2.5 "Your hand" on every river.** The rivers report's Filters panel has a **Your hand** card picker. With K♠Q♣ chosen:
- every tile shows that combo's EV (T♣ 11.87 for the straight, 9♥ 1.44) or its strategy (bet 100% on T rivers, check on A rivers);
- the header says "95.8% · 46 rivers" (blocked cards removed);
- an "Active Filters: Your hand KsQc ✕" chip appears, and the URL keeps `rep_hand=KsQc`.

*Why:* this is exactly the question a player asks in a review ("what do I do with my hand on each river"). *Theta:* a top priority. It pairs with VAULT hand review (hero's hole cards pre-filled). Screens: `66_river_report_strategy_tiles`, `67_river_report_ev_heat_hover`, `68_river_report_your_hand_filter_picker`, `69_river_report_your_hand_KsQc_ev`, `70_river_report_your_hand_KsQc_strategy`.

**2.6 Layouts and units.** Default (tiles) / Chart / Table (key W). EV in big blinds or % of pot (Shift+Space). `56_turn_report_layout_default_chart_table`.

**2.7 Weak spots to avoid.**
- The heat scale is relative to each report, has only about 5 steps and no legend, so "red" on one board isn't "red" on another.
- There is no "Δ vs the previous street" mode.
- Player labels are inconsistent: the same report says "BB vs OOP", "OOP OOP" and "BB IP".

*Theta:* show a legend with the actual EV range, offer an option for an absolute scale (like theta's fixed BF scale), add a Δ-EV vs previous street mode, and always use seat names (BB/BTN) together with IP/OOP.

---

## 3. Strategy browser

**3.1 Action strip (line / breadcrumb).** Horizontal cards across the top:
- An info card (e.g. "6 Players · 54bb 0.5/1 · With limps", Change).
- One card per decision: position, pencil, stack, and the action list with sizes ("Bet 55% (3)"). The chosen action is highlighted. The active card has a green outline and node tools: edit node, lock (nodelock), compare.
- Street cards (FLOP, pot 5.5, board chips; TURN 11.5; an empty RIVER slot).

Behaviour:
- Click any action in any card to jump there.
- Cards to the right preview the next seats' options (assuming folds through).
- Long action lists collapse to "⋯" and expand on hover.
- A small tool column holds: Reset history (G), Saved spots (M), Practice this spot, Collapse (L).

*Why:* the whole hand, all options and the stacks on one row; no tree widget. *Theta:* adopt it as is. Left/Right moves between nodes, Shift+Arrow between street cards. Screens: `01_preflop_icm_ft6_strategy`, `29_preflop_line_hj_vs_open_table_ev`, `44_postflop_btn_vs_check_strategy`, `58_…`.

**3.2 The 13×13 grid.**
- Each cell is split horizontally by frequency, from all-in (purple) through raises/bets (red/pink/orange by size) to call/check (green) and fold (blue). This matches theta's `action_order.js`.
- **Cell height = range weight.** Options: Normalized / Range height / Full height.
- Hands not in the range are dark; the label sits top-left; the EV sits bottom-right in "Strategy + EV".
- The toolbar holds: EV unit (EV / EV-pot%), fill mode, Default / Maximized (Q), action grouping All / Grouped / Simple (S), and cell split direction.
- An **ICM | Chip EV** switch: "switch between ICM and Chip EV on the same tree".

*Theta:* weight-as-height is the single best way to show a range and its strategy at once. The ICM/ChipEV twin switch fits Kevin's "always run the ChipEV twin" rule perfectly. `43_postflop_flop_bb_root_weighted_cells`, `44_…`, `04_preflop_strategy_plus_ev`.

**3.3 View modes and Compare EV.** The dropdown offers Strategy, Strategy+EV, Strategy+EQ, EV, **Compare EV**, Equity, EQR, Range and All.
- Compare EV opens a floating panel: "Action" vs "Compared to", with **Best Action** as an option and a line drawn between the two chosen.
- The grid turns into a red ↔ green heat of the EV difference. Yellow means indifferent, i.e. the mixed hands.

*Theta:* Compare EV (e.g. raise vs fold, or jam vs call) is the fastest way to see "how close is it". Under ICM it is ideal for close jam/call spots. `05_preflop_view_mode_menu`, `06_preflop_compare_ev_panel`, `07_preflop_compare_ev_raise_vs_fold`, `08_preflop_all_mode_combo_cards`.

**3.4 Action tiles.** One big coloured tile per action: name and size, a large % and a small combo count, plus a thin stacked bar of all actions. The tiles recompute when a filter is on. *Theta:* theta's action boxes match this. Keep the frequency large and the combos small. `01_…`, `44_…`, `47_…`.

**3.5 Hover-driven detail.** Hovering a cell (no click) does two things:
- It fills the Hands panel with that class's combos. Each combo card shows suit chips, the strategy as a vertical fill, Bet/Range/EV/EQ/EQR, and blocker badges.
- It puts **dots on the equity-distribution chart** where those combos sit.

*Theta:* hover to preview, click to pin. The equity-curve dots are a small, high-value addition. `03_preflop_hover_KTo_combos`, `59_turn_hover_KQs_equity_curve_dots_combos`.

**3.6 Right-panel tabs.**
- **Overview:** a compact stack strip, pot and pot odds.
- **Table:** an oval table with stacks, bets as chips and the pot, plus pot odds % (28.6%). Also a per-player EV / Equity / EQR / Combos table, with a crown on the player to act.
- **Equity chart:** equity distribution curves of both ranges.
- Lower tabs:
  - **Hands**;
  - **Summary**: a sortable per-combo table with a strategy bar, Range, EV, EQ, EQR, Value removal and Trash removal;
  - **Filters**;
  - **Blockers**: a per-card table of how holding that card shifts each action's frequency, heat-coloured.

*Theta:* Table + EV/EQ/EQR is already Kevin's rule (hide EQR preflop). The Blockers tab is a compact teaching tool. `02_preflop_overview_strip`, `28_table_view_pot_odds`, `45_postflop_summary_combo_table_blockers`, `60_turn_blockers_card_table`.

**3.7 Hand-class filters.** Include / Exclude, suit pickers, made-hand classes (Set 1.9%, Two pair 4.7%, Top pair 22% …) and draws (Combo draw, Nut FD, FD, OESD, Gutshot, BDFD …). Each row shows its share of the range **and its own strategy bar**. Clicking one:
- adds a filter chip above the grid and in the panel;
- dims the hands that don't match;
- recomputes the action tiles (Top pair: Bet 55% 66.1%);
- CLEAR (P) removes it.

*Theta:* theta already has GW hand classes. Show them as rows with strategy bars, and make them filters. `46_postflop_filters_hand_classes_draws`, `47_postflop_filter_top_pair_applied`.

**3.8 Breakdown and Ranges tabs.**
- **Breakdown:** a top strip of every combo sorted by equity (EQ 19.5% → 94.1%), each column showing its strategy. Below, a class table: strategy bar, Range %, Combos, and a Summary heat strip.
- **Ranges:** two grids side by side, each with its own player and metric selector. A middle "versus" column shows Combos 912 vs 486, EV share 17% / 83%, Equity 31.8 / 68.2, EQR 53 / 122, and EQ buckets (Best / Good / Weak / Trash). The equity chart sits below.

*Theta:* the versus column is a strong range-vs-range summary for coaching. `48_postflop_breakdown_classes_equity_strip`, `49_postflop_ranges_compare_equity_chart`, `09_preflop_ranges_tab_compare_two_players`.

**3.9 Keyboard.**
- **Global:** Space (% pot ↔ bb), Shift+Space (EV units), O (focus mode), G (reset history), J (shortcuts), D (drawing), S (action grouping).
- **Study:** ↑↓ (switch solution), ←→ (nodes in the action selector), L (history), M (saved spots), 1 / Shift+1 (strategy tabs), 1-4 (panel tabs), Shift+Arrow (street card), Q (fullscreen ranges), W (table/chart reports), P (reset filters), Esc.

Shortcuts can be remapped per area, with "Reset to default", and every tooltip carries its key badge ("Reset history [G]"). *Theta:* same scheme, key badges in tooltips. `61_settings_hotkeys_global`, `62_settings_hotkeys_study`.

**3.10 EV units under ICM.** Chip-Scaled Tournament Equity (**CSTE**, the default; the "CSTE" label on the combo cards), CSTE/POT%, **Table Equity (TEQ)** and **Dollar EV ($EV)**. Shift+Space cycles them. ChipEV trees offer EV / EV-pot%. *Theta:* offer bb-equivalent, % of pot and $EV under ICM, with the unit always printed next to the number. `81_icm_ev_units_menu_cste_teq_dollar`.

---

## 4. Aggregate (flop) reports

**4.1 Chart of every flop, with a minimap.**
- 1,755 bars of 100%-stacked strategy, one per flop; the column labels stack the three cards vertically in suit colours.
- A **minimap brush** under the chart shows all flops (labelled A … 3 by high card); drag to scroll.
- Hovering a column fills a preview (board chips, stacked bar, EV/EQ/EQR of both players) and shows inline study / practice icons.
- The Actions panel shows the aggregate (Check 95.5% …). The action tiles double as sort keys (↓).
- Empty state: "No Board Picked — Hover a column to preview it."

`32_flop_report_chart_all_flops_minimap`, `33_flop_report_hover_column_preview`.

**4.2 Grouping, ordering and metrics.**
- Group: Flops / High card / Suits / Pairing / Connectedness.
- Order: Flops / Aggression / a metric (EV, EQ or EQR of either player) / any action, with a direction toggle.
- Show: Strategy, or EV / EQ / EQR for either player. "A vs B" draws **diverging bars around 0 with an Avg. line**, heat-coloured.

`34_flop_report_grouped_high_card`, `35_flop_report_metric_menu`, `36_flop_report_ev_diverging_by_high_card`, `42_flop_report_ev_per_flop_minimap_heat`.

**4.3 Table layout (W).**
- Rows are groups or flops, with their combo weight % (A-high 21.7%), a Total row and a filtered row (100%).
- A Strategy mini bar, then one column per action with an in-cell bar and the value.
- Cell style ("Colored text and twin bars"); EV / EQ / EQR columns can be switched on.
- A vertical minimap on the left. **Sorting by a column turns it into the distribution curve of that column.**
- Click a header to sort. Hovering a row gives a preview plus study/practice icons. Study opens that flop in a new tab.

`37_flop_report_layout_chart_table_ev_units`, `38_flop_report_table_high_card`, `39_flop_report_table_per_flop`, `40_flop_report_table_sorted_check_minimap_curve`, `41_flop_report_row_hover_study_practice`, `82_flop_report_table_settings_cell_style_columns`.

**Why / why not:** grouped views (high card, pairing) answer "how do I play A-high boards" at a glance. The raw 1,755-bar chart is too dense to read without the minimap. *Theta:* theta's Flop reports page already has texture tables. Add the chart/table toggle, a sortable table whose minimap shows the distribution, diverging EV-vs-EV bars, and a one-click drill into the flop in the same window. Always weight by combos (GTOW shows weight % per group).

---

## 5. Range / preflop browsing and ICM preflop

**5.1 Library picker = faceted chips + a stack table.**
- Chip groups: Solutions (Cash / MTT / Spin & Go / HU SnG), Format (Heads-up / ChipEV / ICM / Events), Players 3-9, Postflop sizes (Single / Multi), Effective stack (100 … 2).
- A live "21 situations" count.
- ICM adds: Tournament type (Classic / PKO), field (1000 / 200 players), a **phase grid** (100% / 75% / 50% / 25% / 18% / 16% left, Near bubble, 10%, 5%, 3 tables, 2 tables, Final table) and a **$ Payouts** button.
- Stack type (Any / Symmetric / Near / Far / Big stack).
- A **Stacks table** (Avg + one column per seat; ▲ marks the chip leader and ▼ the shortest; ☆ to favourite), "36 situations".

*Theta:* theta's library and range library can use the same faceted chips, phase grid and stacks table. `71_library_picker_faceted_chips_chipev`, `75_library_icm_picker_phase_grid_stack_table`.

**5.2 Payout reference dialog.** Four ladders side by side (MTT 1000, MTT 200, PKO 200, PKO 1000), a % / $ toggle, and grouped places (12-13, 14, 15-17, …, 126-150). `76_library_payouts_dialog_grouped_places`.

**5.3 Spot info card for ICM.** "MTT Avg. 40bb · ICM · Near bubble · Other tables ▾". The dropdown shows a **histogram sparkline of the 144 other stacks** with Max 176.43bb, Med 32.6bb and Min 5.85bb, plus an "All 144 stacks" list. *Why:* the field shape in one glance, without a table. *Theta:* this is the compact display for theta's "rest of field" stacks. `72_library_icm_near_bubble_unequal_stacks`, `73_library_icm_other_tables_histogram`, `74_library_icm_all_field_stacks_list`.

**5.4 Bubble-factor matrix as a floating panel.** An icon next to the spot info opens a draggable, **pinnable** panel.
- Rows = hero (seat + stack), columns = villain.
- Each cell reads "+18.5% / 2.17" (risk premium on top, bubble factor below), heat-coloured yellow → red, with a blank diagonal.
- The ⓘ tooltip defines both terms and links to "learn more".

In the library spot, the 100bb UTG has a risk premium of only +0.7 to 2.5% against everyone, while the 15bb HJ has +18.9% against every covering seat. *Theta:* theta has `bubbleGrid` in Tools. Make it a pinnable panel in every ICM node view and in the setup form (1.7). `26_bubble_factor_matrix_floating`, `27_bubble_factor_matrix_zoom`, `77_library_icm_bubble_factor_matrix`.

**5.5 Per-seat results.** Seat cards show stacks. The Table tab shows each seat's EV and Combos, with a crown on the actor. In ICM spots EV is in CSTE by default; $EV and TEQ are one key away. There is no per-seat ICM equity ($ / %) table. *Theta:* add a seat table with stack, ICM $ and % equity, and EV in the chosen unit. Kevin reads FTs by covering / covered and $ at risk.

**5.6 Solution summary modal (ⓘ).** It lists:
- Setup: street, equity model, ante per player, blinds, straddle, limps, engine;
- Tournament stage: players remaining, average stack;
- Payout structure: type, prize pool, total players, then Place / Prize / %;
- Advanced options: all-in threshold 65%, add all-in at 1000% pot, merging 5%, cap 5 bets.

*Theta:* one "Spot inputs" card per solve, and also print the ante type (BB ante vs per player) per the ante rule. `12_solution_summary_modal_payouts`.

---

## 6. General

**6.1 Navigation and state.**
- The top bar has a Hold'em / PLO switch, Play / Study / Practice / Analyze, Upload, fullscreen, help, account, and the credit balance (1,825, unchanged by this session).
- A "Change" picker switches solutions: Solutions library / Custom solutions (search, Positions / Street / Players / Board / Tags filters, ☆, board chips) / Custom reports.
- **The URL holds everything:** tree, solution, line, board, tabs and `rep_hand`, so any view is a link.

*Theta:* every view should be a deep link (desktop and website). `30_solution_picker_custom_solutions`, `31_solution_picker_custom_reports`.

**6.2 Density and typography.** The layout is dense: the grid takes about 57% of the width and never scrolls, with stacked panels on the right. Numbers come in two sizes: big % on the tiles, small combos and EV. Labels are short ("Bet 55% (3)"). Light text on dark, monospace-free numbers. *Theta:* the same hierarchy (frequency large, combos and EV small) in the light theme; the grid keeps its no-scroll rule.

**6.3 Colour system for actions.** Defined once and user-editable (Appearance):
- Call, Check, Fold;
- **Raise as a size ramp:** Small orange → Medium red → Large magenta → Overbet purple;
- Range = tan; Gradient = red → yellow → green for EV/EQ heat;
- player colours: OOP yellow, IP green, OOP+1 red.

There is a live preview, and themes can be exported and imported. The 4-colour deck is used everywhere. *Theta:* one token set shared by the grid, tiles, strips, reports and charts (as `action_order.js` already does for order), with the size ramp. Light-theme versions only. `63_settings_appearance_action_colors`.

**6.4 Loading and solving feedback.** GTOW solves **node by node, on demand**. On "Create Solution":
- a toast says "Solution created";
- the previous view stays visible but **dimmed**, with a spinner and a rotating playful status line ("Acquiring aggression factor", "Conceiving check-raises", "Revising river strategies");
- the action strip shows a spinner where the next card will be.

A new 6-handed ICM preflop root was ready in about 3 s, and each next node in about 2 s. Reports load behind skeleton rows. No progress %, iteration count or exploitability is shown. *Theta:* keep the last view dimmed rather than blanking it, put a spinner in the strip, and **show real progress** (iterations, exploitability, ETA). This is a credibility edge over GTOW. `78_solving_toast_dimmed_spinner_status_text`, `79_solving_done_new_solution_loaded`, `80_node_on_demand_solving_spinner`.

**6.5 Empty states with one call to action.** "Choose board first · SELECT BOARD" over a ghosted grid; "Select a post-flop spot to see Breakdown · SELECT POSTFLOP"; "Select a post-flop spot to see Reports" over a skeleton. `83_empty_state_choose_board_first`, `10_breakdown_empty_state`, `11_reports_empty_state_preflop`.

**6.6 Settings.** Solver settings are radio cards with a one-line explanation each (e.g. default river sizing: Fixed multi size / Dynamic single size / Legacy). There are Hotkeys and Appearance pages. Floating panels (bubble factor, filters, compare EV) can be pinned. `64_settings_solver_radio_cards`.

**6.7 A GTOW bug worth avoiding.** View preferences are stored as whole-state blobs (`solutions-reports:view`, `switchers`). A stale tab can overwrite a change made in another tab. I watched the flop-report layout flip back to Table this way, then fixed it. *Theta:* persist preferences per key, not by rewriting the whole state from a stale tab.

---

## The 10 patterns theta should adopt first

1. **Live payout designer** (1.2–1.4): a bar chart plus a steepness slider plus a grouped Place/Prize/% table, all recomputed as you type. Real ladders come from VAULT and saved structures, one click to fill. Add guardrails (min-cash ≥ buy-in) and a ghost overlay of the real ladder.
2. **Live ICM context in the setup form** (1.5–1.7): a players-left slider with ITM/FT markers, the average stack, the field spread with each seat's chip rank, and next pay jump. Beyond GTOW: per-seat ICM $ / % and the BF/RP matrix recomputed on every change.
3. **Pinnable bubble-factor / risk-premium matrix** (5.4) in every ICM node view. Theta's `bubbleGrid` already exists.
4. **Runout tiles report** for turns and rivers (2.1–2.4): Strategy or EV-vs-EV heat per card, sort and group (rank, suit, pairing), hover preview, click to expand, study to drill. Opened from the card picker, with a legend and an optional absolute scale.
5. **"Your hand" runout filter** (2.5): each runout shows that combo's EV and strategy. Pre-fill the hero's cards from VAULT hand review.
6. **Action strip breadcrumb** (3.1): seat cards with stacks and sizes, street cards with board and pot, jump anywhere, ← → and Shift+Arrow keys.
7. **Range-weight cells plus one action colour system** (3.2, 3.4, 6.3): cell height = weight, the split ordered aggressive → passive with a size ramp, big-% action tiles, and the ICM | ChipEV twin switch on the same tree.
8. **Hover-to-preview, click-to-pin detail** (3.5): a combo panel with EV/EQ/EQR and blockers, plus dots on the equity curve.
9. **Hand-class and draw filters** (3.7–3.8): per-class strategy bars, filter chips that recompute the action totals, the Breakdown table, and the Ranges "versus" column.
10. **Compare EV mode** (3.3): a heat map of EV(action A) − EV(action B or best action). This is the "how close is it" view for ICM jam / call / fold.

Next in line: the flop aggregate report's chart/table toggle with a distribution minimap and one-click drill (4.1–4.3); real solve progress in place of GTOW's spinner (6.4); deep links for every view (6.1); hotkeys shown in tooltips (3.9); empty states with one CTA (6.5).

---

## Session side effects (for Kevin)

- **One new custom solve created**, to watch the solving UI: a copy of `theta icm b_ft_6` with identical inputs (tree `3f599dde-fcdc-4706-8211-800c86af66e9`, solution `5849f53d-1bfc-4bd1-9f9c-81ab567f5159`). It appears in his Custom solutions list; I did not delete it. Its numbers matched the original within re-solve noise (CO EV −0.27 vs −0.28).
- On his existing BB vs BTN 22.88bb report tree (`77a5ec2f…`) I opened the A♥J♦8♥ flop, the J♥ turn (on-demand turn solve, solution `37ae8d23…`), and the Turns and Rivers reports at that node. These count as GTOW runs. Credits were unchanged at 1,825; no paid report was bought.
- The builder was opened twice. The Prizes dialog was cancelled. The Sunday Grand ladder and the slider changes were only in the unsaved form, and no preset was saved. Reopening "Edit solution" later showed the original b_ft_6 inputs.
- View preferences I touched were put back: flop report layout to Chart, grid view mode to Strategy, report grouping to Flops / Turns. Two minor GTOW `switchers` keys (the hand panel's "All" content and the Compare-EV memory) may differ from before. The default preflop page looks as it did.
- The VAULT extension's overlay (Enter Hand / Live Sync panel, RNG die, Copy link) was hidden in my own tab only, with a temporary CSS rule; it was never clicked or changed.
- I did not use GTO Lab.
