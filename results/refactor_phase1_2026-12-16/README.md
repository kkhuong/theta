# Refactor phase 1: the foundation crates (2026-12-16)

Phase 1 of [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md): `theta-cards`, `theta-payout` and
`theta-runtime` hold the one implementation of every foundation concept, every crate uses them, the copies are
deleted. Branch `worktree-agent-a479f74680dc7ae85` on origin/main e6332ce. Machine: M3 Pro (5 P + 6 E cores), 18 GB,
shared with other agents. Correctness runs with the `fast-test` profile (thin LTO, 16 codegen units), checked once
against `--release`; timings with `--release`.

## What moved where, and which implementation was kept

| Concept | Copies before | Kept | Why / how the others were adapted |
|---|---|---|---|
| Card, CardSet, board, card text | theta-core `cards.rs`; theta-postflop and theta-multiway `cards.rs` (copies); theta-upi `pio_cats::parse_board`; theta-api `postflop_study::parse_board` | one `theta_cards::cards` (same numbering `rank * 4 + suit` everywhere); theta-postflop's inline node board as `BoardCards` | Three card-text readers disagree on edge cases (below); all three kept, named, pinned by `golden_ranges`. theta-api's board argument is built from theta-cards' rank / suit readers (its own messages). |
| Combo index (1326), hand classes (169) | theta-core `hands.rs`, theta-postflop `cards.rs` (`combo_index` the same formula) | one `combo_index`; HRC's class index (22 first) and the 13x13 grid order (AA first) are two orders of the same classes, both kept | |
| Range | theta-core `range.rs` (HRC 169-class syntax and HRC's 1326-combo syntax), theta-postflop / theta-multiway `range.rs` (Pio / hiros syntax, copies) | `theta_cards::range` (HRC) and `theta_cards::combo_range::ComboRange` (Pio); `ranked` (RankedFiller, `sklansky.range`: one copy, also used by nash) | Different syntaxes, both needed. `golden_ranges`: 5,763 range texts (every one some parser accepts) give the same output in each parser, HRC mode and fixed. |
| Evaluator | theta-core `eval.rs` (HRC table, 7 cards), theta-postflop / theta-multiway `eval.rs` (5-7 cards, packed value), theta-data `eval.rs` (masks), theta-core `categories::hand_value`, theta-upi `pio_cats` eval5/6/7 | theta-core's table lookup (unchanged code and table bytes) for 7 cards, plus direct tables for 5 and 6 cards (colex index of the sorted ranks); views `strength_category`, `packed` (the old theta-postflop value) and Pio's word (packed with the category at bit 24) | Fastest: 5-6 ns per hand against 30-53 ns (theta-data, theta-postflop) and 200 ns (hand_value); see below. Every old value is reproduced bit for bit (packed, Pio word) or in the same order and categories (theta-data, hand_value). |
| Suit isomorphism | theta-core `abstraction/iso.rs` (HRC canonical forms), theta-postflop `iso.rs` (board suit classes, Pio's profile) | both, one module `theta_cards::iso` (`iso/board.rs`) | Not two answers to one question: `tests/iso_agree.rs` shows the board's classes are HRC's order refined street by street (flop, then turn; on a river the turn and river together), on every flop and turn and 50,000 rivers. The board version also builds Pio's combo maps and prints Pio's profile, so it stays as it is. |
| Hand categories | theta-core `categories.rs` | moved; its evaluator is theta-cards' | |
| Equity | theta-postflop `equity.rs` (exact, `calc_eq`) | moved | theta-core's two- / three-way preflop equity reads the engine's precomputed tables and stays in theta-core (`rangetools`); there is no other Monte Carlo equity in theta. |
| Card removal / bunching | theta-postflop `bunching.rs` (counting + game weights), theta-core `mc/bunching.rs` (HRC's panel), theta-multiway `bunching.rs` (game weights) | the counting (`Bunching`, `rho`, default folds) and HRC's panel (generic over the engine's action and random generator) in `theta_cards::bunching`; the per-game weights and terminal kernels stay in the engines | |
| ICM | theta-core `equity.rs` (`icm_by_place`, `icm`, `icm_many`), theta-postflop `payoff::icm_equity` | theta-core's (`theta_payout::equity`); theta-postflop's `set_icm` now calls `icm_with_busted` (busted players share the bottom places, as before, live players by `icm`) | Same model; theta-postflop's own subset recursion summed in another order: largest difference 3.9e-16 of the prize pool over 3,200 random cases (`tests/postflop_icm.rs`); no golden or benchmark uses it. |
| MTT ICM, DE-ICM, field stacks, satellites | theta-core `mtt.rs`, `mtt_de.rs`, `mttstacks.rs`, `quad.rs`, `satellite.rs` | moved unchanged | |
| Bounties | theta-core `nash.rs` (`Bounty`, awards, pool), theta-cli (mystery value) | `theta_payout::bounty` | `awards` takes the bust list instead of the engine's `EndState`. |
| Tuning, threads, memory, system info, interrupts, HRC mode, Java maths, cache directory | theta-core `tuning.rs`, `resources.rs`, `sysinfo.rs`, `interrupt.rs`, `compat.rs`, `jmath.rs`, `native/mapped.rs::cache_dir` | moved to `theta-runtime` | `mc/progress.rs` stays in theta-core: it is the preflop Monte Carlo's progress, tied to its solver. |

theta-core, theta-postflop and theta-multiway re-export the modules under their old paths (`theta_core::cards`,
`theta_postflop::eval`, ...), so no caller changed; `theta_core::cards::parse_card` stays HRC's reader. Pio-specific
helpers stay where they were on top of theta-cards: `river_strength_pos` and the river order (theta-postflop
`river_order.rs`), `pio_cats`' 3- and 4-card board words and classifier (theta-upi).

## Disagreements found (kept as they were, for the owner)

1. **Card text.** theta-core's reader (HRC) accepts a suit only in lower case (`"AS"` is not a card);
   theta-postflop's / theta-multiway's (hiros) accept either case, and cut a non-ASCII character to its low byte
   before reading it (`"Łs"` reads as the ace of spades, `"Aţ"` as the ace of clubs); theta-api's board argument
   reads either case without that cut; Pio's board token is case-sensitive the other way round (upper-case rank,
   lower-case suit). All four kept; `crates/theta-api/tests/golden/cards.tsv` pins them.
2. **ICM with busted players.** theta-core's `icm` gives NaN to a zero stack when every place is paid
   (`0 / (0 + 0)`); theta-postflop's gave busted players an equal share of the bottom places. Kept both behaviours:
   `icm` unchanged, `icm_with_busted` for theta-postflop. Last-bit differences as above.
3. **Realization table directory.** theta-api's realization cache defaults to `~/.cache/theta/realize` on every
   system, not theta's cache directory (`~/Library/Caches/theta` on macOS, `%LOCALAPPDATA%` on Windows). Kept (the
   function is now `realize_tables_dir`, documented); moving it would move users' cached tables.
4. **Golden mask gaps (test only).** Two wall-clock values in `golden_api` were not masked in phase 0 (see Gates);
   masked now, four expected values changed, nothing re-recorded.
5. **Suit isomorphism, set-wise vs street-wise.** Not a disagreement once the streets are taken into account: the
   board's classes equal HRC's `boards_order` on every board checked, not the set-wise `suit_order` (which differs on
   turns and rivers, e.g. 2h2d2c / 2s). Both are kept for what they are used for.

## Evaluator equivalence

`scripts/eval-exhaustive.sh` (release, under the benchmark lock): all 2,598,960 five-card, 20,358,520 six-card
and 133,784,560 seven-card hands, theta-cards' strength against every old evaluator (frozen copies in
`crates/theta-cards/tests/eval_exhaustive.rs`): theta-core's (7 cards, bit for bit; the 7-card table's SHA-256 equals
the old build's, `98cdcde0...`), theta-postflop's and theta-multiway's packed value (5-7, bit for bit), Pio's words
(5-7, bit for bit as the packed view), theta-data's and `categories::hand_value` (one value per strength, strictly
increasing, same categories). **All agree.** 8.0 s and 13.2 s on 11 threads (two runs; the second on a loaded
machine). Log: [eval_exhaustive.log](eval_exhaustive.log). The normal suite runs 300,000 random hands of each size.

One thread, ns per hand (4 million random hands each, release):

| | 7 cards | 6 cards | 5 cards |
|---|---|---|---|
| theta-cards `evaluate` / `evaluate_n` (CardSet) | 5.0-6.4 | 6.0 | 8.5 |
| theta-cards `eval` (slice, packed view) | 11.9 | 9.3 | 12.1 |
| old theta-core `evaluate` (same code) | 5.1 | | |
| old theta-data | 30.4 | | |
| old theta-postflop / theta-multiway `eval` | 53.3 | 75.2 | 54.8 |
| old `categories::hand_value` | 208.1 | 234.8 | 199.4 |
| old Pio eval5/6/7 | 48.3 | 46.5 | 33.2 |

## Gates

| Gate | Result |
|---|---|
| 1 Exhaustive evaluator equivalence | pass, all 156,742,040 hands (above); sampled version in the suite |
| 2 Ranges | `golden_ranges` (recorded on e6332ce before any change): 5,763 range texts and 89 card-text cases identical; `fixed_range_parser`, `rangetools_fixtures`, `parse_fixtures` pass |
| 3 ICM, DE-ICM, bounties | `icm_matches_classic_bit_for_bit`, `icm_many_matches_one_at_a_time`, DE-ICM tests (theta-payout), `fgs_batch` and the HRC fixtures (theta-core) pass; FGS / MTT benchmark checksums unchanged |
| 4 Goldens | golden_api, golden_cli, golden_formats, UPI golden pass under fast-test and under `--release` (two timing masks added, below) |
| 5 theta-check | river_polar, river_srp, turn_srp PASS (value diff 0.001 / 0.070 / 0.010 % pot) |
| 5 Full suite | `cargo test --profile fast-test --workspace --no-fail-fast`: 140 binaries, **1,100 passed, 0 failed, 15 ignored** (phase 0: 1,100 / 0 / 13) |
| 6 Benchmarks | below |
| 7 check-arch | dup 0; theta-cards / theta-payout / theta-runtime exist and depend on nothing above theta-runtime |
| 8 Portability | `scripts/cross-check.sh`: all seven targets check (aarch64 / x86_64 macOS, x86_64 / aarch64 Linux, FreeBSD, Windows MSVC / GNU), after two script fixes (bash 3.2 empty array; no sccache in front of the C stub) |
| Docs | `scripts/check-docs.sh`: docs cover every operation and command |

**Golden masks (test-side only, phase 0 gaps).** Two outputs of `golden_api` were wall-clock values that phase 0
left unmasked: the report queue's estimate text ("Takes about 2 s", now "1 s": the report is faster) and the
read / write milliseconds of `saved_convert`'s text ("wrote 0 ms" became "1 ms" under load). Both are masked now
(the estimate text like its masked `seconds`; `N ms` in text lines as `<n> ms`), and only those four expected values
changed. No golden was re-recorded.

**nextest.** `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast`:
1,100 passed, 14 skipped, the same tests as `cargo test` (whose 15th ignored test is a doctest; `cargo test --doc`:
14 binaries, 0 run, 1 ignored). Test time on the same build, 4 tests / binaries at a time, machine shared with
other agents: **cargo test 894 s, nextest 443 s** (2.0x). Not parallel-safe under nextest: theta-upi's UPI
golden and its `show_regrets` unit test share `./output.txt` (a test group runs them one at a time).

**fast-test vs release.** The goldens give the same results under both profiles (golden_api, golden_formats,
golden_ranges, golden_cli, UPI golden, `eval_exhaustive`). Benchmark fingerprints: every case run with fast-test binaries (one repeat,
all but the long and concurrent ones; `fast_test_fingerprints.md`) has the release run's fingerprint, mc6 (multi-thread
Monte Carlo, never repeatable) excepted: 26 of 26.

### Benchmarks

`scripts/bench.sh run target-p1/release bench --reps 3 --skip-long` (all cases but fgs_ft9_3 / fgs_ft8nl_3, 12 and
4 minutes a repeat), then `compare` against phase 0: [compare_vs_phase0.txt](compare_vs_phase0.txt). **No
fingerprint changed** (mc6 excepted, never compared). 24 cases are flagged, nearly all for time: k72r +5.0 %, FGS
+5 to +21 %, nash6 +5.8 %, play_turn +13.6 %. The machine was not the one of phase 0: other agents had kept the load
at 20-170 for hours before (swap 6-11 GB), and the benchmark lock only waits for a one-minute load under 3.

To tell the change from the machine, the phase-0 code (e6332ce, the same build settings) was built and run in the
same window, alternating with this branch ([ab/](ab/)): **0 time flags** in either set.

| case | e6332ce today | phase 1 today | time | phase-0 baseline (2026-12-16 morning) |
|---|---|---|---|---|
| k72r | 117.65 s | 116.75 s | -0.8 % | 111.21 s |
| turn | 0.33 | 0.30 | -9.1 % | 0.28 |
| fgs_ft9_1 | 0.49 | 0.44 | -10.2 % | 0.41 |
| fgs_ft6_2 | 0.57 | 0.58 | +1.8 % | 0.52 |
| fgs_ft9_2 | 16.61 | 16.65 | +0.2 % | 15.16 |
| fgs_ft8nl_2 | 6.41 | 6.46 | +0.8 % | 5.83 |
| fgs_ft6_3 | 10.24 | 10.37 | +1.3 % | 9.31 |
| conc_fgs4 | 76.91 | 76.14 | -1.0 % | 70.17 |
| play_turn | 1.24 | 1.15 | -7.3 % | 1.10 |
| nash6 | 1.77 | 1.63 | -7.9 % | 1.54 |
| fgs_ft6ko_3 | 13.33 | 11.06 | -17.0 % | 10.17 |
| conc_nash6_4 | 5.70 | 4.74 | -16.8 % | 4.14 |
| mc6_det | 3.13 | 3.14 | +0.3 % | 3.09 |
| report (full run only) | | 66.63 | -2.0 % vs phase 0 | 68.02 |

Memory: peak RSS is flagged for the tiny processes (river, river2k, play_river: 2.7 -> 3.0 MB) and conc_turn4
(+2.5 %), in the A/B as well. The physical footprint (private memory) is unchanged (conc_turn4: 25.4 MB a process
in both builds): theta-postflop's processes now read the evaluator's 512 KB seven-card table, which is part of the
binary (clean, file-backed, shared between processes) and counts in RSS once touched; its old evaluator computed
without a table. `save` was +2.3 % in the A/B and -0.1 % in the full run (noise). Decide whether RSS of the table
pages should count against the 2 % rule (the owner's call).


## Architecture checklist

`scripts/check-arch.sh` (dup and layer rules updated for the foundation crates): **55 -> 32** violations; duplicate
foundations **20 -> 0**; deps 14 -> 11 (the three "target crate does not exist" items for theta-cards / theta-payout /
theta-runtime are gone; no foundation crate depends on a higher layer). The remaining 32 (later phases):
[arch_violations.txt](arch_violations.txt).

## Lines

Code (`.rs`, not tests): +2,366 / -3,110 (the duplicates removed: three copies of the card, range and evaluator
modules, theta-data's and Pio's evaluators, theta-postflop's ICM, bunching split). Tests: +1,615 (the frozen old
evaluators, the iso agreement, the ICM comparison, `golden_ranges`), plus the recorded range inputs.
