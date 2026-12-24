# Preflop amounts finer than a hundredth of a chip (2026-12-24, branch theta-fine-amounts)

Built on `theta-preflop-fuzz` c0996e2fb; the answer to its first question. The engines count whole hundredths of a chip (HRC's
unit), so a hand given in big blinds with an ante of 0.125bb from every player was played with 0.13bb. **Now it is played exactly:**
big blind 1 with ante 0.125 is the hand with 100 and 12.5, to the bit. Hands that hundredths hold are unchanged to the byte.

Every ante below is per player and from the stack unless it says "big-blind ante".

## How

`theta-preflop/src/grain.rs`. A hand whose amounts need it is counted as the same hand in chips 100 or 10,000 times larger. The
engine is untouched: it plays big blind 100 with ante 12.5. The factor (`Grain`) stays on the hand and on its actions, and whoever
shows an amount or a chip EV divides by it. One function decides it for a call (`theta-api/src/nash/amounts.rs`).

| decision | |
|---|---|
| finest amount | a millionth of a chip (10,000 x hundredths). 15.43125bb is exact |
| what no count holds (1/3) | played as the nearest at the finest count (0.333333), with the warning `amount_rounded` as before; now also from live sessions, `tree_preview`, `hand_config`, `bubble_factors`, `mtt_stacks`, 3-way and 2-way postflop |
| an amount nothing is left of | refused, with the smallest amount the hand can hold |
| 1e13 chips | still the limit. A finer count is taken only while every amount stays below 1e12 of the larger chips (a saved action has 48 bits): stacks below 1e10 chips for steps of 0.0001, below 1e8 for 0.000001. Above that, hundredths and the warning |
| a double's own error (0.1 + 0.2) | no finer amount: tolerance 1e-9, or 1e-14 of the amount if that is more. It was 1e-9 of the amount, which let 0.001 beside 1e9 chips pass without a word |
| HRC mode | hundredths, as HRC has them, with the warning |
| solve cache | the key of a call that hundredths cannot hold has an extra line, so an answer for 0.13 cannot come back for 0.125. All other keys are the same. (A new build misses older entries anyway: the program's stamp is in the key) |
| saved hands | a finer hand is stored in its larger chips with `handdata.chipScale` 100 or 10000. A file without the key is what it was: an old save of the 0.125 hand opens as the 0.13 hand it holds, and says 0.13. HRC ignores the key and opens the larger hand, the same game |
| a new size for a saved hand | `load` with `add_branch` or `subtree_from` with bet caps: a size between two steps of the saved hand is refused with the nearest one; it was rounded without a word |

Action labels follow: `R11.875` where it said `R11.87`. A nodelock or `nodes` path written with the old label finds nothing and says so.

## Every place that turns chips into hundredths

| place | before | now |
|---|---|---|
| `nash`, both engines: stacks, blinds, ante, splash (`equity.rs`, `nash.rs`, `handconfig.rs`) | rounded, warning | exact |
| straddles | twice or four times the rounded big blind | exact |
| sizes in big blinds (`2.125bb`, `+ 1bb`), before and after the flop, seat sizes, script settings | rounded, silent | exact |
| bet caps (`max_bet`, `max_bet_total`, `bet_increment`, `min_bet`, `postflop_*`) | rounded, silent | exact |
| `subtree.start`, `add_branch` | rounded, silent | exact in the call that solves the hand; refused on a saved hand |
| rake cap, `next_level` of FGS | rounded, silent | exact |
| other players' stacks (`other_stacks`), milestone `target` | exact (doubles) | exact |
| FGS and continuation tables | from the rounded hand | exact: they take the hand's units |
| `load`, `lazy`, viewer saves, `subtree_from`, live sessions | the rounded hand | exact, in the caller's chips |
| `tree_preview`, `preflop_memory`, `hand_config` | rounded, silent | exact |
| `bubble_factors`, `bubble_export` (`archive.rs`, `gui/bubble.rs`) | rounded, silent | exact |
| `mtt_stacks` (`gui/mttstacks.rs`) | rounded, silent | exact |
| 3-way postflop (`postflop/multiway.rs`): pot, stacks, seats, blinds, caps, `round_to`, rake cap | rounded, silent | exact |
| 2-way postflop with an equity model (`spots/icm.rs`): stacks, other stacks, blinds of the next hands | rounded, silent | exact |
| `pio_export`, `hand_histories`, range exports | the rounded hand | exact, in the caller's chips |
| `json_export` | whole hundredths | the format holds whole numbers: the larger hand's, with `chipScale` in its settings |
| tree scripts (`theta-script`) | saw rounded hundredths | see hundredths of the caller's chips, not always whole (12.5), and may return such sizes |
| the app's preflop, ICM and field forms (`spot.js`, `icm.js`, `mttstacks.js`, `spotform.js`) | antes and blinds exact, **stacks and splash sent to 0.01bb: 40.125bb as 40.13** | to 0.0001bb |
| CLI, MCP, packs, reference spots, player models, practice, My Hands | through `nash` | exact with it |

Still rounded, and why:

| place | to | why |
|---|---|---|
| sizes that follow the action (`3x`, `90%`, geometric), in every hand | one step of the hand's count | not known before the tree is built; a hand in hundredths keeps its bits. With a big blind of 1, 2.5x of 2.25 is 5.63: give chips for finer ones |
| HRC mode | 0.01 chip | HRC does |
| imported hand histories (`theta-history`), and `hand_histories` read back | 0.01 chip | sites write at most two decimals |
| the app's forms | 0.0001bb; the tournament form whole chips | what the boxes show; tournament chips are whole |
| Play | whole chips of a 200-chip big blind (0.005bb) | its cards-and-chips table; 0.125bb is exactly 25 |
| 2-way postflop bets | `chip_unit` | the caller's setting; stacks, and so all-ins, are exact |
| 2-way postflop: half the pot added to each stack for the next hand's order, default blinds of a tenth of the pot | one step | an assumption of the model, no amount of the call |
| sizes in `hand_config`'s texts | four decimals | HRC's notation |
| training spots of the leaf nets (`realize3.rs`) | 0.01bb | documented grid of the data |

## Tests

`theta-api/tests/fine_amounts.rs` and `fine_amounts_more.rs` (38 s and 1 s on 4 cores). The reference is always the same call in larger
chips; strategies, tournament EVs and every other number must be equal, chip EVs equal after the division, all to the bit.

- Both engines, 2 to 9 players, chip EV, rake, ICM, knockout and progressive bounties, tournament ICM, satellites, milestones and FGS
  with a next level; stacks such as 40.125, 7.3125 and 11.0625bb; an ante of 0.125bb from everyone, and big-blind antes of 1.125bb in both orders.
- Each amount alone makes the hand finer (17 kinds).
- Random hands, 2 to 6 players, big blinds of 1, 0.25, 0.02, 1.5, 3, 0.375, 0.1, 25 and 0.0125, antes of 0, 0.1, 0.125 and 1bb in the three
  ways: 120 in the suite, 1,500 once, no difference.
- Saves in both formats, lazily and whole, sampled on; `hand_config`, `tree_preview`, `bubble_factors`, `mtt_stacks`, Pio and JSON exports, hand
  histories, scripts, live sessions, the cache, the limits, 3-way and 2-way postflop, HRC mode.

**All 16 fail on c0996e2fb** (run there; for the cache test the old program gives the call no mark of its own; the HRC-mode test fails there only
on the wording of the warning, its numbers are the same).

Hands that hundredths hold: `same_bits.py` ran 200 random hands (antes of 0, 0.1, 0.25 and 1bb, from everyone or as a big-blind ante) through
the program before and after: 200 equal answers, 153 equal saved files. The cache key of such a call (ante 0.13, big blind 1) is the same
in both; that of the 0.125 hand is another.

## The golden that changed

`nash_pushfold_bunching`: 4-handed, 12bb, all-in or fold, chip EV, ante 0.125bb, 150 iterations. No other golden moved.

| | ante 0.13 (old) | ante 0.125 (new) |
|---|---|---|
| EVs with the bunching effect (bb) | 12.1214 / 12.2130 / 11.8908 / 11.7748 | 12.1219 / 12.2138 / 11.8898 / 11.7745 |
| first seat's all-in | 28.88 % of the time | 28.88 % |
| BB calls the SB's all-in | 38.55 % | 38.19 % |
| EVs without it | 12.1305 / 12.2231 / 11.8978 / 11.7486 | 12.1310 / 12.2234 / 11.8972 / 11.7483 |
| first seat's all-in | 29.10 % | 28.94 % |
| BB calls the SB's all-in | 40.88 % | 40.59 % |

The warning is gone and the case's path is `F, F, R11.875`.

## Recorded results that were played with a rounded amount

Found by reading every JSON call in the tree (`"ante": 0.125` with `"big_blind": 1`; stacks such as 40.125) and the scripts and documents
that mention such antes. All are an ante of 0.125bb from every player, from the stack, played as 0.13. `recorded.py` solves each with both.
4 cores, fast-test build.

| recorded | how much it moves | done |
|---|---|---|
| `models_2026-12-15`, E2: 6-handed 12bb, a maniac on the button, chip EV, 300 iterations, no bunching effect | EVs up to 0.002bb; the button's first-in jam 37.6 -> 37.1 % of the time, the first seat's 20.3 -> 19.6 %; largest move of an action 1.1 points. With 0.13 today's build gives the recorded table to the last digit | run again, table corrected (its raw files are the old runs) |
| `models_raise_2026-12-15`: 4-handed 25bb row of "Applied" | the table (the big blind's fold, call, all-in): nothing at 0.1 %. The other seats: EVs up to 0.012bb, one action by 4.8 points (the SB's call of the button's open, 200 iterations) | checked, stands |
| golden `nash_pushfold_bunching` | above | recorded again |
| `tests/data/models_v1.json` (4-handed 12bb) | its test compares with a tolerance and passes | - |
| `preflop_fuzz_2026-12-24`, the example: 8-handed 10bb, `max_active` 2, 300 iterations | first seat's jam 16.40 -> 15.69 % of the time, the README's two numbers; EVs up to 0.006bb | it was the finding |
| `mc_cache_2026-12-14`, small spot: 6-handed 10bb, enumerated against Monte Carlo | the reference: EVs up to 0.001bb, first jam 21.79 -> 21.50 %, largest move 0.9 points. Both engines played the same 0.13 hand, so the distances and the conclusion (8 runouts) stand | not run again |
| `octopi20`, `realize`, `realize2`, `leafnet` (all 2026-12-14): Octopi's 8-max 20bb tree, chip EV, 30M to 100M deals; the README's "Real flop values in preflop solves" (1.43, 2.33 and 2.66-2.72 points per action from Octopi) | first-in shares with checked-down flops, 6M deals, two seeds each: at most 0.4 points (UTG+1 14.58 / 14.58 -> 14.28 / 14.14 %), where two seeds differ by up to 0.4; EVs up to 0.004bb | **not run again** (hours, and the card abstractions): the order of the three methods is safe, their second decimals are not |
| `mc_cache` 6-max 20bb, `format_2026-12-14` six20, `gtopen2_2026-12-16` refresh, `tune` workload | speed, memory and file sizes only | - |

Exact already: everything compared with GTO Wizard (`scripts/compare_gtow.js` counts 1,000 chips a big blind; the postflop spots 100), the bunching
studies, the continuation experiments and the leaf-net data (they set hundredths themselves).
`docs/USAGE.md` said to give such hands in chips; it no longer needs to.

## Checks

- Whole CPU workspace suite (nextest, fast-test): 1,785 run, 1,785 passed, 37 skipped; doctests pass. Three lint-only edits (no change of meaning) came
  after it; after them the new tests, the API goldens and theta-preflop's tests of amounts were run again.
- check-docs, check-arch (0 violations), path-scan, secret-scan and `pre-ci --base origin/theta-preflop-fuzz` (clippy included) pass; pre-ci's two warnings
  are rustfmt, which does not block, and a reminder about goldens (those tests pass).
- The 16 new tests all fail on c0996e2fb, two of them weakly: the cache test needs a stub there (its function is new), and the HRC-mode test fails only on
  the wording of the warning (HRC mode still rounds, on purpose).

CubeCL build (`gpu-cubecl`): type-checks with its tests. No GPU kernel reads an amount in chips: they get the hand's units and EVs as before.
Owed on the Mac: `cargo test --profile fast-test -p theta-preflop --features gpu --lib nash_gpu` and the 3-way tests of `theta-postflop --features gpu`.
**The independent review of this branch is owed.**

## Found on the way

- A saved action holds 48 bits: a Monte Carlo hand with stacks from 2.8e12 chips was saved with cut-off amounts. Saving is now refused from 1.4e12 chips.
- With a big blind of 1, sizes such as `2.5x` are still rounded to 0.01bb in hands that hundredths hold, so that those keep their bits. Counting every hand
  with a big blind under 100 chips finer would end that, and would change its saved answers a little. Decided by the owner (2026-12-24): two decimals are fine for these sizes, so this stays.

## Running it

```
cargo test --profile fast-test -p theta-api --test fine_amounts --test fine_amounts_more --test fine_amounts_hrc
THETA_FUZZ_SEEDS=1500 cargo test --profile fast-test -p theta-api --test fine_amounts random
python3 results/fine_amounts_2026-12-24/recorded.py THETA fuzz|reference|models|raise|sampled
python3 results/fine_amounts_2026-12-24/same_bits.py THETA_BEFORE THETA_AFTER 200
```
