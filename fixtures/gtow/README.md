# GTO Wizard reference fixtures (collected 2026-12-17)

Reference solutions read from GTO Wizard (GTOW) for testing theta now and later, the way the Octopi library was used
(`results/octopi20_2026-12-14/`). **Library first** (decided 2026-12-17): GTOW's own prebuilt library solutions,
preflop and postflop; no custom solve was run. The only custom data are two existing custom trees (solved 2026-12-07/08)
that are the only GTOW source for the BB-ante structure, which the library does not have. Comparison tool:
`scripts/compare_gtow.js`; results: `results/gtow_reference_2026-12-17/`.

## Files

| File | Source | Spot | Per hand |
|---|---|---|---|
| `preflop_lib_8max_20bb_regular_ante.json` | GTOW library `MTTGeneral` depth 20.125 (MTT ChipEV 8-max, symmetric) | 19 spots: every seat's RFI, BB vs UTG / CO / BTN open, BTN vs CO open, SB vs BTN open, BB vs SB open and limp, BTN vs BB 3-bet, SB vs BB 3-bet, SB vs BB iso, BB vs BTN / SB open-jam | 169 classes: strategy, action EV, hand EV, reach |
| `preflop_lib_8max_40bb_regular_ante.json` | library `MTTGeneral` 40.125 | 18 spots: as 20bb, plus CO vs BTN 3-bet, without the open-jam spots (no open-jams at 40bb) | same |
| `preflop_custom_8max_20bb_bb_ante.json` | **custom** tree a4beee9d / solution aa0d3fba (2026-12-08, `poker-coach/reports/charts/gtow/full_8max_20bb_2026-12-08.json`) | 18 spots, same plan | same |
| `preflop_custom_8max_40bb_bb_ante.json` | **custom** tree 1dd62c25 / solution fa27c1a6 (2026-12-07, `full_8max_40bb_2026-12-07.json`) | 18 spots, same plan | same |
| `pushfold_lib_hu_5.125bb.json` | library `MTTHUGeneral` 5.125 (heads-up MTT ChipEV) | SB first in (fold / jam only), BB vs the jam | same |
| `postflop_lib_8max_40bb_btn_bb_<flop>.json` (6) | library `MTTGeneral` 40.125, preflop `F-F-F-F-F-R2.3-F-C` (BTN opens 2.3, SB folds, BB calls) | flops Ks7d2c (dry high), Th9h6c (wet two-tone), QsQd5c (paired), 6d5c4h (low connected), Qs8s3s (monotone), Ah9d4c (ace high); nodes below | flop / turn / river roots: 1326 combos; every node: per class |

GTO Wizard's per-runout trees (2026-12-19, `k72_exact/`; the owner approved the reads): the Ks7d2c4h turn root of the
K72 file, read node by node from the library (`poker/solution` v1, no runs): the whole turn street (46 decisions), the
river root and the BTN's node after a check for every river card on the 9 most played turn lines (X-X, R1.7-C,
X-R10.6-C, R1.7-R8.25-C, X-R17-C, X-R7.05-C, X-R2.8-C, X-R4.7-C, X-R1.7-C), the same on 3 rivers (9s, Ah, 5c) for the
other 17 lines, every river decision below them on those 3 rivers, and the X-X line's first raise nodes on 28 rivers:
1,269 nodes in 1,370 reads, stopped by GTOW's rate limit (HTTP 429). Files: `raw_crawl_2026-12-19.json` (every
node: actor, actions with size and frequency, both players' EV / EQ / EQR / combos, hand classes per action; per combo
at the turn root), `runout_bets_turn.json` (theta rules), `menus_turn.json` (the compact per-runout menu table, each size
marked read / line / rule), `study.sn`; the study files `k72_study_turn.json` and `k72_study_river.json` beside this
README are the same nodes laid out for study. Ante 0.125bb from every player, from the stack (as the K72 file).

Postflop nodes per flop: `flop root` (BB to act), `flop IP after check` (BTN), `flop OOP vs c-bet R<x>` (BB facing
the BTN's most used c-bet), `turn root` (after that c-bet is called; turn card in `meta.runout`), `river root` (turn
X-X), and every river decision below it (`river <line>`, 11-15 per flop: the whole river subtree). The tree menus
(`tree`) cover the flop nodes read, the **whole turn street** below the turn root (46-72 decisions per flop; a few
lines GTOW never reaches answer HTTP 204 and are marked `not_served`) and the whole river subtree.

Strategic notes worth knowing before comparing: at 40bb the BB never donks the K72r / A94r / Q83 monotone / QQ5 /
T96 flops (99.6-100% check) but donks 6d5c4h 46.7% of the time; the BTN c-bets b20 most on the high and paired flops, b55 most on Th9h6c and b55 = b83 (17.6% each) on 6d5c4h.

## Ante structures and how they map to theta

| Structure | GTOW (read from the solutions' `players` at the root) | theta |
|---|---|---|
| Everyone pays the same ante (GTOW's library; **the only ante structure in GTOW's MTT library**: every MTT library format has `ante_bb` 0.125, 8-max total 1bb) | depth `X.125` is the stack **before posting**; each seat pays 0.125bb out of it (UTG 40.125 -> 40.000 behind; SB 39.5; BB 39.0; pot 2.5) | `stacks: [X.125, ...]`, `ante: 0.125`, `ante_type: "regular"`, `on_top: false`. Equivalently "X bb with the ante on top". **Use chips, not bb**, e.g. 1bb = 1000 chips: theta rounds amounts to 0.01 chip, so `ante: 0.125` in bb becomes 0.13 (seen: pot 1.76 instead of 1.75). |
| BB ante 1bb (custom trees only: not in the library) | only the BB posts the 1bb ante, out of its stack (20 -> 18 behind with the 1bb blind; pot 2.5). GW 2.29+ builds it with `ante_distribution_method: BB_ANTE`; the 2026-12-07/08 trees used the per-player form (BB 1.0, others 0), same pot and stacks | `ante: 1`, `ante_type: "bb_blind_first"` (or `bb_ante_first`: identical here), `on_top: false` |
| Short BB (less than blind + ante behind) | **not verified**: needs a custom GTOW solve with a short BB (not run: library-only rule). Library trees can't show it (no BB ante there) | theta posts blind first by default (`bb_blind_first`) or ante first |
| Octopi (for reference) | Octopi adds its 0.125bb ante **on top** of the stated stack | theta has no `on_top` switch in `nash` / `postflop_solve`: add the ante to the stacks yourself (USAGE.md "From the stack, not on top"; `theta play` has `ante_mode: on_top`). Gap noted, not coded |

Every fixture's `meta.theta` states the structure in theta's terms (`ante`, `ante_type`, `on_top: false`) and
`meta.ante` says in words how GTOW posted it.

## GTOW's EV, EQ and EQR (as the API reports them; checked on these solutions)

- **EV** (`players_info[].hand_evs`, action `evs`): the hand's expected **share of the pot** at the node = expected
  final stack minus the stack behind at the node, in bb. Fold = 0. The two players' range EVs add up to the pot
  (Ks7d2c root: BTN 4.0915 + BB 2.0085 = 6.10). theta's Pio-style EV is that minus the chips the player has put in
  since the spot's root (theta's pot-share EV = EV + I; USAGE.md section 9).
- **EQ** (`hand_eqs`): the hand's equity against the other player's range at the node.
- **EQR** (`hand_eqrs`): EV / (EQ x P). Where nobody faces a bet (every root, after a check) P is the whole pot,
  as in theta: BTN AsAh on Ks7d2c, 10.356 / (0.8912 x 6.1) = 1.905 = GTOW's 1.90498. **Where a bet is outstanding,
  GTOW uses another P** (measured on 8 flop / turn / river nodes, exact to 0.001bb, hands and range totals alike):
  P = the street's starting pot + the player's own chips on this street, + those chips once more for the player
  facing the bet. Ks7d2c river, BB bets 1.7 into 8.5, BTN raises to 10.6 (pot 20.8): BB (to act) P = 8.5 + 2 x 1.7 =
  11.9, BTN P = 8.5 + 10.6 = 19.1; after BTN bets 4.3 into 8.5 (pot 12.8): BB P = 8.5, BTN P = 12.8. **theta uses
  the same P since 2026-12-17** (our decision; `theta_postflop::eqr::eqr_pot`, `postflop_node`'s `eqr_pot`;
  before, it divided by the whole pot: BB facing the 4.3 bet read 47% instead of GTOW's 71%).
  `scripts/compare_gtow.js` compares theta's own EQR with GTOW's, no conversion, and its EQR check fails if the two
  P differ (`results/eqr_gtow_pot_2026-12-17/`). GTOW sends `hand_eqr` 0 for a combo with EQ 0; theta sends `null`.
  **General form** (found 2026-12-17 on all 148 turn / river nodes, range totals): P = the street's starting pot +
  the player's chips on the street + his chips on the street when he last decided (now, for the player to act). It
  is the rule above wherever the bettor bet first; after a re-raise the re-raiser's chips from before it count once
  more (Ks7d2c river R1.7-R10.6-R36.5: BB P = 8.5 + 36.5 + 1.7 = 46.7, not 45.0).
  **The `classes` EQR in these files is not GTOW's**: `poker-coach/tools/gtow_ref.js` computed it as EV / (EQ x the
  whole pot). Rebuild GTOW's from the class's `ev` and `eq` with P (compare_gtow.js does).
- **Preflop: GTOW reports no EQ and no EQR.** `hand_eqs` / `hand_eqrs` / `total_eq` / `total_eqr` are all 0 at every
  preflop node (8-max custom and library, heads-up library, the BB facing an all-in), and the UI's Table tab shows
  "Equity -" and "EQR -"; the Ranges view offers only EV and Range. So theta's preflop EQR (EV against folding as a
  share of the pot over EQ x pot; AA 272% at 10bb push/fold) has **no GTOW counterpart**: GTOW defines preflop EV only.
  Preflop EV is the same pot-share convention (SB jam node: SB EV 10.35 with 0 behind; BB 0.92 with 9 behind).

## Field definitions (format `theta-gtow-ref/1`)

- `meta`: `source` "GTOW", `kind` library / custom, `solution` (library `gametype`, `depth`; custom solution id),
  `date`, `model` chip_ev, `rake` null, `theta` (the structure in theta's terms), `ante` (words), `accuracy` (GTOW's
  catalog: 0.3% of the pot for the 8-max library, 0.2-0.3% heads-up), `ev` / `eq` / `eqr` definitions, `order169` (the 169 classes: AA AKs ...
  A2s AKo KK ... 22; row i, col j: pair, i<j suited, i>j offsuit) and the combo order (GTOW's = theta's).
- `tree`: every node on the saved lines (each saved line and all its prefixes) -> `actor`, `pot`, `actions` [{`code`,
  `size` (raise-to in bb on the street), `allin`, `pct` (GTOW `betsize_by_pot`: bet / pot; a raise's
  (to - call) / pot after calling), `end`}]. Codes: F fold, C call or limp, X check, R<x> raise / bet to x bb, RAI all-in.
- Preflop `spots[name]`: `line`, `actor` (GTOW name) and `actor_ours` (U8, U7, ...), `pot`, `players` (stack,
  behind, in pot), `actions` (with overall `freq` %), `range_ev`, `strategy` [action][169] (% per class),
  `action_ev` [action][169], `hand_ev` [169], `reach` [169] (0..1 share of the class's combos still in the actor's
  range), `check` (action totals rebuilt from the per-class data; all pass within 0.2 points), `landmarks` (AA, AKs,
  AKo, KK, T9s, 72o, 32o, 22 by name and index).
- Postflop `nodes[name]`: `flop` / `turn` / `river` (GTOW action lines), `actor`, `street`, `board`, `pot`,
  `players` (behind), `actions`, `range` (both players: `combos`, range `ev` / `eq` / `eqr`, `classes` {class:
  {w, ev, eq, eqr}} weighted by that player's range; at the roots also `range`, `hand_ev`, `hand_eq`, `hand_eqr`
  [1326]), `strategy` {class: {f [%], ev}} for the actor, `combo_strategy` / `combo_ev` [action][1326] at the roots,
  `check` (rebuilt totals; one deep river raise node on 6d5c4h is off by 0.23 points, a near-empty range), `landmarks`.
- Library 169-class arrays arrive in alphabetical order (22, 32o, 32s, ...); the collector maps them to `order169`
  by name and the rebuilt-totals check confirms it. Postflop combos: cards 2c 2d 2h 2s 3c ... As, combo k =
  cards[i] + cards[j] for i = 1..51, j < i (checked: every combo holding a board card has range 0).

## GTOW's trees (read from the solutions)

Library 8-max ChipEV (`MTTGeneral`), regular 0.125 ante:
- **20bb**: UTG-BTN open to 2bb, SB to 3bb; open-jams offered everywhere; CO and BTN may also limp (C) first in;
  3-bets: IP to 5bb, SB to 5.5bb, BB to 6bb (vs the BTN: 5bb or 7bb); BB iso vs the SB limp 3 / 4.5 / 6bb; SB vs
  the iso 7bb; after a 3-bet: fold, call or all-in.
- **40bb**: everyone opens to **2.3bb** (not 2bb), SB to 3.5bb; 3-bets 6.8bb (BTN vs CO 6.9), SB 8.6bb, BB 9.2bb (vs
  the SB 9bb); 4-bets all-in (SB vs BB 17bb); BB iso vs the SB limp 3.5 / 6 / 10bb; all-in always offered.
- Custom BB-ante trees (poker-coach `tree_rules.js` sizes): 20bb opens 2bb (SB 3), 3-bets 5 / 6, jams; 40bb opens
  2bb (BTN 2.1, SB 3.3), 3-bets 5.5 / 8 / 8.4 / 9.1, 4-bets all-in; no open-jam offered at 40bb.
- Heads-up library 5.125: SB fold or jam only (from 5.625 a limp and a 2bb raise appear: not push/fold).

Postflop library, 40bb BTN vs BB SRP (pot 6.1, 37.7 behind):
- Flop: BB check, b33 or all-in (donk); BTN b20 / b33 / b55 / b83 / b125 / all-in; raises 33% or 55% (of the pot
  after calling) or all-in.
- Turn: BB lead b20 / b50 / all-in; BTN b20 / b33 / b55 / b83 / b125 (b200 on some turns) / all-in; raises 33% /
  55% (once 36%) / all-in.
- River (after turn X-X): **one size per player, chosen per runout** (BB b20 or b75; BTN b51, b75 or b100), raises
  33% / 50% / 75% depending on the player and the raise level, then all-in; bets + raises per street up to 4
  including the all-in.
- Amounts are rounded by GTOW (1.22 -> 1.2, 3.355 -> 3.35, 4.25 -> 4.3), so `pct` is the ratio of the rounded
  amount, not a round number.

## Known differences that make a GTOW tree hard to reproduce in theta

| GTOW feature | theta | Can theta express it? |
|---|---|---|
| EQR's pot when a bet is outstanding (above) | the same P since 2026-12-17 | Yes (no conversion; the tool checks it) |
| Ante 0.125bb in a stack of X.125 | `ante` in chips | Yes, in chips (1bb = 1000); in bb the 0.125 is rounded to 0.13 |
| BB ante from the stack | `ante_type: bb_blind_first` / `bb_ante_first` | Yes; GTOW's order for a short BB unverified |
| Ante on top (Octopi) | not in `nash` / `postflop_solve` | Add it to the stacks by hand; no switch (gap) |
| Preflop menus differ per seat and node (2.3 opens, SB 3.5, 3-bets 6.8/6.9/8.6/9.2, limps for CO/BTN at 20bb, iso sizes 3.5/6/10) | tree script (`tree: {type: "script"}`) | Yes with a tree script per node (the Octopi tree was done this way); not with the `simple` tree |
| Postflop sizes rounded to about 0.05-0.1bb | exact % of the pot, `caps.bet_increment` | Yes: pass GTOW's rounded ratio as the % (what compare_gtow.js does), or bet_increment |
| Different raise sizes by raise level on one street (river: OOP raises 33% first, 75% on the re-re-raise) | raise lists by level (`"raise": "33,a \| 75,a \| a"`, since 2026-12-17) | Yes (`results/raise_levels_2026-12-17/`) |
| Different river sizes per runout and line (one bet size per player chosen by GTOW per board and turn line; raise sizes per runout too) | `runout_bets` (since 2026-12-19: rules by runout card and line) | **Yes** where GTOW's menus were read: `k72_exact/` holds every river menu of the Ks7d2c4h turn root on the 9 turn lines GTOW plays most (99.5% of the reach that gets to the river) and `scripts/gtow_runout_spot.sn` turns it into rules; theta's tree then matches all 1,250 GTOW decisions read (`results/gtow_exact_trees_2026-12-19/`). Unread raise nodes use a fallback (most river raise sizes on that spot). Other flops: not read (a turn or flop solve there still has one river menu for every runout) |
| Turn sizes that appear on some turns only (b200) | `runout_bets` turn rules | Yes once GTOW's per-turn menus are read (none read yet: the flop crawl stopped at GTOW's rate limit) |
| Raise amounts: 33 % / 55 % of the pot after calling, rounded to the nearest 0.05bb | `chip_unit: 5` (at 100 chips per bb) with the exact % | Yes: every turn raise to the chip (the fitted 33.19 % missed 8 nodes by up to 0.07bb) |
| All-in offered at every decision, cap bet + 3 raises with the all-in last | `a` + `cap: 4` | Yes |
| OOP flop donk b33 only, OOP turn lead b20/b50 | `donk` per street | Yes |
| GTOW's preflop solve uses its own exact postflop | theta's 8-max preflop is Monte Carlo with a postflop model (basic / realization) | Not the same game: preflop EVs and frequencies differ by design until exact postflop values feed the preflop solver |

## Regenerate

1. GTOW tab (Claude in Chrome, our session), Solutions page open once. Load `poker-coach/tools/gtow_ref.js`
   (file input + upload, as gw_inject.js), then (library mode: one read at a time, 1.5 s apart, 429 back-off):
   `GREF.preflop({lib:{gametype:'MTTGeneral', depth:20.125}}, label)` (and 40.125), `GREF.preflop({sol:'<id>'}, label)`
   for custom trees, `GREF.hu(5.125)` for the heads-up push/fold spot, `o = await GREF.flop(src,
   "F-F-F-F-F-R2.3-F-C", board, turn, river, label)` per flop, then `GREF.turnTree(src, o)` for its turn street; store
   them in `GREF.out.preflop[...]` / `GREF.out.postflop[board]`. `GREF.download(name)` saves the dump (2026-12-17: 569 reads, no 429, about 15 minutes).
2. `node scripts/gtow_fixtures.js <dump> fixtures/gtow` writes these files;
   `node poker-coach/tools/gtow_ref_pack.js <dump>` writes the kk/1 packs (`poker-coach/reports/charts/gtow/gtow_lib_*_2026-12-17.json`).
   The raw dump is kept at `poker-coach/reports/gtow_reference_2026-12-17/gtow_ref_dump_2026-12-17.json`.

## The match suite's reads (2026-12-20, `suite/`)

Planned (the owner chose brainstorm ideas 1 and 2): the six textures at 20bb, a 40bb 3-bet pot, and GTO Wizard's
per-runout turn and river menus on the five other 40bb flops, about 500 reads at one read per 2.5 s. GTO Wizard
answered **HTTP 429 at the 5th read** (the account was still rate-limited from the K72 crawl of the night before), so
the crawl stopped there, as the library-mode rule says. Kept in `suite/reads_2026-12-20.json` (`poker-coach/tools/gtow_ref.js`
1.2: every node with per-combo strategy and EV for all 1,326 combos, both players' ranges, EV / EQ / EQR per combo):

| Node | Spot | Actions (% of the time) |
|---|---|---|
| `srp20_Ks7d2c` flop root | library `MTTGeneral` 20.125bb, BTN opens 2bb, SB folds, BB calls (`F-F-F-F-F-R2-F-C`), pot 5.5bb, 18bb behind | BB check 99.2, b33 (1.8bb) 0.8, all-in 0 |
| `3bp40_Ks7d2c` flop root | library `MTTGeneral` 40.125bb, BTN opens 2.3bb, SB folds, BB 3-bets 9.2bb, BTN calls (`F-F-F-F-F-R2.3-F-R9.2-C`), pot 19.9bb, 30.8bb behind | BB check 1.5, b10 (2bb) 7.0, b25 (5bb) 51.4, b50 (9.95bb) 40.1, b75 0, b100 0, all-in 0 |

Ante 0.125bb from every player, from the stack (both). They show the library's menus (20bb SRP: BB donk b33 / all-in,
as at 40bb; 40bb 3-bet pot: the BB c-bets b10 / b25 / b50 / b75 / b100 / all-in) but are not solved by the suite (a
flop root needs the menus below it). The rest of the plan waits for GTO Wizard to allow reads again.
