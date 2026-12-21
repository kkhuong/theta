# What the free PHH hand-history dataset teaches (2026-12-16)

Data: the PHH dataset v2 zip (University of Toronto, Kim 2024; MIT; cite arXiv 2312.11753 when used), unzipped to
`~/Code/.data/phh/v2/unzipped/` (outside the repository). **Every hand was read** (full passes, no sampling):

| Folder | What it is | Files | Hands read | Hands used |
|---|---|---|---|---|
| `data/pluribus/` | All 10,000 hands Pluribus played in the 5 humans + 1 AI match (Brown & Sandholm, Science 2019): 6-max NLHE, blinds 50/100, every stack 10,000 (100bb) reset each hand, **no ante, no rake, all 6 players' hole cards known** (folded hands too) | 10,000 `.phh` | 10,000 | 10,000 |
| `data/handhq/` | HandHQ online cash NLHE, 1-23 July 2009, 6 sites (PS, FTP, IPN = iPoker, ONG = Ongame, PTY = PartyPoker, ABS = Absolute), 25NL-1000NL, players obfuscated, hole cards only when shown | 21,782 `.phhs` (about 1,000 hands each) | 21,606,087 | 18,035,922 |
| `data/wsop/2023/43/5/` | 2023 WSOP Event #43, $50,000 Poker Players Championship, Day 5: 83 hands of 10 variants (only 11 NLHE hands; BB ante), all cards known | 83 `.phh` | 83 | read and checked only (too few) |
| `data/*.phh` | 5 famous single hands (Dwan-Ivey 2009 Full Tilt Million Dollar Cash Game NLHE, Antonius-Blom 2009 PLO, Arieh-Yockey 2019 2-7 triple draw, Phua-Xuan 2019 Triton short deck, the Wikipedia fixed-limit example) | 5 | 5 | read and checked only |

HandHQ hands skipped (all counted): 3,054,696 heads-up (the PHH heads-up blind order, below), 466,974 with an extra
blind or straddle posted, 48,495 with only one blind posted (no small blind). Nothing failed to parse. The zip was
checked (31,870 files + 153 folders = 32,023 entries, 16,313,845,773 bytes, CRC test clean) and moved to the Trash
(`~/.Trash/poker-hand-histories.zip`). The Pluribus copy in the zip is byte-identical to `~/Code/.data/phh/repo`.

Labels: numbers from these files are [PHH Pluribus] or [PHH HandHQ]; "Pluribus" is not theory (it is one strong bot
on 10,000 hands, with no rake), so where it is used as a reference it is called "equilibrium-like".

## Findings first

Sizes: preflop as the total "to" in bb; postflop bNN = NN% of the pot. Frequencies are "X% of the time".

1. **Pluribus's raw result is negative: -7.1bb/100 over its 10,000 hands (standard error 8.8bb/100); after replacing
   the 92 all-in pots by their equity, -1.7bb/100.** The five-pro pool made +1.4bb/100 (raw). Raw chips cannot show
   who was better at this sample size; the paper's AIVAT-corrected win (about +4.8bb/100 [Unverified: from memory of
   the paper, not re-read]) is the real measure. Per seat, Pluribus lost 67.7bb/100 in the BB (n=1,653 hands) and won
   26.8bb/100 on the BTN (n=1,692).
2. **Pluribus opens small and wide-ish:** first in it raises from the LJ 18.3% of the time (n=1,663), HJ 24.0%
   (n=1,331), CO 30.6% (n=1,074), BTN 42.4% (n=747); LJ opens are to 2bb 58% of the time, to 2.25bb 26%; BTN opens to
   2.25bb 39%, 2.5bb 32%, 2bb 24%. It never open-limps outside the SB (2 LJ limps in 1,663, both with AKo/JJ).
3. **Pluribus's SB plays a three-way strategy first in:** raise 32.6%, limp 29.0%, fold 38.3% of the time (n=420);
   raises to 2-3bb. Against opens its SB flats 10.6-13.8% of the time (humans 5.6-8.6%).
4. **Pluribus's BB defence:** vs a BTN open (no callers) fold 38.9% / call 49.4% / 3-bet 11.7% of the time (n=257); vs
   CO 48.2 / 43.2 / 8.6 (n=220); vs HJ 55.9 / 38.8 / 5.3 (n=170); vs LJ 63.1 / 35.1 / 1.8 (n=168); vs SB 36.7 / 46.3 /
   17.0 (n=147). Blind 3-bets are big (median 5.0x the open, about 11-13.5bb); in-position 3-bets 3.3x (6.75-8.25bb);
   4-bets 2.5-2.9x the 3-bet (about 20-24bb); none of its 4-bets was all-in.
5. **Pluribus postflop uses a few fixed sizes:** flop bets are b50 67%, b100 19%, b25 9%, b200 5% of the time (n=570
   bets); turn b50 36%, **b25 32%**, b100 16%, b150-b200 14%; river b50 45%, b75 16%, b100 16%, b150-b300 18%.
   It c-bets SRP heads-up in position 57.2% of the time (n=479) but **out of position only 34.9%** (n=126), 3-bet pots
   74.4% (n=125), multiway 26.5% (n=83).
6. **Pluribus leads the turn 11.1% of the time** (n=162 chances; 89% of those leads are b25), flop 2.1% (n=612),
   river 2.3% (n=88). It check-raises the flop 9.3% (n=387), turn 5.6% (n=196), river 13.6% (n=125) of the time.
7. **With all cards known, Pluribus's river bets are 29% air** (no pair, n=262 bets), its river overbets 33% air
   (n=49); its river calls had air only 3.8% of the time (n=105). The pros in the same games bet river air 26% of the
   time (n=1,423).
8. **The 2009 pool opens much tighter than Pluribus and tightens less with stakes than you would think:** 6-max BTN
   first-in raise 26.5% of the time at 25NL → 39.4% at 1000NL (Pluribus 42.4%), LJ 12.7% → 16.8% (Pluribus 18.3%);
   open-limps 12-13% of the time at 25-50NL, 3-4% at 1000NL; opens to 3bb (median) at every stake.
9. **The pool's biggest preflop leak is the BB folding to steals:** 6-max BB folds 71.9% of the time to a CO/BTN/SB
   open at 25NL and still 68.2% at 1000NL (n = millions); Pluribus folds 41.7% in the same spots (n=624; it faces
   2.25bb opens, the pool 3bb, and the pool pays rake). The SB folds 78-80% of the time to CO/BTN opens at every stake.
   On Absolute's ante tables (0.25bb ante each) the BB still folds 68.8% of the time (n=94,269 hands): **the ante did
   not widen the pool's BB defence**, though steals rose from 25.6% to 32.0% of the time.
10. **The pool over-c-bets out of position and barely reacts to texture:** flop c-bet SRP heads-up 67-71% of the time
    in position AND 67-68% out of position at every stake (Pluribus 57% / 35%); by texture the pool ranges 60-74%,
    Pluribus 33-77%.
11. **The pool over-folds to big bets, more so on the river:** facing one bet heads-up, river folds go 33-35% of the
    time vs b<40, 54% vs b40-60, 59-61% vs b60-85, 67-69% vs b85-110, **72-78% vs overbets** (6-max, n=21,000-170,000
    per cell, all stakes). A pure bluff breaks even at $\frac{b}{p+b}$ folds (50% at b100, 60% at b150): big river
    bluffs printed against this pool at every stake.
12. **The pool under-bluffs the river, most with big sizes:** among river bets that were called (the bettor's hand is
    then shown), air was 15% (25-50NL) → 19% (400-1000NL) of all bets; with b55-100 17-21%; with overbets 14-19% while
    40-48% were straights or better (n=7,845-433,960). A balanced polar river range has $\frac{b}{p+2b}$ bluffs
    (30% at b75, 37.5% at b150).
13. **River check-raises are value:** when a river check-raise was called, the raiser showed air 6-7% of the time and
    a straight or better 52-54% (n=20,260 shown, all stakes). The pool check-raises the river only 3.8-5.2% of the
    time.
14. **Flop donk-bets fall with stakes:** 18.5% of the time at 25NL → 9.7% at 1000NL (SRP heads-up), vs Pluribus 2.1%.
15. **Who wins (PartyPoker and Ongame, the only sites whose files give results; after rake):** regulars (VPIP 15-28%,
    PFR/VPIP > 0.65) made +1.7 to +3.4bb/100 at 400-1000NL (except Ongame 1000NL, -0.7) and -1.3bb/100 at
    PartyPoker 25NL; loose-passive players -6.7 to
    -17.4bb/100; VPIP 40%+ players -10.2 to -28.4bb/100 (n = 26,000-2.6 million hands per cell).
16. **Bunching, measured (Pluribus, all folds known):** hands folded first-in hold aces 0.41-0.61x as often as random
    and broadways 0.73-0.81x; the remaining cards then hold 3.2% more aces than random after 2 folds, 5.5% after 3
    (folded to the BTN), 9.4% after 4 (to the SB), 14.1% after 5 (to the BB) (n=1,058-1,950 hands each).

## 1. Pluribus: the full-information strategy

All tables: `tables/pluribus_*.csv` (script `scripts/pluribus.py`, `pluribus_extra.py`). Each human pro is in
`pluribus_players.csv`; "Humans" pools the five human seats of each hand (50,000 player-hands).

### Pluribus vs the pros, same hands

| stat | Pluribus | Humans | stat | Pluribus | Humans |
|---|---|---|---|---|---|
| VPIP | 26.4 | 26.3 | flop c-bet (any pot) | 53.7 | 51.9 |
| PFR | 17.7 | 17.5 | fold to flop c-bet | 45.0 | 46.2 |
| 3-bet | 7.2 | 8.0 | flop check-raise | 9.3 | 10.4 |
| fold to 3-bet | 52.2 | 47.9 | postflop AF (bets+raises / calls) | 2.33 | 2.25 |
| steal (CO/BTN/SB raise first in) | 34.9 | 35.1 | WTSD (of flops seen) | 30.6 | 30.1 |
| open-limp (first in, any seat) | 2.4 | 2.2 | W$SD | 47.6 | 50.7 |
| bb/100 raw | -7.09 | +1.42 | bb/100 all-in adjusted | -1.66 | +0.33 |

The aggregate HUD numbers are nearly identical: the differences are in the shape (sizes, SB limps and flats, OOP
c-bets, turn leads), not in the volume.

### Preflop nodes (Pluribus; humans in brackets; n = Pluribus decisions)

| node | n | fold | call / limp | raise | median raise to |
|---|---|---|---|---|---|
| RFI LJ | 1,663 | 81.5 (81.9) | 0.1 (0.3) | 18.3 (17.8) | 2.0bb (2.25) |
| RFI HJ | 1,331 | 76.0 (78.9) | 0 (0.2) | 24.0 (20.8) | 2.12bb (2.25) |
| RFI CO | 1,074 | 69.4 (69.7) | 0 (0.1) | 30.6 (30.3) | 2.25bb (2.25) |
| RFI BTN | 747 | 57.6 (56.6) | 0 (0) | 42.4 (43.4) | 2.25bb (2.25) |
| RFI SB | 420 | 38.3 (42.4) | 29.0 (24.9) | 32.6 (32.7) | 2.5bb (3.0) |
| BB vs BTN open | 257 | 38.9 (38.1) | 49.4 (49.6) | 11.7 (12.4) | 13.5bb (11.0) |
| BB vs CO open | 220 | 48.2 (44.3) | 43.2 (49.1) | 8.6 (6.6) | 12.25bb |
| BB vs HJ open | 170 | 55.9 (47.8) | 38.8 (47.8) | 5.3 (4.5) | 11bb |
| BB vs LJ open | 168 | 63.1 (55.6) | 35.1 (41.2) | 1.8 (3.2) | 12.25bb |
| BB vs SB open | 147 | 36.7 (26.1) | 46.3 (60.3) | 17.0 (13.7) | 9bb |
| SB vs BTN open | 374 | 74.9 (79.7) | 13.6 (5.6) | 11.5 (14.7) | 11.3bb |
| SB vs CO open | 247 | 80.2 (80.7) | 13.8 (6.9) | 6.1 (12.4) | 10.5bb |
| BTN vs CO open | 358 | 81.8 | 10.9 | 7.3 | 7.5bb |
| BB vs limp(s) | 101 | - | 57.4 check | 42.6 iso | 3.0bb |
| opener vs 3-bet (any) | 320 | 52.2 (47.9) | 35.3 (39.1) | 12.5 (12.2) | 21.75bb |
| facing a 4-bet | 69 | 46.4 (44.0) | 49.3 (36.3) | 4.3 (19.6, mostly all-in) | - |
| cold vs a 3-bet | 425 | 96.9 (94.6) | 0.2 (1.7) | 2.8 (3.6) | - |

Sample note: each node has 147-1,663 decisions, so a node frequency is good to about ±2-4 points, but a single hand
class in a node is seen only 1-15 times (BB vs BTN: 257 decisions spread over 169 classes). Per-class rows with their
n are in `tables/pluribus_preflop_by_class.csv`; use the hand groups below for conclusions.

**By hand group** (theta's groups; % of the time; n = decisions), `tables/pluribus_preflop_by_group.csv`:

| node | pairs | suited A | offsuit A | suited broadway | offsuit broadway | suited connectors | other suited | other offsuit |
|---|---|---|---|---|---|---|---|---|
| BTN RFI raise | 100 (102) | 100 (48) | 88 (152) | 100 (20) | 100 (88) | 71 (76) | 51 (212) | 10 (796) |
| CO RFI raise | 100 (106) | 100 (88) | 59 (218) | 100 (60) | 100 (122) | 52 (100) | 37 (272) | 0.2 (1,182) |
| LJ RFI raise | 82 (176) | 100 (132) | 33 (362) | 100 (62) | 35 (182) | 25 (166) | 11 (428) | 0 (1,818) |
| SB RFI raise / limp | 61 / 39 (66) | 75 / 25 (32) | 60 / 40 (100) | 100 / 0 (16) | 42 / 58 (38) | 44 / 44 (18) | 42 / 42 (110) | 14 / 20 (460) |
| BB vs BTN: 3-bet / call | 47 / 53 (17) | 30 / 70 (10) | 27 / 70 (30) | 25 / 63 (8) | 20 / 80 (20) | 25 / 75 (8) | 0 / 97 (32) | 2 / 24 (132) |
| SB vs BTN: 3-bet / call | 52 / 48 (29) | 17 / 83 (18) | 10 / 17 (42) | 80 / 20 (10) | 29 / 29 (14) | 30 / 30 (20) | 6 / 6 (47) | 0 / 0 (194) |
| opener vs 3-bet: 4-bet / call | 22 / 66 (65) | 12 / 60 (43) | 23 / 11 (57) | 15 / 75 (20) | 6 / 8 (50) | 4 / 52 (27) | 2 / 12 (41) | 0 / 0 (17) |

Shapes worth knowing: the BB defends almost every other-suited hand vs the BTN (97% call) but only 24% of
other-offsuit hands; Pluribus's SB vs BTN folds most offsuit hands (offsuit aces 74%, other offsuit 100%) and flats suited aces (83%) and
pairs (48%);
facing a 3-bet it continues with pairs and suited hands and folds offsuit broadways 86% of the time.

### Postflop (Pluribus; humans in brackets)

| spot | n | bet / raise % of the time | usual size |
|---|---|---|---|
| flop c-bet SRP heads-up IP | 479 | 57.2 (57.1) | b50 |
| flop c-bet SRP heads-up OOP | 126 | 34.9 (36.6) | b50 |
| flop c-bet 3-bet pot heads-up | 125 | 74.4 (62.6) | b50 |
| flop c-bet multiway SRP | 83 | 26.5 (28.4) | b50 |
| turn c-bet (after betting the flop) | 263 | 42.6 (48.4) | b100 median |
| river c-bet (after betting the turn) | 152 | 49.3 (59.2) | b75 |
| first to bet on a checked street (stab) flop / turn / river | 279 / 680 / 482 | 39.1 / 34.6 / 38.4 (36.2 / 32.5 / 36.2) | b50 |
| donk-lead into the last aggressor flop / turn / river | 612 / 162 / 88 | 2.1 / 11.1 / 2.3 (1.0 / 3.1 / 3.9) | b50 / b25 / b55 |
| check-raise flop / turn / river | 387 / 196 / 125 | 9.3 / 5.6 / 13.6 (10.4 / 6.5 / 7.8) | - |
| fold to flop c-bet heads-up SRP, IP / OOP | 47 / 245 | fold 36.2 / 48.2 (34.6 / 47.9) | - |
| overbets (> b100) as a share of bets flop / turn / river | 570 / 365 / 262 | 4.7 / 13.9 / 18.7 (1.6 / 12.4 / 15.9) | b150-b200 |

C-bet by flop texture (SRP heads-up, Pluribus, % of the time; n): A-high 44.7 (76), A-high connected 77.3 (22),
K/Q-high 61.0 (154), J/T-high 56.5 (85), 9-high or lower 52.5 (40), low connected 33.3 (48), paired 41.4 (111),
monotone 53.6 (28) (`pluribus_postflop_nodes.csv`, `cbet_by_texture`; samples 22-154, so ±7-20 points).

Hand strength behind the c-bet (SRP heads-up flop, % of the time bet; `pluribus_bet_by_strength.csv`): two pair
89%, set 81%, air with a flush draw or open-ender 70%, top pair/overpair 60%, air with a gutshot 61%, air 47%, weak
pair 41%. On the river (c-bet node): straight or better 69%, air 55%, weak pair 31%, top pair 25%: polar, with
top pair checking.

## 2. HandHQ 2009: population tendencies

Tables: `tables/handhq_tables.md` (all of them), CSVs `tables/handhq_*.csv` (script `scripts/handhq.py` →
`handhq_report.py`).

### Volume (hands used)

| | 25NL | 50NL | 100NL | 200NL | 400NL | 600NL | 1000NL |
|---|---|---|---|---|---|---|---|
| 6-max | 3,118,865 | 801,911 | 1,395,485 | 1,919,765 | 2,122,227 | 1,015,845 | 1,285,356 |
| full ring | 2,519,632 | 571,668 | 471,864 | 572,460 | 1,203,900 | 473,598 | 465,369 |
| sites | PS, PTY | PS, FTP, ABS | IPN, ABS | PS, IPN, ABS | PS, IPN, ONG, PTY, ABS | all 6 | all 6 |

Plus 97,977 Absolute hands on ante tables (`handhq_volume.csv` per site). Table size: `seat_count` where given (PS,
some FTP), else the highest seat number seen at that table name in the file, else in the hand; ≤ 6 seats = 6-max.

### 6-max, all sites pooled (% of the time; sizes in bb or bNN)

| stat | 25NL | 50NL | 100NL | 200NL | 400NL | 600NL | 1000NL | Pluribus |
|---|---|---|---|---|---|---|---|---|
| VPIP | 27.7 | 28.6 | 25.9 | 25.9 | 25.4 | 26.3 | 25.6 | 26.4 |
| PFR | 12.9 | 13.4 | 15.0 | 15.5 | 16.2 | 16.5 | 17.4 | 17.7 |
| 3-bet | 4.4 | 4.7 | 5.7 | 6.1 | 6.5 | 6.5 | 7.3 | 7.2 |
| fold to 3-bet | 42.8 | 45.3 | 54.8 | 54.8 | 55.3 | 54.5 | 55.9 | 52.2 |
| 4-bet (opener vs 3-bet) | 10.4 | 10.6 | 9.4 | 10.0 | 11.3 | 11.3 | 11.7 | 12.5 |
| steal (CO/BTN/SB) | 22.7 | 24.7 | 27.3 | 28.7 | 30.1 | 30.7 | 32.4 | 34.9 |
| open-limp | 13.5 | 13.2 | 8.4 | 7.3 | 5.8 | 6.0 | 4.2 | 2.4 |
| BB fold to steal | 71.9 | 70.8 | 72.2 | 71.0 | 70.7 | 69.3 | 68.2 | 41.7 |
| BB 3-bet vs steal | 5.3 | 5.7 | 7.9 | 8.5 | 8.9 | 8.7 | 9.9 | 11.9 |
| SB fold to steal (CO/BTN) | 78.8 | 78.0 | 80.2 | 79.8 | 80.1 | 79.6 | 80.1 | 77.0 |
| BTN open to (median) | 3bb | 3bb | 3bb | 3bb | 3bb | 3bb | 3bb | 2.25bb |
| 3-bet size (median, x the open) | 3.3 | 3.3 | 3.5 | 3.5 | 3.5 | 3.5 | 3.5 | 5.0 blinds / 3.3 IP |
| flop c-bet SRP HU IP | 70.7 | 69.7 | 69.0 | 69.4 | 69.9 | 68.9 | 69.9 | 57.2 |
| flop c-bet SRP HU OOP | 68.2 | 67.0 | 67.7 | 67.2 | 68.5 | 67.7 | 66.6 | 34.9 |
| flop c-bet 3-bet pot HU | 75.1 | 74.2 | 49.7 | 55.0 | 61.2 | 66.7 | 62.3 | 74.4 |
| turn c-bet SRP HU | 58.6 | 56.6 | 47.2 | 48.3 | 48.8 | 50.0 | 48.0 | 42.6* |
| fold to flop c-bet SRP HU | 50.1 | 50.3 | 48.6 | 48.5 | 47.3 | 46.8 | 46.2 | 46.3 |
| raise flop c-bet SRP HU | 12.2 | 12.1 | 13.4 | 13.8 | 14.6 | 14.4 | 15.3 | 8.6 |
| fold to turn c-bet SRP HU | 31.2 | 31.9 | 34.9 | 35.8 | 36.5 | 36.8 | 39.1 | 45.8* |
| fold to river c-bet SRP HU | 42.1 | 41.9 | 45.4 | 44.2 | 44.9 | 45.7 | 47.3 | 54.5* |
| flop check-raise SRP HU | 10.3 | 10.2 | 11.8 | 12.1 | 12.8 | 12.7 | 13.6 | 8.2 |
| turn check-raise SRP HU | 10.1 | 10.6 | 9.6 | 9.9 | 10.6 | 10.8 | 10.1 | 5.6* |
| river check-raise SRP HU | 4.6 | 4.4 | 3.8 | 4.5 | 4.5 | 5.0 | 5.2 | 13.6* |
| flop donk SRP HU | 18.5 | 17.0 | 13.4 | 13.2 | 12.0 | 11.6 | 9.7 | 2.1* |
| postflop AF | 2.14 | 2.16 | 2.34 | 2.37 | 2.39 | 2.38 | 2.44 | 2.33 |
| WTSD | 30.2 | 29.3 | 29.4 | 29.8 | 30.8 | 30.1 | 31.1 | 30.6 |
| W$SD | 50.4 | 50.4 | 51.0 | 51.1 | 51.3 | 51.3 | 51.5 | 47.6 |
| bet size flop / turn / river (mean, % pot) | 70/60/73 | 71/62/70 | 75/68/76 | 73/67/74 | 71/67/73 | 70/67/75 | 68/68/77 | median b50/b50/b75 |
| overbets (> b100), share of river bets | 10.0 | 8.7 | 6.9 | 7.4 | 7.3 | 7.4 | 7.7 | 18.7 |

\* Pluribus column marked * is any pot type (its SRP-only samples are under 100). Pluribus BB fold to steal pools its
BB vs CO, BTN and SB opens (n=624); SB fold to steal pools SB vs CO and BTN (n=621).

Full ring follows the same pattern with lower VPIP/PFR at 25-200NL (21/8 at 25NL; 25/16 at 1000NL), BB fold to steal
78% at 25-100NL and 68% at 400-1000NL, more flop donks (20.5% at 25NL) and more c-bets (75% IP at 25NL)
(`handhq_by_stake_FR.csv`). By site (6-max, `handhq_by_site_6max.csv`): Absolute and PokerStars (mostly 25-50NL in
volume) are the loosest and most passive (VPIP 30.1 / 27.3, open-limp 14.0 / 10.5); iPoker c-bets 3-bet pots only
48.6% of the time vs 70-74% elsewhere.

### RFI by position, 6-max (% of the time raise; open-limp in brackets)

| stake | LJ | HJ | CO | BTN | SB | BB vs BTN: call / 3-bet | SB vs BTN: call / 3-bet |
|---|---|---|---|---|---|---|---|
| 25NL | 12.7 (12.2) | 14.8 (12.1) | 19.2 (11.9) | 26.5 (12.2) | 24.0 (25.2) | 21.6 / 5.6 | 16.3 / 5.5 |
| 100NL | 13.6 (8.0) | 16.2 (7.6) | 22.1 (7.1) | 32.0 (6.9) | 30.6 (15.9) | 18.2 / 8.3 | 13.0 / 7.7 |
| 400NL | 15.2 (5.7) | 18.0 (5.3) | 24.4 (4.8) | 36.0 (4.6) | 33.0 (11.4) | 18.6 / 9.6 | 11.8 / 9.1 |
| 1000NL | 16.8 (3.7) | 19.4 (3.3) | 26.6 (2.9) | 39.4 (2.7) | 33.2 (11.9) | 19.4 / 11.1 | 10.6 / 10.5 |
| Pluribus | 18.3 (0.1) | 24.0 (0) | 30.6 (0) | 42.4 (0) | 32.6 (29.0) | 49.4 / 11.7 | 13.6 / 11.5 |

The BB vs BTN gap is the largest single difference in the dataset: the pool calls 18-22% of the time where Pluribus
calls 49% (the pool faces 3bb opens).

### Fold % of the time facing one bet heads-up, by size, 6-max

| street | stakes | < b40 | b40-60 | b60-85 | b85-110 | > b110 | pure-bluff break-even at the bucket's middle |
|---|---|---|---|---|---|---|---|
| flop | 25-50NL | 33.0 | 50.1 | 55.2 | 65.0 | 73.0 | 23 / 33 / 42 / 49 / 60 |
| flop | 400-1000NL | 33.3 | 48.2 | 50.4 | 63.7 | 68.2 | |
| turn | 25-50NL | 22.5 | 43.9 | 50.9 | 61.9 | 69.3 | |
| turn | 400-1000NL | 25.9 | 46.1 | 50.5 | 61.3 | 64.5 | |
| river | 25-50NL | 33.4 | 53.4 | 60.5 | 68.6 | 77.9 | |
| river | 400-1000NL | 35.0 | 53.6 | 59.5 | 67.4 | 72.4 | |

n = 17,000-570,000 per cell (`handhq_fold_by_bet_size.csv`, 100-200NL there too). Break-even of a pure bluff:
$\frac{b}{p+b}$. Every cell from b40 up folds more than a pure bluff needs; the excess is largest for river bets of
b85+ (about +12 to +18 points over $\frac{b}{p+b}$).

### Flop c-bet by texture (SRP heads-up, 6-max, IP / OOP % of the time)

| stakes | A-high | K/Q-high | J/T-high | 9-high or lower | low connected | paired | monotone |
|---|---|---|---|---|---|---|---|
| 25-50NL | 74.3 / 70.4 | 73.2 / 70.0 | 71.9 / 69.6 | 68.2 / 67.1 | 64.4 / 64.2 | 67.4 / 65.1 | 67.7 / 64.8 |
| 400-1000NL | 73.1 / 71.4 | 72.7 / 70.0 | 70.7 / 68.9 | 68.7 / 66.9 | 61.6 / 60.3 | 70.0 / 68.1 | 65.3 / 63.2 |

The pool's spread across textures is 10-14 points, the same at every stake; most of the "learning" with stakes is
preflop.

### Showdown-revealed hands

Only hands that reached a showdown with the cards shown; strength = the hole cards' made hand on the river
(`phhlib.strength`): air (no pair from the hole cards), weak pair (below top pair), top pair/overpair, two pair,
set/trips, straight or better.

| line | stakes | n shown | air | weak pair | top pair/overpair | two pair | set/trips | straight+ |
|---|---|---|---|---|---|---|---|---|
| river bet called: bettor, all sizes | 25-50NL | 433,960 | 15.0 | 20.3 | 18.8 | 9.0 | 10.0 | 26.8 |
| | 400-1000NL | 238,004 | 19.2 | 17.7 | 18.8 | 8.2 | 10.2 | 25.8 |
| river bet called: bettor, b55-100 | 400-1000NL | 103,480 | 21.3 | 10.8 | 16.3 | 8.7 | 12.1 | 30.8 |
| river bet called: bettor, > b100 | 25-50NL | 22,955 | 14.1 | 8.4 | 8.6 | 8.6 | 12.8 | 47.5 |
| | 400-1000NL | 12,695 | 18.7 | 8.2 | 12.3 | 7.2 | 13.1 | 40.5 |
| triple barrel called: bettor | 400-1000NL | 45,831 | 15.5 | 16.5 | 22.7 | 9.9 | 10.7 | 24.7 |
| river check-raise called: raiser | all stakes | 20,260 | 6.4-7.2 | 8.2-9.0 | 7.3-9.3 | 7.8-9.4 | 13.8-15.3 | 52.0-54.0 |
| river bet: the caller | 400-1000NL | 159,909 | 8.1 | 31.2 | 23.7 | 7.7 | 7.7 | 21.7 |

3-bet pots at showdown (preflop hand groups): the 3-bettor held a pair 41-49% of the time and an offsuit ace 26-29%,
suited connectors 1.4-2.3% (n=91,205-135,612 per band); the caller of the 3-bet held a pair 34-37%, offsuit ace 22-23%,
suited connectors 4.5-6.1%.

**Bias.** Hands are shown only when they reach showdown, so these are not ranges. The river-bettor rows are the least
biased: once called, the bettor must show (only 2-9% of called bettors are unshown), and the caller decides without
seeing the bettor's cards, so the called bets are close to a fair sample of the betting range (minus the hands that
fold out the caller, which are the same for bluffs and value). The caller rows and the 3-bet-pot rows are strongly
biased towards strong hands (weak callers fold before showdown; mucked losers are missing: 37-51% of river callers did
not show).

### Pool composition and who wins

Players with 500+ hands at one site and stake: 32,751; median VPIP 18-25% and PFR 10-17% (`handhq_pool_composition.csv`).
VPIP 40%+ players play 2-5% of these players' hands. bb/100 by type is in finding 15 (`handhq_winrates_by_type.csv`).

## 3. What transfers to Kevin's game (MTTs, 2026)

**Does not transfer** (do not use these numbers as reads):
- Any frequency or range as such: 2009 cash, 100bb+ effective (iPoker stacks unknown), rake, **no antes** (except
  98k Absolute hands with a 0.25bb ante), 3bb opens, no ICM, a pool that has not seen solvers. Pluribus is 100bb,
  no ante, no rake, 10,000 hands: its frequencies are a 100bb cash reference, not MTT theory (GTOW/Octopi packs
  are, `poker-coach/tools/range_query.js`).
- Pluribus's sizes (b25 turn leads, 5x blind 3-bets) are tuned to its own abstraction at 100bb.
- Winrates and player-type splits.

**Might transfer** (human tendencies that hold at every stake and site here, labelled as hypotheses to check
against VAULT; [PHH HandHQ] + [Reasoning]):
- **Big bets get too many folds, and humans' big river bets are value-heavy** (findings 11-13): pure bluffs need 50%
  folds at b100 and the pool gave 67-69%; called overbets were 14-19% air with 40-48% straights+. Both shrink only a
  little from 25NL to 1000NL. For Kevin: (a) his own leak "river overbets almost all value" is the human default and
  this pool punished it by folding; the fix (more overbet bluffs) is supported. (b) Against a human's river
  check-raise or overbet, fold more of the bluff-catchers (check-raises were 6-7% air).
- **The BB over-folds to steals and the ante did not change that** (finding 9: 68.8% on ante tables vs 41.7% for
  Pluribus). This matches his VAULT pool read (opponents fold 44% to a BTN min-raise at 13-25bb, theory 7-17%) and
  backs Leak 2 (steal more at 12-35bb), with the size caveat: MTT steals are 2-2.2bb, not 3bb.
- **OOP c-bet overuse** (67-68% vs Pluribus's 35%) and **flop donks at low stakes** (18.5% at 25NL): versus
  recreational OOP c-bettors, float and raise more in position; donk-bets are a low-stakes habit, not a reg habit.
- **Texture-blind c-betting**: the pool's c-bet changes 10-14 points across textures (Pluribus 33-77), so the
  pool's c-bet range on low connected boards is weak; raise those more.

Next step to make any of this usable: compare each "might transfer" stat with Kevin's VAULT pool (same definitions in
`scripts/handhq.py`) before turning it into a rule in `poker-coach/player/leaks.md`.

## 4. Uses for theta

**a) A PHH reader (theta-history).** What it must handle, all seen here:
- `.phh` = one hand; `.phhs` = many hands, each under a `[n]` header (about 1,000 per file). Each section is valid
  TOML: Python's `tomllib` read all 10,083 single-hand files and all 26,878 hands of the first file of every HandHQ
  folder, and the fast line parser in `scripts/phhlib.py` matched it field for field (`tables/crosscheck.txt`). The
  famous-hand files use multi-line arrays, `#` comments and double quotes: a real TOML parser is needed, not a line
  reader.
- `starting_stacks = [inf, ...]` on every iPoker hand (4,784,361): no stack depth, no all-in detection, no SPR.
- Heads-up hands (3,054,696): `blinds_or_straddles` lists the small blind on p1, but p2 acts first preflop and p1
  first postflop (p1 is the big blind); a reader must swap the blinds heads-up (as pokerkit does).
- Missing small blind (48,495: one non-zero blind on p1) and extra blinds/straddles (466,974).
- Results differ by site: PartyPoker `winnings` include the returned uncalled bet; Ongame gives `finishing_stacks`
  (one source error: a folded player's finishing stack of 1.00 out of 1,132.70; 1 of 9,071 checks); PokerStars,
  Absolute and Full Tilt leave `winnings` out of showdown hands; iPoker `winnings` are always 0. Derive results from
  the actions and the shown cards, and refund the uncalled part of the last bet.
- iPoker puts shown cards in the deal line (`d dh p5 TcJd`) and writes `sm ????` (980,672 such hole cards); 2,974 hole
  cards are known for a player who folded (the data-miner's own seat, probably); 1,425 showdowns show no cards.
- `table = 'HandHQ'` on every iPoker hand (no table identity); `seat_count` only on PokerStars and some Full Tilt;
  time stamps coarse (iPoker 84 distinct times in a 990-hand file, Ongame minutes only); `time_zone_abbreviation`
  ET / EDT / BST / `GMT-0910`; hand ids are integers except Ongame (`'R5-3659838-643'`); player names are 22-character
  hashes per site, some plain numbers.
- Absolute ante tables: `antes = [1, 1, ...]` at 2/4 (0.25bb each).
- Pluribus: `ante_trimming_status = true`, `finishing_stacks`, every player's cards in `d dh`.

**b) Player models (theta-study).** Yes, directly: `models/handhq2009_{6max,FR}_{25-50,100-200,400-1000}NL.json` are
pool models in theta's profile format (docs/reference/models.md, version 1): preflop per position (`EP` for U9-U7)
and spot (`rfi`, `vs_limp`, `vs_open`, `cold_vs_3bet`, `vs_3bet`, `vs_4bet`, `limp_vs_raise`, `call_vs_raise`) with
measured fold/call/raise/allin and `raise_to_bb`; postflop `cbet`, `lead`, `stab`, `fold_to_bet`, `raise_vs_bet`,
`fold_to_raise`, `reraise`, `bet_size_pct` by street; spots under 20 decisions left out, as `model_from_vault` does.
Limits: `allin` is never measured on iPoker (inf stacks); the raise corrections' `size` and `stack` cells need stacks
(not iPoker); `hands` rows (by hand group) cannot be fitted from HandHQ (cards only at showdown) but can from Pluribus
(every decision's cards known: `pluribus_preflop_by_group.csv` is that table). For empirical-Bayes shrinkage (I13) the
per-player totals (337,487 player ids) are in the counters file `~/Code/.data/phh/derived/handhq_counters_2026-12-16.pkl`
(29 MB, outside the repo). A `model_from_phh` operation would be the theta-history reader plus the same replay as
`model_from_vault`.

**c) Pluribus as a benchmark for Play vs theta.** Play vs theta is heads-up today, so the 6-max hands cannot be
replayed as they stand. Options: (1) grade Pluribus's heads-up postflop decisions (the heads-up pots among its 5,338 flops) with
`my_hands`-style grading and report how often theta agrees and the EV gap; (2) a "Pluribus" model profile from
`pluribus_preflop_nodes.csv` / `pluribus_postflop_nodes.csv` as a Play opponent; (3) when Play goes multiway, replay
the same 10,000 deals in duplicate (theta in each seat). Only 5,338 hands have a flop in the file; for the rest the
board was never dealt, so a replay has to deal the missing board cards from a fixed seed. Results then need AIVAT-style
correction (theta's Play already reports all-in-adjusted EV); raw chips need far more than 10,000 hands (SD 8.8bb per
hand here).

**d) Bunching.** Folding ranges cannot be learned from HandHQ or any third-party history: folded cards are never shown.
Pluribus's hands are the only full-information source here (6 players, 100bb, no ante), and they give a check of
theta's bunching model: folded first-in hands hold aces 0.41-0.61x as often as random; after the folds to the BTN, SB
and BB the remaining cards hold 5.5%, 9.4% and 14.1% more aces than random (`tables/pluribus_bunching_check.txt`).
Next: compute the same numbers from theta's default folding table (`data/bunching_8max.txt`, 8-max with a BB ante, so
only the shape is comparable) and compare.

## Method

- **Parsing** (`scripts/phhlib.py`): key = value lines; lists of strings by regex, numbers as floats (`inf` kept).
  Cross-checked against `tomllib` (above). Nothing in the data is executed; scripts live in `scripts/` and read the
  data by path (`snake -I`).
- **Replay**: blinds and antes posted, `cbr` = bet or raise to the street total, `cc` = check or call (capped at the
  stack when the stack is known), uncalled bets refunded at the end of each street. Positions from the number of
  players dealt (p1 SB, p2 BB, then counted back from the BTN: 6 players = LJ HJ CO BTN; 9 = U9 U8 U7 LJ HJ CO BTN).
  Replay checks: Pluribus finishing stacks equal the replay for every folded player in all 10,000 hands; Ongame
  finishing stacks agree with winnings minus contributions in 98.9% of a 5,844-hand sample; PartyPoker rake
  (pot minus winnings) is negative in only 7,149 of 2,891,664 hands (left out of results).
- **Definitions** (theta's model vocabulary): RFI = first in; vs_open = first decision facing exactly one raise (with
  or without callers); 3-bet = raise in vs_open; fold to 3-bet = the opener's fold facing one re-raise; steal = RFI
  raise from CO/BTN/SB; fold to steal = BB facing a CO/BTN/SB open with no callers (SB: facing CO/BTN). C-bet = bet by
  the last aggressor of the previous street when nobody has bet (turn c-bet therefore needs a flop bet); lead/donk =
  bet into that player before he acts; stab = first bet otherwise; check-raise % = raises by a player who checked
  earlier on the street and now faces one bet; fold to c-bet = first response to a c-bet with no raise yet. Bet sizes
  = bet / pot before the bet; raise sizes = raise above the call / pot after calling. WTSD = reached showdown / saw
  the flop; W$SD = won at showdown, decided from the shown cards (best shown hand wins, ties count as wins, live
  players who did not show count as losers), so it works on every site. AF = postflop (bets + raises) / calls.
  SRP = one preflop raise; 3-bet pot = two.
- **Pluribus all-in adjustment**: hands where the last chips went in before the river with the showdown reached:
  each live player gets his equity share of the pot (exact for turn all-ins, 4,000 seeded random runouts earlier).
  92 hands.
- **Pool models**: counted from the same counters; `bet_size_pct` = the median 5-point bucket's middle.
- Runs (M3 Pro, 10 workers, `nice -n 19`, waiting whenever `~/Code/.bench_lock` exists): unzip 103 s; HandHQ full pass
  175 s (21,606,087 hands, 1,633 CPU-seconds); Pluribus 7 s; TOML cross-check 10 s.

## Limitations

- HandHQ is July 2009 cash from data-mined tables: heavy on PokerStars 25NL (4.1M hands) and iPoker 100-200NL; Ongame
  is almost all full ring; no 100NL on PS/FTP/PTY. Stack depth is unknown on iPoker and mixed elsewhere (PTY "Deep
  Stack" tables); no stack filter was applied.
- Showdown-based tables (W$SD, showdown hands) see only shown cards; rows other than the called river bettor are
  biased (above). Strength classes are coarse (a weak pair that was a bluff counts as weak pair, not air).
- Pluribus: 10,000 hands; per-class preflop cells have 1-15 decisions; texture cells 22-154. Its behaviour is one
  bot's sample, not equilibrium; humans in its games are elite 2019 pros, not a pool.
- No AIVAT for anything; HandHQ winrates are raw and exist only for PartyPoker and Ongame.
- The fold-vs-size and c-bet tables are heads-up spots only; multiway is not split out.

## Files

- `scripts/`: `phhlib.py` (reader, replay, hand values), `pluribus.py`, `pluribus_extra.py`, `bunching_check.py`,
  `handhq.py` (full pass, `--sample K` for development), `handhq_report.py`, `models.py`, `crosscheck.py`.
- `tables/`: every CSV above, `handhq_tables.md` (all HandHQ tables incl. 100-200NL and per-site), `crosscheck.txt`,
  `pluribus_summary.json`, `pluribus_hand_lists.json`.
- `models/`: six pool models in theta's profile format.
- Reproduce: `snake -I scripts/pluribus.py ~/Code/.data/phh/repo/data/pluribus tables`;
  `snake -I scripts/handhq.py ~/Code/.data/phh/v2/unzipped/data/handhq <counters.pkl> --workers 10`, then
  `handhq_report.py <counters.pkl> tables` and `models.py <counters.pkl> models`.
