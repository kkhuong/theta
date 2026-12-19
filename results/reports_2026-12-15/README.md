# Reports, turn cards and preflop checks after GTOpen (stream W28 "reports", 2026-12-15)

GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0) was read for behaviour only (docs/using_gtopen.md,
docs/technical_reference.md, docs/preflop_balanced_model.md). Every feature below is theta's own code, credited to
GTOpen in the file headers. Player models (W27) and 3-way postflop are not part of this stream.

## What was built

| Item | Operation / argument | GUI | Tests |
|---|---|---|---|
| 1. "In short" | `postflop_report` result `in_short` (`report_summary.rs`) | Flop report: folding block on top, flops are links | `report_summary::tests::plain_words_from_the_report_numbers`, `report_queue` test (on a real report) |
| 2. Time estimate | `report_queue` `estimate` ("Takes about" same spot / "Takes roughly" any spot / nothing) | under the report form | `report_queue::tests::one_at_a_time_remove_stop_and_estimate`, `durations` |
| 3. Queue | `report_queue` add / list / remove / stop / result; waiting reports and paces in `report_queue.json` (solve cache dir) | Run / Add to queue, waiting list with ×, STOP | same test (one at a time, ×, STOP stops only the running one and the next finishes) |
| 4. Turn cards | `postflop_turn_cards` (`turn_cards.rs`) | Postflop: Turn cards… at the turn card and at turn decisions (`turncards.js`) | 3 classifier tests card by card (Kh7d2c, 9h8h4c, Ac5c4c, 7c7d2h, 7c7h2h, KsQdJc, with suit and straight-window counts) + `operation_groups_a_solved_flop` |
| 5. Standard report sizes | `postflop_report` `standard_sizes: true` | tick box (on by default) | estimate test (standard vs own sizes are different spots) |
| 6. Lines never played | `nash` decisions: `reached`, `reached_text`, `not_a_strategy`, `led_off`, `study` (hook for W27's player models) (`nash/rare.rs`) | Preflop: "Reached", note + How to study this line (raises `theta:player-model`) | `nash::rare::tests`, `tests/reports.rs::lines_the_solution_never_plays` |
| 7. Raise sizes that follow the action | general tree `caller_extra`, `seat_sizes` (`theta-core/src/tree.rs`) | Cash, Advanced tree: callers' money, opens / 3-bets / 4-bets by seat | `tree::tests::sizes_follow_the_action`, `tests/reports.rs::raise_sizes_follow_the_action_in_the_tree` |
| 8. Memory / GPU check | `preflop_memory` (`preflop_memory.rs`) | Preflop: memory line under the form | `preflop_memory::tests`, `tests/reports.rs::memory_check_before_a_preflop_build` |

What theta already had for item 7: per-limper / per-caller terms in HRC's notation (`"2.3bb + 1bb"`, `"2.5x + 1x"`),
out-of-position 3-bet / 4-bet / 5-bet sizes, and own opens for BU / SB / BB. Added: `caller_extra` (what the callers
really put in, short all-in calls counted for what they put in) and `seat_sizes` for any seat.

## Raise sizes: the exact checks

6-max, 1000 bb deep (no size reaches the all-in threshold), open 3 bb, 3-bet 3x in position and 4x out, 4-bet 2.2x /
2.5x, flats [0, 2, 1, 0, 0], no ante (ante structure: none), `caller_extra` 1 vs 0, Monte Carlo tree via
`tree_preview`:

| Line | caller_extra 0 (HRC) | caller_extra 1 |
|---|---|---|
| UTG R3, HJ F, CO F, BU 3-bets | R9 | R9 |
| UTG R3, HJ C3, CO C3, BU 3-bets | R9 | R15 |
| same, BU F, SB 3-bets (out of position) | R12 | R18 |
| CO short all-in caller (2 bb): BU 3-bets (`theta-core` test) | 9 | 9 + 3 + 2 = 14 (`"3x + 1x"`: 15) |
| UTG R3, BU R9, SB C9, BB F, UTG 4-bets (2.5x OOP) | 22.5 | 31.5 |
| `seat_sizes` CO open 2.5; SB 3-bet 5x over two callers | | R2.5; R21 |

The two trees have the same decision and end counts and the same number of actions at every decision.

## Memory check against peak RSS

`memory.sh memory_cases.txt` (here) reruns it.

`preflop_memory` estimate vs `/usr/bin/time -l theta call nash` maximum resident set size (M3 Pro 18 GB, release
build, `THETA_CACHE=off THETA_TUNE=off`, all threads unless noted; no ante in any of them, blinds 0.5 / 1):

| Game | Engine | Estimate | Peak RSS | Est / RSS |
|---|---|---|---|---|
| HU 20 bb push/fold, 200 iterations | enumerated | 9.5 MB | 7.8 MB | 1.21 |
| 3-handed 30 bb push/fold, 100 iterations | enumerated | 240.3 MB | 238.2 MB | 1.01 |
| HU 100 bb simple tree (opens 2/2.5/3/4 bb, 3-bets 2.5/3/4x, 4-bets 2/2.5x, 5-bet 2x, flats 1 each), 50 it | enumerated | 15.3 MB | 15.1 MB | 1.01 |
| 3-handed 60 bb simple tree (opens 2/2.5/3, 3-bets 2.5/3/4x, 4-bets 2/2.5x, flats 1,1,1,1,0), 30 it | enumerated | 337.8 MB | 382.6 MB | 0.88 |
| HU 100 bb simple (2.5bb, 3x, 2.2x) + basic postflop, 300k deals | Monte Carlo | 639.4 MB | 630.7 MB | 1.01 |
| HU 100 bb simple (2/2.5/3bb, 3/4x, 2.2x) + basic postflop, 300k deals | Monte Carlo | 656.1 MB | 657.6 MB | 1.00 |
| 3-handed 40 bb simple (2.2bb, 3x, all-in) + basic postflop, 300k deals | Monte Carlo | 640.3 MB | 628.8 MB | 1.02 |
| HU 100 bb simple, no postflop, 100k deals | Monte Carlo | 9.0 MB | 8.4 MB | 1.08 |

Calibration (from the first pass of the same runs): the program alone is about 8 MB; 3wh as loaded about 220 MB
(a three-handed push/fold solve peaks at 238 MB against 7.8 MB heads-up); with postflop play the Monte Carlo peak is
the counted lookup tables x 1.53 (the abstraction files are read whole before they are parsed; 1.51 to 1.55 on three
trees). Before calibration the estimate was 0.48x to 3.3x. The enumerated per-node price undercounts the
three-handed tree with many sizes by 12 % (three-way end tables; the split of end nodes into two- and three-way is a
guess from the seat count).

**GPU.** theta's Metal path is the postflop DCFR kernel only; neither preflop engine has a GPU path, so
`solve_on` is always `"cpu"` and the chunked "large-game" GPU mode was not built: there is no GPU preflop solver to
split, and a new one could only ship with CPU agreement tests and a measured speed-up (CLAUDE.md). The check reports
the GPU (Apple M3 Pro, 14 cores, unified memory) and says why the game solves on the CPU.

## Lines the solution never plays (example)

Heads-up 10 bb push/fold (blinds 0.5 / 1, no ante), the SB locked to push AA 10 %: the BB's decision facing the push is
reached 6 x 0.1 / 1326 = 0.045 % of the time: `reached_text` `<0.1%`, `not_a_strategy`, `led_off` SB's push.
Unlocked, the BB faces a push more than 30 % of the time (a strategy).

## GUI smoke (jsdom, no browser)

`smoke.mjs` here (`node smoke.mjs report|turn|preflop`, with jsdom 24.1.3 installed next to it and a theta-server on
port 8813):
`report` (Run, Add to queue twice, × on the last, STOP: the next report starts and finishes, In short drawn, "Takes
about 30 s" / "Takes roughly"), `turn` (9h8h4c spot solved, check-check, Turn cards…: six groups, 20 overcards),
`preflop` (memory line: "needs about 117 MB of RAM (of 19.3 GB, 4.0 GB free) · GPU memory: none (solves on the
CPU)"). No runtime errors. Not seen on screen: the rare-line note on the Preflop page (it needs a decision reached
under 0.1 %), the layout of the new blocks.

## Test run

`CARGO_TARGET_DIR=target-reports cargo test --release -j 2 --workspace --no-fail-fast` (2026-12-15, with W16 and W27 work in the tree):
1062 passed, 0 failed, 11 ignored, after adding `app/js/turncards.js` to the server's embedded assets (the first run failed only
`every_web_file_is_embedded` for it). `scripts/check-docs.sh`: every operation and command documented.
