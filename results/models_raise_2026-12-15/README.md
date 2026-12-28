# Raise corrections in player models (stream W32, 2026-12-15)

> Made with the scaled fit, the only one until 2026-12-28. The default since then lets the hands that lose least by it fold first; bets are still scaled (docs/reference/models.md, results/model_fit_ev_2026-12-28); `fit: "scale"` gives these numbers again.

After GTOpen's measured raise corrections (github.com/MatthewPDingle/GTOpen, Apache-2.0: PR #223, v1.43.0,
docs/raise_corrections.md; read for behaviour only, theta's own code). Reference: [docs/reference/models.md](../../docs/reference/models.md)
"Raise corrections". Task guide: docs/USAGE.md §19.

Every number below comes from `run.sh` in this folder (release build in `target-w32`, `THETA_CACHE=off`, 2026-12-15,
M3 Pro). VAULT is opened read-only (sqlite3 `mode=ro`, `query_only`; `immutable=1` here). Chip EV, no rake.

## What was built

| Item | Where | Tests |
|---|---|---|
| Correction tables in a profile (version 2): per position x spot facing a raise, `base`, `cells` by raiser / size faced (% of the effective stack) / effective stack, optional `hands` by hand group; every number `{value, evidence, n}` | `crates/theta-api/src/models/corrections.rs`, `models/mod.rs` (`normalize`, `PROFILE_VERSION`) | `file_versions`, `buckets_and_groups`, `ratio_on_an_unchanged_model_gives_the_cell`, `fit_hits_both_margins` |
| Counting from VAULT (on by default; `corrections: false`, `theta models vault --no-corrections`) | `models/vault.rs` | `correction_counts_match_a_direct_sql_count`, `counts_the_context_and_the_heros_hand` |
| Applying on a modelled seat of the preflop solve: the most specific measured cell (7 patterns, then `fallback`), each action x cell / base; hand rows by iterative proportional fitting, then least EV loss inside each group | `models/preflop.rs` (`read_rows`, `situation`, `targets`) | `corrections_move_the_answer_the_measured_way`, `hand_rows_pick_which_hands_take_each_action` |
| No change without corrections | golden results of the build before (commit 8849f60): presets, version-1 VAULT models, locked and with trust, HU and 4-handed | `models_without_corrections_are_bit_identical` (`crates/theta-api/tests/data/models_v1.json`, made by `golden.py`) |
| API: `nash` `models.nodes[].correction` (`applied`, `note` "Corrected for this raise", `situation`, `cell`, `evidence`, `n`, `before`, `after`, `hands`); `targets[].uncorrected`; `model_get` / `model_list` / `model_from_vault` `corrections` counts; `model_get` vocabulary | | |
| GUI: Preflop side panel model box ("Corrected for this raise", context, cell, `n` badge, the numbers before); Models page line with the situations and cells | `crates/theta-server/web/app/js/models.js` | by eye (no browser in this stream) |
| Engine fix found on the way: a big-blind model in a tree where the small blind can limp failed ("[C0.5]: children outweigh the node") in the build before too | `theta-core/src/nash/rnr.rs` `set_strategy` | `corrections_*` tests (BB models on a limp tree) |

The golden results were recorded in the test environment (`.cargo/config.toml`: `THETA_COMPAT=hrc`,
`THETA_TUNE=off`); the new build also gives the same results to the bit in fixed mode (checked by hand with both
binaries, all 6 cases).

## VAULT: how many situations carry measured corrections

`model_from_vault`, `min_n` 20 (a cell needs 20 decisions), 8,043 hands, 2026-10-20 to 2026-12-13.

| model | hands | decisions | situations with a table | cells (all measured) | samples in the cells | hand rows |
|---|---|---|---|---|---|---|
| population, every opponent | 8,043 | 56,208 | 34 | 1,397 | 291,994 | 0 (opponents' cards show only at a showdown: left out, the result says why) |
| population, MTT SAT | 5,409 | 36,061 | 25 | 1,119 | 186,658 | 0 |
| the hero (cards always known; name redacted in the JSON) | 6,859 | 8,365 | 14 | 461 | 36,607 | 51 |

(Cell samples overlap: each decision is counted in each of its seven cells.)

Population, BB facing one raise (base: fold 59.1, call 34.0, 3-bet 2.0, all-in 4.9 %, n 4,459), one dimension at a
time (fold / call / raise / all-in %):

| cell | n | fold | call | raise | all-in |
|---|---|---|---|---|---|
| size <10 % of the effective stack | 1,377 | 42.9 | 50.3 | 4.4 | 2.5 |
| size 10-20 % | 892 | 48.3 | 38.0 | 1.6 | 12.1 |
| size 20-35 % | 280 | 58.2 | 26.1 | 0.0 | 15.7 |
| size 35-60 % | 106 | 71.7 | 15.1 | 0.0 | 13.2 |
| size 60 %+ (shoves) | 1,804 | 76.2 | 21.9 | 0.8 | 1.1 |
| stack <12bb | 1,798 | 68.5 | 26.2 | 0.7 | 4.6 |
| stack 20-35bb | 891 | 49.7 | 42.4 | 3.0 | 4.8 |
| stack 60bb+ | 225 | 43.6 | 49.3 | 7.1 | 0.0 |
| raiser EP | 692 | 55.4 | 38.1 | 2.0 | 4.5 |
| raiser BTN | 834 | 57.4 | 34.2 | 2.3 | 6.1 |
| raiser SB | 654 | 62.1 | 30.0 | 2.6 | 5.3 |

The pool defends small opens and folds to big raises, as expected; by raiser the differences are small (a few
points). Facing a 3-bet (any position, base fold 48.9 %, n 1,218): a 3-bet of 20-35 % of the stack is folded to
60.1 % and jammed over 17.0 %; a 3-bet shove (60 %+) is called 52.6 %.

Hero, BB facing one raise, by hand group (fold / call / raise+all-in %): pairs 15 / 39 / 46
(n 41), offsuit aces 47 / 24 / 29 (70), offsuit broadway 49 / 47 / 4 (45), suited connectors 48 / 52 / 0 (23),
offsuit other 86 / 13 / 2 (399).

## Applied: the population model on the big blind (`apply.py`)

Heads-up stacks 12 / 20 / 40bb, blinds 0.5 / 1, **ante 1bb paid by the big blind (BB ante), posted before the blind,
from the stack**, tree `simple` (opens 2bb, 3bb at 20 / 40bb, all-in; the SB may limp), 300 iterations; four-handed
25bb, **ante 0.125bb from every player (regular), from the stack**, opens 2.2bb and all-in, no limps, 200 iterations.
The BB plays the VAULT population model; other seats adapt. The BB's decisions facing a raise, the model without its
corrections → with them (`apply_summary.json`, full results `apply_*.json`):

| case | BB faces | spot | cell (n) | fold | call | raise | all-in |
|---|---|---|---|---|---|---|---|
| HU 12bb | SB to 2.0bb (16.7 %) | vs_open | SB · 10-20% · 12-20bb (47) | 59.1 → 46.8 | 34.0 → 31.9 | - | 6.9 → 21.3 |
| HU 12bb | SB to 11.0bb (91.7 %) | vs_3bet | SB · 60%+ · 12-20bb (87) | 53.0 → 63.2 | 47.0 → 36.8 | - | - |
| HU 20bb | SB to 2.0bb (10.0 %) | vs_open | SB · 10-20% · 20-35bb (49) | 59.1 → 55.1 | 34.0 → 30.6 | 6.9 → 14.3 | - |
| HU 20bb | SB to 19.0bb (95.0 %) | vs_4bet | 60%+ · 20-35bb (51) | 36.2 → 43.8 | 63.8 → 56.2 | - | - |
| HU 40bb | SB to 2.0bb (5.0 %) | vs_open | SB · <10% · 35-60bb (37) | 59.1 → 37.8 | 34.0 → 51.3 | 6.9 → 10.8 | - |
| HU 40bb | SB to 3.0bb (7.5 %) | vs_3bet | <10% (40) | 92.4 → 90.0 | - | - | 7.6 → 10.0 |
| 4-max 25bb | SB to 2.2bb (8.8 %) | vs_open | <10% · 20-35bb (692) | 59.1 → 43.1 | 34.0 → 49.1 | - | 6.9 → 7.8 |
| 4-max 25bb | BTN to 2.2bb (8.8 %) | vs_open | BTN · <10% · 20-35bb (139) | 59.1 → 38.9 | 34.0 → 50.3 | - | 6.9 → 10.8 |
| 4-max 25bb | CO to 2.2bb (8.8 %) | vs_open | CO · <10% · 20-35bb (135) | 59.1 → 45.9 | 34.0 → 45.2 | - | 6.9 → 8.9 |
| 4-max 25bb | BTN shoves 24.9bb | cold_vs_3bet | BTN · 60%+ · 20-35bb (20) | 93.0 → 100.0 | 7.0 → 0.0 | - | - |

(Where a tree has no 3-bet size, the model's raise share goes to all-in, and the reverse; the full table with every
decision is printed by `apply.py`.) Without corrections the BB answered every open with the same 59 % fold; with them
it defends a 2bb open at 40bb far more (fold 38 %) and a 2bb open at 12bb by jamming (21 %). The last row is a cell at
the minimum n (20): it is measured, but noisy; raise `min_n` for a stricter model.

## Settings to reproduce

    results/models_raise_2026-12-15/run.sh target-w32/release/theta
    snake results/models_raise_2026-12-15/golden.py <theta built from commit 8849f60>   # the golden fixture

## Limits

- Hand rows only for a model of the hero: an opponent's hole cards are in VAULT only after a showdown, which never
  includes a fold, so a population hand table would be biased. Inside a group, hands still go by least EV loss.
- Cells are counted per position and spot; the lookup falls back from the most specific cell. Cells with a small `n`
  are noisy; the label shows `n`.
- Spots without a raise faced (`rfi`, `vs_limp`) have no table (as GTOpen's situations); stack depth there is a filter
  (`min_bb` / `max_bb`), not a correction.
- Heads-up VAULT hands name the button `BTN` and theta's tables `SB`: a heads-up raiser cell from VAULT is filed under
  BTN, so a heads-up SB open uses the size / stack cells (as in the table above, `SB` cells there come from the
  multi-way SB).
