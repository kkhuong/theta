# Field stacks from the owner's hand histories

Measured from VAULT (read-only, private copy) to replace the smooth random stack draw in leaf-net ICM data. Aggregates only; no names, ids, dates finer than month or money amounts. Numbers by stage are in `field_stacks.json`.

## Data and method

- **Sample:** 40 online ACR MTTs, 2441 hands (NORMAL 2227, PKO 115, Mystery-bounty PKO 99 hands); months of play roughly Oct-Dec 2026. Satellites, cash, spins and tournaments with no entry count (8) are excluded. All stacks are at the start of the hand, in bb of that hand's level. Hero is the owner, so "hero" = one player's own habits and survivorship (they are in the hand because they are alive).
- **Players left is not in the records.** Hand records hold entries, starting stack and places paid, not players remaining. Estimate: field average stack = median over a 25-hand window of the average stack at hero's table (an unbiased sample of the field); players left = entries x starting stack / that average, floored at players dealt. This ignores re-entries (counted in entries or not, depending on site) and late-reg chips, so the share bins are noisy; the late stages are less noisy because they are fixed by table size: heads-up = 2 dealt; final table = estimate no more than players dealt; 3/2 tables = estimate <= 2.5 x max(dealt, 6). Share bins (100-75 ... 8-3) apply otherwise.
- **Live:** the vault has one live MTT, 27 hands, no entry count, so no stages. It is BB ante (ante = 1 BB), 6 to 8 handed, median stack 18.8bb (3.3 to 37.5bb). Do not use it for numbers.

## Stack distribution at the table, by stage (online)

Columns: percentiles 10/25/50/75/90 of all stacks dealt in (hero + opponents), then share <10bb / 10-20 / 20-40 / 40+, hero median, opponents median, field average stack (median of the estimate), mean table size.

| Stage (share of field left) | Tourneys | Hands | Stack bb p10/25/50/75/90 | <10 / 10-20 / 20-40 / 40+ | Hero p50 | Opp p50 | Field avg bb | Players dealt |
|---|---|---|---|---|---|---|---|---|
| 100-75 | 16 | 321 | 12.8 / 23.0 / 46.3 / 72.3 / 95.4 | 6% / 15% / 25% / 54% | 46.6 (n=321) | 46.3 | 43.8 | 6.8 |
| 75-50 | 21 | 577 | 11.7 / 18.7 / 29.4 / 50.4 / 73.9 | 7% / 21% / 36% / 36% | 31.6 (n=577) | 28.9 | 37.8 | 7.09 |
| 50-30 | 21 | 568 | 10.0 / 15.9 / 28.2 / 48.1 / 74.0 | 10% / 25% / 34% / 32% | 23.3 (n=568) | 28.9 | 36.0 | 7.11 |
| 30-20 | 11 | 274 | 8.7 / 13.5 / 22.0 / 37.1 / 56.9 | 14% / 31% / 32% / 22% | 19.0 (n=274) | 22.3 | 29.3 | 7.26 |
| 20-14 | 4 | 41 **thin** | 4.8 / 9.8 / 15.7 / 28.2 / 41.0 | 26% / 31% / 32% / 11% | 26.6 (n=41) | 14.6 | 18.7 | 7.46 |
| 14-12.5 bubble | 4 | 45 **thin** | 6.3 / 12.5 / 18.0 / 36.6 / 72.7 | 18% / 36% / 23% / 23% | 12.5 (n=45) | 19.4 | 28.9 | 7.69 |
| 12.5-8 | 4 | 89 **thin** | 9.7 / 14.4 / 23.6 / 44.9 / 75.6 | 12% / 28% / 30% / 30% | 18.4 (n=89) | 24.4 | 39.0 | 6.8 |
| 8-3 | 3 | 135 **thin** | 9.7 / 14.3 / 20.4 / 31.6 / 54.4 | 10% / 38% / 35% / 16% | 36.1 (n=135) | 19.4 | 24.2 | 6.29 |
| <3% (not FT) | 1 | 9 **thin** | 7.5 / 9.5 / 25.2 / 31.8 / 53.6 | 29% / 13% / 38% / 20% | 53.6 (n=9) | 18.7 | 29.1 | 5 |
| 3/2 tables | 10 | 221 | 8.3 / 11.8 / 19.7 / 29.4 / 41.8 | 18% / 33% / 38% / 11% | 22.8 (n=221) | 19.1 | 21.9 | 5.62 |
| final table | 4 | 125 **thin** | 6.2 / 11.8 / 20.1 / 35.7 / 48.4 | 19% / 30% / 30% / 20% | 15.6 (n=125) | 20.9 | 22.7 | 5.56 |
| heads-up | 2 | 36 **thin** | 9.8 / 13.2 / 25.0 / 45.8 / 52.9 | 11% / 24% / 36% / 29% | 13.1 (n=36) | 46.1 | 30.2 | 2 |

Hero and opponent percentiles and shares are in the JSON (`stacks_hero`, `stacks_opp`). Hero's sample per bin is about 1/7 of the hands above.

## Bubble timing (online)

Bubble = first hand where players left <= places paid + 1. Reached in 5 tournaments only (**thin**). Level median 16.0 (p25 11.0, p75 20.0); hours from hero's first hand median 0.8 (p25 0.4, p75 2.3), which understates time from the start when hero registered late; field average stack at the bubble median 19.6bb (p25 17.7, p75 27.9); places paid median 20% of entries.

## Table size by stage (share of hands)

| Stage | Players dealt |
|---|---|
| 100-75 | 4p 1%, 5p 6%, 6p 26%, 7p 46%, 8p 21% |
| 75-50 | 3p 0%, 4p 0%, 5p 4%, 6p 25%, 7p 27%, 8p 44% |
| 50-30 | 4p 2%, 5p 4%, 6p 20%, 7p 31%, 8p 44% |
| 30-20 | 4p 1%, 5p 2%, 6p 22%, 7p 22%, 8p 54% |
| 20-14 | 4p 5%, 6p 2%, 7p 29%, 8p 63% |
| 14-12.5 bubble | 6p 4%, 7p 22%, 8p 73% |
| 12.5-8 | 4p 1%, 5p 19%, 6p 19%, 7p 20%, 8p 40% |
| 8-3 | 4p 2%, 5p 28%, 6p 30%, 7p 18%, 8p 22% |
| <3% (not FT) | 4p 22%, 5p 56%, 6p 22% |
| 3/2 tables | 3p 2%, 4p 11%, 5p 38%, 6p 29%, 7p 12%, 8p 8% |
| final table | 3p 3%, 4p 38%, 5p 10%, 6p 25%, 7p 9%, 8p 6%, 9p 10% |
| heads-up | 2p 100% |

## Antes (online)

| Stage | Ante type share | Median ante / BB |
|---|---|---|
| 100-75 | all 100% | all: 0.125 |
| 75-50 | all 100% | all: 0.125 |
| 50-30 | all 98%, none 2% | all: 0.125 |
| 30-20 | all 100% | all: 0.125 |
| 20-14 | all 100% | all: 0.125 |
| 14-12.5 bubble | all 100% | all: 0.13 |
| 12.5-8 | all 100% | all: 0.15 |
| 8-3 | all 100% | all: 0.15 |
| <3% (not FT) | all 100% | all: 0.168 |
| 3/2 tables | all 100% | all: 0.1 |
| final table | all 100% | all: 0.167 |
| heads-up | all 100% | all: 0.168 |

"all" = every player posts an ante (ACR style), "none" = level without an ante. No BB ante in the online sample; the one live tournament is BB ante.

## Biggest stack at the table / table average

| Stage | p25 / p50 / p75 / p90 | Biggest stack bb p50 |
|---|---|---|
| 100-75 | 1.3 / 1.5 / 1.8 / 2.1 | 72.4 |
| 75-50 | 1.7 / 2.0 / 2.3 / 2.5 | 75.1 |
| 50-30 | 1.8 / 2.2 / 2.6 / 2.9 | 78.1 |
| 30-20 | 1.9 / 2.1 / 2.4 / 3.1 | 59.9 |
| 20-14 | 2.1 / 2.2 / 2.3 / 2.6 | 45.6 |
| 14-12.5 bubble | 2.0 / 2.5 / 2.7 / 2.8 | 75.3 |
| 12.5-8 | 1.7 / 2.2 / 2.4 / 4.3 | 73.1 |
| 8-3 | 1.7 / 2.0 / 2.1 / 2.3 | 48.2 |
| <3% (not FT) | 2.0 / 2.2 / 2.5 / 2.6 | 53.6 |
| 3/2 tables | 1.5 / 1.7 / 2.2 / 2.6 | 39.4 |
| final table | 1.4 / 1.7 / 2.6 / 3.0 | 46.4 |
| heads-up | 1.2 / 1.5 / 1.6 / 1.7 | 46.1 |

## Caveats and thin bins

- Few tournaments: bins with fewer than 5 tournaments or 100 hands are marked **thin** (20-14, 14-12.5 bubble, 12.5-8, 8-3, <3% not final table, heads-up, and in effect final table with 4). Treat them as shape hints only.
- The "<3% (not FT)" bin is one tournament; ignore it.
- Stages come from an estimate (above); the late stages mix tournaments of very different size, so their stack-in-bb numbers also reflect which events the owner plays (mostly small ACR fields, 40 to 3,000 entries).
- Stack-in-bb at the start of a tournament is set by starting stack and level at which hero joined; early bins include late registration.
- Only hands hero was dealt in; hero's table is a sample of one table per hand.
- Not available: live MTTs, deep-run stage detail, BB-ante online events. More data (other players' hand histories, bought histories) would fix the thin bins.
