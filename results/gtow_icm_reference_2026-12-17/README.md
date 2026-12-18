# GTOW ICM reference spots: sources and derivation (2026-12-17)

Kevin approved 2026-12-17: GTO Wizard (GTOW) ICM reference spots from real tournaments, with realistic stacks and
average stacks at each stage, for later comparison with theta. Phase 1 (this folder + `fixtures/gtow/icm/`): spot
definitions from public chip counts. Phase 2: the GTOW custom ICM solves of the same inputs (added to each spot's
`gtow` block; see the end of this file). theta was not built or run.

Files here:
- `build_spots.sn`: writes `fixtures/gtow/icm/<spot>.json` and `spots.json` (`snake build_spots.sn`).
- `gtow_icm.js` (GTOW reader, phase 2), `merge_gtow.sn` (writes the `gtow` blocks), `gtow_icm_dump_2026-12-17.json` /
  `gtow_icm_post_2026-12-17.json` (raw GTOW dumps).
- `pokernews_seatdraws.json`: the PokerNews seat-draw tables used (table, seat, name, country, chips), parsed from
  the pages' HTML on 2026-12-17.
- `a1_day2a_seatdraw_L11.json` / `a1_day2b_seatdraw_L11.json`: A1's Day 2a (420 stacks, 625,986,000) and Day 2b
  (312 stacks, 467,200,055 with one count printed 5,500,055 = 5,500,000) seat-draw counts, descending: the combined
  field used for the bubble spot.

**Multi-flight events (A1, A2)** (Kevin's rule 2026-12-17). A Day 1 flight spot would be its own tournament
(`field: "flight"`: that flight's entries, players left and real stacks, and a standard payout ladder of the prize
pool that flight collected, paying the share of the flight that makes Day 2 or is paid on Day 1; the ladder and its
scaling recorded in the spot). This holds even when making Day 2 is not a cash (e.g. the WPT World Championship): the flight is still
modelled as its own tournament with a standard ladder of its collected prize pool. From Day 2 on, all flights are one field (`field: "combined"`): entries = all flights,
players left = the combined count, field stacks = the union of the flights' bagged or current stacks, and the real
combined prize pool and payout ladder (whose bubble may come later, on Day 2 or 3). Every spot here is Day 2 or later, so a1/a2 spots are `"combined"` (none is a
`"flight"` spot); b is one field (`"single"`).

**Real money bubble, per event** (Kevin: it can fall on Day 1 or later; taken from each event's results, never
assumed): A1 bubbled on **Day 2**, each Day 2 flight on its own (Day 2a at 234 left in L17, Day 2b at 204 left in
L18); A2 bubbled on **Day 1**, each of the five flights at the end of its own Day 1 (~15% paid per flight); B (online,
one field) bubbled at 112 left on its only day. Each spot records `vs_real_bubble` (before / at / after the real
bubble) and each tournament `real_bubble` (day and detail): `a1_bubble_441` is at the combined field's bubble (which
never happened as such), every other spot is after the real bubble, in the money.

## Tournaments

### A1. 2025 WSOP Paradise Event #11, $25,000 Super Main Event (Atlantis, December 2025)
- 2,891 entries x $25,000 = $72,275,000; 436 paid. Start stack 500,000 (total 1,445,500,000 chips).
- **Payouts** (PokerNews `payouts.htm`, 436 rows): 1 $10M, 2 $6M, 3 $4M, 4 $3M, 5 $2.35M, 6 $1.8M, 7 $1.4M,
  8 $1.1M, 9 $850K, 10-11 $665,875, 12-15 $520K, 16-23 $415K, 24-31 $335K, 32-39 $270K, 40-47 $220K, 48-55 $180K,
  56-63 $150K, 64-71 $125K, 72-79 $107.5K, 80-99 $92.5K, 100-144 $80K, 145-202 $70K, 203-241 $60K, 242-286 $55K,
  287-434 $50K, 435-436 $25K (the chopped Day 2b bubble). **Sum $70,106,750 = 97.0% of the gross**; a 3% withholding
  is likely but not stated. ICM uses the published ladder.
- **Structure** (level labels on PokerNews posts): 60-minute levels (90 from Day 4); BB ante = 1 BB at every level.
  L17 40k/80k/80k, L21 100k/200k/200k, L31 1M/2M/2M, L34 2M/4M/4M. Official structure sheet not found (wsop.com
  now shows only 2026); the BB-ante posting order is not stated: TDA RP-11 blind-first assumed. PokerNews labels
  L13 and L14 both 20k/40k (unverified; not used).
- **Table size**: 8-handed from Day 2 (Day 2a tables of 7; Day 2b 7-8), Day 3 and Day 4 seat draws 8 per table,
  final two tables 7 + 8, **unofficial FT redraw 9-handed**, official FT 8.
- **Two Day 2 flights with their own bubbles**: Day 2a paid 233 (bubble at 234 left, L17 40k/80k), Day 2b paid 202
  (bubble at 204 left, L18 50k/100k). Day 3 started with all 202 survivors in the money. So there never was a
  single-field bubble with 441 left, and no full chip count was published at either flight bubble.

### A2. 2026 WSOP Paradise Event #4, $10,000 GGMillion$ NLH Championship (Baha Mar, 2026-12-05 to 12-10)
- 1,866 entries (unlimited re-entry); $20,000,000 guaranteed (overlay ~$2.27M); 281 paid; start 100,000 (186.6M
  chips; PokerNews end totals 186.4M).
- **Payouts** (PokerNews `payouts.htm` / `chips.879519.htm`): 1 $2.7M, 2 $1.8M, 3 $1.3M, 4 $950K, 5 $700K, 6 $525K,
  7 $400K, 8 $305K, 9 $240K, 10-11 $184,250, 12-15 $144K, 16-23 $115K, 24-31 $95K, 32-39 $78K, 40-47 $64.5K,
  48-55 $54.5K, 56-63 $46K, 64-71 $40K, 72-79 $35K, 80-99 $31K, 100-126 $27.5K, 127-153 $25K, 154-189 $23K,
  190-281 $22K. **Sum $18,978,000** (+ one extra $22K min cash for a player who bagged two flights = $19.0M); the
  $1M gap to $20M is unexplained (one commentator: a 5% fee). ICM uses the published 281 places.
- **Structure**: Days 2-4 60-minute levels, BB ante = 1 BB: L17 10k/20k ... L20 20k/40k, L24 50k/100k, L31
  250k/500k, L34 500k/1M. Levels 1-16 and the posting order not found (blind first assumed).
- **Format**: five Day 1 flights each bagged ~15% straight into the money, so there was **no field-wide bubble**;
  281 started Day 2. 8-handed late (24-left redraw 3 x 8, final two tables 2 x 8); FT 8.
- No full count at 9-10 left; the 16-left list sums 9.3M short (stale), so no A2 FT-bubble spot.

### B. CoinPoker PGT Side T11 Mini Final Cut 6-Max (2026-11-15, online)
- 717 entries, 112 paid, start 100,000 (71.7M chips). Payouts as saved in poker-coach
  (`reports/pub/catalog_icm3bp_bb_btn_30.json`, from VAULT): 1 $1,282, 2 $921.28, 3 $662.03, 4 $476.29, 5 $343.30,
  6 $248.07, 7 $179.80, 8-9 $130.79, 10-11 $95.94, 12-13 $71.06, 14-20 $53.19, 21-27 $41.50, 28-34 $33.84,
  35-41 $30.15, 42-55 $27.28, 56-69 $25.05, 70-83 $23.31, 84-97 $21.97, 98-112 $20.92 (sum $7,499.45).
- **Ante: every player posts BB/6** (screen reads in hand-vault's CoinPoker fixtures of this exact event: L4
  800/1,600 (270), L6 1,200/2,400 (400), L7 1,400/2,800 (470), L23 15K/30K (5K); `read.test.ts` 17.5K/35K (5.85K)).
  The earlier note "0.167bb" is this ratio. Levels about 8 minutes (screen timers).
- **No public data**: CoinPoker's pages refuse automated reads (HTTP 403), no results or structure page exists, and
  the event is only in the client lobby. The first build (phase 1) could not open VAULT and estimated B. **Second
  build (2026-12-17, Kevin's approval to read VAULT read-only): B is now taken from three real VAULT hands of
  tournament 2568953** (Kevin played to the end of this event, 384 hands saved, down to heads-up):
  `sqlite3 'file:<hand-vault.db>?immutable=1'` (`hands.data` JSON: level, players left, every seat's stack before
  posting, names, button). Real levels seen: L24 17.5K/35K (5,850), L27 30K/60K (10K), L36 150K/300K (50K, 8 and 6
  left), L43 500K/1M (167.5K, 3 left). Chips in play 72,504,000 at 6 left vs 717 x 100,000 = 71.7M in VAULT's
  tournament row (804,000 more: about 8 more starting stacks; entries may be ~725, 717 kept); 72,502,500 at 3 left.

## How each spot was built

Rules for all: stacks in chips before posting; action order first-to-act ... BTN, SB, BB; the real button seat was
never published, so the button is put on the highest seat (SB = seat 1, BB = seat 2); payouts for ICM = the first
`players_left` places; average = (table + other stacks) / players left.

| Spot | Real data used | Estimated / constructed |
|---|---|---|
| `a1_bubble_441` | Payouts; L17 = the level the Day 2a bubble burst in; the union of both flights' real Day 2 seat-draw counts (Day 2a 420 stacks `chips.794678` + `chips.794675`, Day 2b 312 stacks `chips.795446`, all at L11) | **Combined field** (Day 2 on, Kevin's rule): the bubble = paid + 5 = 441 of the combined field. The flights really bubbled separately (Day 2a at 234 left, Day 2b at 204) with no published count, so the 441 stacks are the 732 real flight stacks resampled at 441 quantiles and scaled to 1,445,500,000 chips (41.0bb average); table = 8 of them at evenly spaced ranks, others = the remaining 433 |
| `a1_itm_202` | Day 3 seat draw (`chips.795614`, 202 left, all in the money, fresh L21 100k/200k/200k): table T101 and the other 194 real stacks | none (published total 1,451,870,000, used as is) |
| `a1_ladder_24` | Day 4 seat draw (`chips.795990`, 24 left, L31 1M/2M/2M): table T133, others T134 + T135 | none |
| `a1_ftbubble_9` | 9-handed unofficial FT redraw (`chips.796101`, L34 2M/4M/4M) | none |
| `a1_ft_8` | Official FT seat draw (`chips.796120`, L34) | none |
| `a2_mid_137` | 137-left count after dinner on Day 2 (`chips.879559`, L20 20k/40k/40k, total 186,152,000) | No seat lists at that point: table = 8 mid-quantile stacks of the real 137, others = the remaining 129 real stacks |
| `a2_ft_8` | FT seat draw (`chips.879911`, L31 250k/500k/500k, total 186,425,000) | none |
| `b_mid_40` | VAULT hand cp-1794796206 (02:30:06 UTC, **39 left**: no hand was dealt at exactly 40; 41 left = a 4-handed table, 39 = the first full 5-max table), L27 30K/60K, ante 10K from each, button seat 3: SB Kevin (gtofinance) 3,985,600 / BB berylsteinbach 849,400 / HJ DeeBlade 1,579,000 / CO Patrik10 1,046,200 / BTN BobRossDad 1,009,600 | The 34 other stacks (shape of A2's real 137-left counts scaled to the remaining 64.03M chips) |
| `b_ft_6` | VAULT hand cp-1794801634 (04:00:34 UTC, **6 left**, the first 6-handed hand), L36 150K/300K, ante 50K, button seat 3: LJ FlaustreJulia 17,399,000 / HJ PRPirate420 6,839,000 / CO pokertrader 14,549,000 / BTN ls16 20,930,000 / SB fickle820933677 6,335,000 / BB Kevin 6,452,000 | none |
| `b_3h` | VAULT hand cp-1794805462 (05:04:22 UTC, **3 left**, the first 3-handed hand), L43 500K/1M, ante 167.5K, button seat 1: BTN pokertrader 41,697,500 / SB Kevin 10,417,500 / BB FlaustreJulia 20,387,500 | none |

Spot table (bb, action order):

| Spot | Left | Blinds / ante | Avg | Table |
|---|---|---|---|---|
| a1_bubble_441 | 441 | 40k/80k + BB ante 80k | 41.0 | U8 92.2 U7 10.0 LJ 38.8 HJ 16.3 CO 65.0 BTN 30.2 SB 47.3 BB 23.8 |
| a1_itm_202 | 202 | 100k/200k + 200k | 35.9 | U8 16.4 U7 41.2 LJ 104.8 HJ 65.5 CO 16.6 BTN 48.2 SB 14.5 BB 24.0 |
| a1_ladder_24 | 24 | 1M/2M + 2M | 30.1 | U8 44.0 U7 35.0 LJ 31.3 HJ 57.7 CO 31.6 BTN 16.6 SB 8.2 BB 16.2 |
| a1_ftbubble_9 | 9 | 2M/4M + 4M | 40.2 | U9 16.9 U8 91.9 U7 4.2 LJ 49.6 HJ 13.2 CO 33.6 BTN 91.4 SB 24.0 BB 36.9 |
| a1_ft_8 | 8 | 2M/4M + 4M | 45.2 | U8 41.2 U7 141.8 LJ 37.5 HJ 32.6 CO 8.2 BTN 28.6 SB 52.8 BB 19.0 |
| a2_mid_137 | 137 | 20k/40k + 40k | 34.0 | U8 72.5 U7 10.2 LJ 33.1 HJ 15.5 CO 52.9 BTN 25.5 SB 41.8 BB 20.0 |
| a2_ft_8 | 8 | 250k/500k + 500k | 46.6 | U8 49.4 U7 8.5 LJ 47.4 HJ 7.2 CO 73.0 BTN 123.0 SB 40.5 BB 23.8 |
| b_mid_40 | 39 | 30K/60K, 10K each | 31.0 | HJ 26.3 CO 17.4 BTN 16.8 SB 66.4 (Kevin) BB 14.2 |
| b_ft_6 | 6 | 150K/300K, 50K each | 40.3 | LJ 58.0 HJ 22.8 CO 48.5 BTN 69.8 SB 21.1 BB 21.5 (Kevin) |
| b_3h | 3 | 500K/1M, 167.5K each | 24.2 | BTN 41.7 SB 10.4 (Kevin) BB 20.4 |

Earlier (estimated) B rows, replaced 2026-12-17: b_mid_40 40 left 17.5K/35K (5.85K) avg 51.2bb LJ 30.1 HJ 69.6 CO 64.3
BTN 20.4 SB 5.0 BB 107.2; b_ft_6 110K/220K (36,667) avg 54.3bb LJ 52.7 HJ 107.7 CO 79.0 BTN 41.6 SB 23.6 BB 21.3;
b_3h 110K/220K avg 108.6bb BTN 225.4 SB 76.9 BB 23.6.

**GTOW inputs changed for the three B spots** (so their `gtow` blocks, solved on the old inputs, are `stale: true`; the
reason is in each spot's `gtow.stale_reason`; GTOW was not re-run): `b_mid_40`: table size 6 -> 5 (positions
UTG/HJ/CO/BTN/SB/BB -> HJ/CO/BTN/SB/BB, 5-handed GTOW names assumed), all stacks, blinds 17.5K/35K -> 30K/60K, ante
0.1671 -> 0.1667bb, players left 40 -> 39 (payout levels, prize pool 5,788.96 -> 5,758.81), average 51.2 -> 31.0bb,
the 34 other stacks (bb); `b_ft_6`: all six stacks, BB 220K -> 300K (ante 36,667 -> 50K, same 0.1667bb), average
54.3 -> 40.3bb; `b_3h`: all three stacks, BB 220K -> 1M (ante 0.1667 -> 0.1675bb), average 108.6 -> 24.2bb. Unchanged:
entrants 717, payouts, ICM model, players left at 6 and 3. The Ks7d2c postflop of `b_ft_6` is stale too.

Sources (all fetched 2026-12-17):
- A1: https://www.pokernews.com/tours/world-series-of-poker-paradise/2025-wsop-paradise/event-11-25000-super-main-event/
  (`payouts.htm`, `chips.794678.htm`, `chips.794675.htm`, `chips.795614.htm`, `chips.795990.htm`, `chips.796099.htm`,
  `chips.796101.htm`, `chips.796120.htm`, day pages `day1a/` ... `day4/`).
- A2: https://www.pokernews.com/tours/world-series-of-poker-paradise/2026-wsop-paradise/event-4-10000-ggmillions/
  (`payouts.htm`, `chips.878687.htm`, `chips.879519.htm`, `chips.879559.htm`, `chips.879911.htm`, `chips.879990.htm`,
  `chips.880388.htm`); overlay: https://www.pokerlistings.com/news/wsop-paradise-ggmillions-overlay-misses-guarantee
- B: VAULT hand-vault.db (read-only; tournament 2568953, hands cp-1794796206, cp-1794801634, cp-1794805462, and
  cp-1794800851 for the 8-left level); earlier build: `hand-vault/tests/fixtures/coinpoker/sixmax-*.ocr.json`,
  `poker-coach/reports/pub/catalog_icm3bp_bb_btn_30.json`, `poker-coach/player/sims.md`.

## GTOW limits

- ICM field: at most 4,096 entrants (Kevin, 2026-12-17); every spot here is under it (largest 2,891).

## Payout ladders used

Every spot uses the event's **real published ladder** (`payout_ladder_used` in each spot): A1 PokerNews 436 places,
A2 PokerNews 281 places, B the CoinPoker lobby ladder (via VAULT). Kevin's default when a real ladder is missing
(Day 1 flight spots, events without results): a standard ladder paying 12.5% of the field (15% for WSOP events); not
needed here. `inputs_exact` in each spot says whether entries and players left are exact (all entries are; players
left are real counts for every A1/A2 spot except the modelled `a1_bubble_441`; B's are chosen stages).

## Phase 2: GTOW custom ICM solves (collected 2026-12-17)

One GTOW tab (Claude in Chrome, Kevin's session, GW 2.36), closed at the end. **17 GTOW runs** in all (11 preflop
trees: the 10 spots + a first test of `b_3h`; 3 postflop trees + 3 flop solves), far under the 260/hour cap; reads in
library mode, no HTTP 429.

- Tool: `gtow_icm.js` (GICM, the ICM variant of `poker-coach/tools/gtow_ref.js`: same per-hand-by-name format and
  rebuilt-totals check, for custom ICM trees at 9/8/6/3-handed). Per spot: `GW.build({stacks, ante, icm: {left,
  others, payouts, entrants}})` with exactly the phase-1 inputs (the real or sampled other stacks sent as a list, not
  an average); live events: BB-ante patch (only the BB posts 1bb, `ante_distribution_method: BB_ANTE`); CoinPoker:
  per-player ante 0.1671bb. Root checked: stacks behind = stack - blind - ante (e.g. `a1_ft_8` BB 19.0 -> 17.0
  behind + 1 in; `b_mid_40` BB 107.2 -> 106.033), pot 2.5bb (live) / 2.502bb (6 x 0.167 + 1.5) / 2.001bb (3-handed).
- Raw dumps: `gtow_icm_dump_2026-12-17.json` (preflop) and `gtow_icm_post_2026-12-17.json` (postflop);
  `merge_gtow.sn` writes them into each spot's `gtow` block (re-run after `build_spots.sn`).
- Read per spot: every seat's RFI; SB and BB vs every open size used (>= 0.5%) including open-jams; BB vs SB limp.
  7 to 27 nodes per spot, 211 in all. Every node passed the checks (grid order, AA never folds, landmark hands by
  name and index, the 169 cells' range-weighted totals rebuilt within 1.5 points of GTOW's node totals).
- Postflop (3 spots, `gtow.postflop`): the ICM SRP BTN open vs BB call on **Ks7d2c**, `a1_ft_8` (BTN 2bb), `a2_ft_8`
  (BTN 2.1bb), `b_ft_6` (BTN 2bb); tree = GW.postTree with ICM (the folded players' stacks appended to the field:
  checked others + 2 = players left), FIXED flop menu b18 b33 b55 b80 b100 b150 + all-in, `GW.check` format mtt / ICM
  true. Saved: the BB root and the BTN after a check: action frequencies, sizes used, hand classes / draw classes /
  equity buckets (combos per action), and per 169 class each player's EV, EQ and EQR (range-weighted).

| Spot | GTOW solution | Nodes | RFI (% of the time, not folding) |
|---|---|---|---|
| a1_bubble_441 | 517de716 | 23 | U8 34 U7 6 LJ 26 HJ 10 CO 61 BTN 38 SB 100 |
| a1_itm_202 | ea098c5d | 23 | U8 16 U7 18 LJ 22 HJ 25 CO 29 BTN 40 SB 88 |
| a1_ladder_24 | acb009e4 | 25 | U8 18 U7 20 LJ 22 HJ 28 CO 35 BTN 42 SB 70 |
| a1_ftbubble_9 | 7dd2f2ee | 27 | U9 11 U8 28 U7 24 LJ 22 HJ 15 CO 25 BTN 73 SB 77 |
| a1_ft_8 | 651ee583 | 24 | U8 16 U7 37 LJ 23 HJ 26 CO 30 BTN 35 SB 90 |
| a2_mid_137 | d3d0799e | 26 | U8 18 U7 18 LJ 23 HJ 22 CO 36 BTN 39 SB 91 |
| a2_ft_8 | 1e16c3a8 | 26 | U8 15 U7 14 LJ 18 HJ 23 CO 36 BTN 79 SB 95 |
| b_mid_40 (stale) | d2e0c690 | 14 | LJ 22 HJ 27 CO 34 BTN 41 SB 77 |
| b_ft_6 (stale) | d9e6572e | 16 | LJ 19 HJ 40 CO 44 BTN 42 SB 88 |
| b_3h (stale) | f0de3e9e | 7 | BTN 63 SB 83 |

(SB RFI includes limps. Full ids, URLs and inputs as entered are in each spot's `gtow` block.)

### What GTOW exposes about its ICM / field model

- The payload's `tournament_data`: `players_remaining`, `average_stack`, `stacks` (the other tables' stacks: GTOW
  takes an explicit list, which is what we sent), `stacks_distribution_type: "LogNormal"` and
  `lognormal_deviation` (what GTOW's own editor uses to generate the field when no list is given), and
  `tournament_structure` (`total_entrants`, `prize_pool` = the sum of the payout levels sent, one level per place
  left). Which ICM formula GTOW applies over table + field is not stated in the data (not checked in its docs).
- Per player at every node, `tournament_evs_converter`: `dollar_ev`, `tournament_equity` and `table_equity`, each
  `{slope, intercept}` in the node's EV (bb). Checked on all final-table spots: `dollar_ev` at the player's EV is
  the $ ICM equity **above the guaranteed prize** (it sums to the prize pool left minus players left x the last
  place's prize: `a1_ft_8` $20,850,828 = $29,650,000 - 8 x $1,100,000; `b_3h` $879 = $2,865.31 - 3 x $662.03),
  and `tournament_equity` is the share of that amount (sums to 1.0000). `merge_gtow.sn` stores each seat's
  `icm_dollar_equity` (that + the guarantee) and `icm_share_above_min` at the root.
- EVs (`ev`, `hand_ev`, `node_ev`, `total_ev`) are in GTOW's ICM EV unit (bb-equivalent, via that converter).
  Preflop `hand_eqs` / `hand_eqrs` are 0 (as in ChipEV, see `results/gtow_reference_2026-12-17/`); postflop they are
  filled.

### GTOW limits met

- ICM field: at most 4,096 entrants (Kevin); the largest here is 2,891, so no field was cut.
- No other limit was hit: a 441-left field with 433 explicit other stacks and a 436-place ladder solved in ~1 min;
  the 3-handed tree with a per-player ante (0.5bb of antes) solved; a 9-handed tree with a 4.2bb stack solved.
- GW.build sends a payout level only for places that pay, so at 441 left GTOW got 436 levels with 441 players.
