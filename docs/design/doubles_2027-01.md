# Doubles in Theta, 1 January 2027

Every job that main (`789074aee`) does in more than one place, found by reading the functions of all crates and of the app with that one question, and by
`scripts/check-copies.mjs`. Worst first: what already answers differently, then what will. Line numbers are of that commit.

- **Stays**: the place the others become. `docs/ONE_PLACE.md` names it. **Size**: lines that go, about.
- **Whose**: open branches that touch a file of the row; it is done after they landed. `free`: no open branch. `done`: mended with this list.
  Short names: fixes = theta-fixes-app, better = better-practice, answer = answer-quality, exact = exact-spot, limits = game-limits, error = error-type,
  hrc = both drop-hrc, rare = rare-spots, size = size-models, 3way = threeway-study.
- "Shown" was run on this commit; "read" was seen in the code and not run.
- Not read: theta-pio (Pio's own behaviour, a compatibility crate) and the references and tests beyond what the detector says of them.

## A. They differ today: a bug for somebody

| # | Job | Places | The input that shows it | Stays | Size | Whose |
|---|---|---|---|---|---|---|
| A1 | How many cards a board has | study/mode.rs:74 `board_cards` (text length / 2), study/spots.rs:1119 (the same again), study/spots/lock.rs:223 (suit letters), js bunchingform.js:15, multiwaysettings.js:13, postflopsettings.js:16 (length / 2), autosizingmodel.js:52, study/postflop.rs:52 `board_arg` (reads the cards) | Shown: `postflop_solve` takes the board `Kh,7d,2c`, counts 4 cards and aims at 0.5 % of the pot and 1,200 iterations, a turn's; `Kh7d2c` gets a flop's 0.05 % and 2,000. 77 iterations instead of 283, called converged | `theta-cards` `parse_board(..).len()`; js `boardCards(..).length` | 25 | limits, error (mode.rs); better, 3way, answer, exact, hrc (spots.rs) |
| A2 | A pasted list of amounts | js tourney.js:57 `parseStacks`, payouts.js:125 `numbersIn`, importer.js:39, bubble.js:18, icm.js:16, preflopsettings.js:49, reportsettings.js:15, laddermodel.js:33 | Shown: stacks `500,300,200` on the Tournament form are one stack of 500,300,200; `200,100,50` are 200,100 and 50. Prizes `1,500 1,000` on the Import page are 1, 500, 1 and 0 | fixes' `js/typed.js` (`readList`); percentages keep one reader of their own | 40 | fixes does the first five; limits, rare (preflopsettings); reportsettings free |
| A3 | A range as text | theta-cards range.rs `parse_range`, combo_range.rs (Pio's), library/gtow.rs:26 `range_from_text`, api/nash/args.rs:75 `combo_weights`, study/postflop.rs:95 `range_weights`, js hand.js:160 | Shown: `AsKs:0.5, AKs` on Kh7d2c is 2.5 combos for `hand_categories` and 3 for `postflop_solve`. `AKs:2` is refused by `gtow_range` and `postflop_solve`, and left out with a warning by `equity` and `range`. Read: `combo_weights` adds the two (AsKs 1.5) | one reader of 1,326 weights in theta-cards (a later part replaces an earlier one; out of 0..1 is refused), HRC's and Pio's notations as its two grammars | 150 | hrc, fixes (gtow.rs, range.rs); answer, exact (args.rs) |
| A4 | Seconds as text, app | js postflop.js:1819, report.js:427, simsreport.js:531, preflop.js:54, multiway.js:34, autosizingmodel.js:201; study/report_queue.rs:258 | Shown: 119.7 s is `1:60` in all five; 7,500 s is `125:00` on the 2-way and 3-way pages, `2 h 5 min` on the others, `2h 5min` in the Sims reports | a new `fmt.time` in js/ui.js | 12 | fixes, and 3way, answer, limits, rare |
| A5 | Grading a choice | study/postflop.rs:676, js trainer.js:20 (twins), preflop/grade.rs:31 | Shown in js, read in Rust: an action the solve never plays, without an EV, is `mistake` in the trainer and `close` in `postflop_quiz` (a missing EV counts as no loss). grade.rs has other bounds (a mix from 10 %, not 5 %): a choice taken 8 % of the time is a mistake in Play and `ok` in the quiz | preflop/grade.rs; the app asks the server | 45 | better has done it: gone when it lands |
| A6 | Big blinds as text | study/myhands.rs:874, study/practice.rs:360 (a copy), play/session.rs:522, api/simslib.rs:265, api/nash/preview.rs:57, library/units.rs:176, library/sims/line.rs:142, js simsmodel `bb`, playmodel `amount`, practicemodel `bb` | Read: 7.25 is `7.2bb` in Play's action labels (one decimal, half to even) and `7.25bb` in the app beside them and in My hands | one `fmt_bb` in theta-runtime `amount` | 50 | better takes away two (myhands.rs, practice.rs); then error, hrc, limits |
| A7 | Blinds and ante as text, and read | js tourney.js:287, playmodel.js:51, usedmodel.js:26; play/session.rs:1707, library/units.rs:186. Readers: tourney.js:303, playmodel.js:62 | Shown: everybody's ante of 25 is `100(25)/200(25)`, and `100/200 (25 each)` under "Solved with"; an ante that is not given is `(?)` or `(ante not given)`; `1K/2K` is read on the Tournament form and refused in Play | tourney.js `blindsText`; fixes' `readBlinds` | 40 | fixes, better, limits, rare |
| A8 | A small frequency as text | js ui.js `fmt.pct`, `fmt.pct1`, simsmodel.js:131, practicemodel.js:50, simsreportmodel.js:358, simslibrary.js:29, plots.js:13; preflop/rare.rs:58 | Shown: 0.04 % is `<0.1%` on the Sims screen and `0.0%` in the tables and in Practice; 0.49 % is `0.5%`, and `<1%` in a report's bars | simsmodel `pct` (never `0.0%` for what is played), a `short` form for bars | 20 | answer, exact, rare, fixes, better |
| A9 | The home folder | runtime/cache.rs (3 times), runtime/tuning.rs:596, study/models/mod.rs:93 (a copy of the tuning file's folder), server/files.rs:48, update/release.rs:49, history/vault.rs:15 | Shown: with an empty `HOME` the solve cache was written into `.cache/theta` of the current folder; tuning.rs reads an empty one as none | `theta_runtime::cache::home` | 15 | cache.rs, vault.rs done; the rest error, hrc, better, size |
| A10 | Order of actions in a list | js actions.js `decorate`, study/practice.rs:224 `rank`, study/patterns.rs:134 `key_order`, postflop/why.rs `loudness` and myhands.rs:1184, js librarymodel.js:114 | Read: `postflop_patterns` lists check, fold, call, small bets, big bets, all-in; the owner's order is the reverse, and the other lists have it | `rank` on the action's kind and size, in spots/action.rs | 45 | better, hrc, limits, 3way |
| A11 | A card in a path ("9d") | study/spots/ladder.rs:194, spots/lock.rs:228, postflop/line.rs:46, js simsmodel.js:174 | Read: ladder.rs took a lower-case rank, lock.rs does not | spots/lock.rs `is_card`, then theta-cards | 8 | ladder.rs done; error, answer, better |
| A12 | "Played at all" and "rare" | postflop/why.rs:144 0.05, preflop/nash/three_way.rs:27 0.02 and :30 1e-5, preflop/rare.rs:20 0.001, tolerances.rs 0.005, js simspost.js:273 0.05, `0.0005` written out in rangeviewer, pftree, nodelock, preflop.js, simspre.js | Different on purpose in part, but under the same names (`PLAYED` is 5 % and 2 %, `RARE` 0.1 % and 0.001 %) and without a reason at the number | named by what each is for, one list in Rust and one in js/defaults.js | 10 | answer, exact, rare |

## B. The same answer today, in several places

Money, rules, solves. A rule changed in one place and not in the others gives wrong answers without an error.

| # | Job | Places | Stays | Size | Whose |
|---|---|---|---|---|---|
| B1 | Side pots: levels, who contests, uncalled bets, busts, rake, odd chips | preflop/betting.rs `end_state`, postflop/multiway/payoff.rs:193 `end_state`, history/writer.rs:226 `pots` (70 lines each, nearly alike); play/rules.rs `finish` for two | one function in theta-cards `pots.rs` over (put in, folded, strength), rake as a closure; it gives each pot, so that the writer needs no walk of its own | 150 | hrc, error, 3way |
| B2 | The betting rules: smallest raise, reopening, who acts next | postflop/betting_rules.rs, preflop/betting.rs `least_raise`, play/rules.rs `legal` | betting_rules.rs (it takes any number of players), moved to theta-cards; HRC's rule goes with the mode | 200 | hrc, limits, error |
| B3 | A strategy from its sums: negative to 0, by the total, even where there is none | postflop/save.rs:244 `average`, warm.rs:258 and :386, solver.rs:2134, model_lock.rs, multiway/solver.rs:1178, preflop/play_matrix.rs:259 and :295; `normalise` in solver.rs | `save.rs: average` as `normalise`, beside `regret_match` | 60 | size adds two more; error, answer, exact |
| B4 | A `.theta`'s numbers written and read: `put_f32s`, `put_u16s`, `planes`, `unplanes`, `quantize`, chunks, `read`, `save` | postflop/save.rs, postflop/multiway/save.rs, save/native.rs (three of each) | a module of theta-save or theta-runtime `stored`; BEFORE the format is frozen in mid January | 400 | error, limits, hrc, answer, exact, rare |
| B5 | A decision of a hand named by path or number | api/nash.rs:58, nash/branch.rs:150, nash/session.rs:201 and :353, nash/plots.rs:109, nash/montecarlo.rs:46 and :76, api/tools.rs:160, nash/saved_line.rs:47, nash/selection.rs:130; the action of one: nash.rs, plots.rs:124, session.rs:216 and :368 | nash/selection.rs over its trait `Shape` | 130 | answer, exact, hrc, limits, rare |
| B6 | The best response of the player with a read, and of the other | postflop/rnr_walk.rs:331 and :406 (`hero_values`, `villain_values`), :509 and fast.rs:741 | one walk with the side as an argument, measured before (a hot loop) | 90 | error |
| B7 | The two fits of a player model by folds and by EV | study/models/postflop.rs:190, :371, :424 | one loop over sizes, the loss as an argument | 40 | size |
| B8 | A norm of the opponents' hands (multiway) | postflop/multiway/solver.rs:844 and :1004, 3way's study.rs:286 | `compatible_on` | 30 | 3way, size, error |
| B9 | Interpolation in a curve of values | postflop/realize.rs:180, preflop/realize.rs:323 (`value_at`), preflop/continuation.rs:190 and :232 | theta-payout, where curves are made | 40 | hrc, error |
| B10 | Values of a net for a flop (chip EV, ICM, tournament) | preflop/realize/leafnet.rs:349, :373, :416; `rows` and `rows3`; `strength`, `class_share` in leafnet.rs and leafnet3.rs; `class_share` again in realize.rs:464 and fgs/review.rs:256 | one `predict` with the features as an argument; `class_share` in theta-cards hands.rs | 90 | hrc |
| B11 | How often a range takes each action | postflop/settle.rs:293, exploit.rs:347 | settle.rs (an empty range gives none) | 10 | error |
| B12 | The postflop inputs' `bounty_of`, `hands_of` | save/inputs.rs:474 and :392, study/spots/resolved.rs:129, postflop/inputs.rs:112 | save/inputs.rs; a `From` of theta-payout for bounties | 30 | answer, exact, hrc, error, better |
| B12b | Structs that say the same: bet caps (five), a hand's end, payoffs, tree sizes, a file's index | `Caps` in postflop/inputs.rs:68, multiway/inputs.rs:42, save/inputs.rs:105, `StreetCaps` in postflop/tree.rs:266, and multiway/tree.rs:38 with preflop/tree/caps.rs:35; `HandEnd` and `EndState`; save/inputs.rs:122 `Payoffs` and resolved.rs:69 `Model`; `Menu` and `StreetSizes`; `Index` in postflop/save.rs:702 and save/native.rs:686 | the engine's, which the file's uses; with B4, before the format is frozen | 120 | error, limits, hrc, answer, exact, rare, better |
| B13 | The net of a flop subset: `FLOPS44` | preflop/realize.rs:44, study/postflop.rs:807 | realize.rs | 12 | hrc, better, limits |
| B14 | The 1,755 flops with their counts | study/flopsets.rs:22, api/datagen/draw.rs:352, cards/iso.rs `canonical_boards(1)` | iso.rs with the counts; the order of draw.rs is frozen with its data | 40 | better, hrc |
| B15 | A flop's texture | study/postflop.rs:822, flopsets.rs:61 `order_key`, js simsreportmodel.js:76, study/turn_cards.rs:60 and js simsreportmodel.js:57 (groups of a card) | the server's; the app shows what the answer says | 70 | better, 3way, limits |
| B16 | Random numbers, SplitMix64 | api/gui/mttstacks.rs:73, api/datagen/draw.rs:31, play/session.rs:415, study/practice.rs:260, preflop/mc.rs:212, postflop/multiway/run.rs:82; the dither seeds fp8.rs:56 and tree.rs:1389 | theta-runtime `random.rs` (new); each keeps its seeds, for the goldens | 50 | hrc, better, error |
| B17 | The GPU twins: Metal and CubeCL plans, `exploitability`, `eval_terminal`, buffers, `block_on` | gpu_multiway.rs and gpu_multiway_cubecl.rs; gpu_cubecl.rs, flat.rs, sweep.rs; `new_buffer` in mc_gpu/metal.rs, nash_gpu/metal.rs, fgs/gpu/metal.rs; `block_on` in gpu_cubecl.rs:2022, gpu_multiway_cubecl.rs:1661, runtime/cubecl_device.rs:15 | the driver around the kernels once, over a trait; kernels stay two (they are tested as twins); `block_on` of theta-runtime | 300 | error, hrc |
| B18 | HRC's Java number formats | `java_fixed` in nash/branch.rs:388 and mc/memory.rs:272, `java_two_decimals` writer.rs:175, library/jfmt.rs:113 `fixed`; `stream_sum` in payout/mttstacks.rs, library/structure.rs, fgs/review.rs, payout/mtt.rs | theta-runtime `jmath.rs`; what is left when the mode is gone | 90 | hrc |
| B19 | The hand histories' readers | history/sites/*.rs: fourteen `parse` with the same 60 to 100 lines (seats, blinds, board, actions) | a walk over lines with a table of each site's words. They are ports, checked line by line against HRC: only with every sample hand | 1,500 | hrc |

Words and cards.

| # | Job | Places | Stays | Size | Whose |
|---|---|---|---|---|---|
| B20 | A card's and a combo's name | cards.rs `card_name` and `card_str` (the same), study/postflop.rs:68 and :75, flopsets.rs:16, patterns.rs, turn_cards.rs, play/session.rs:483, datagen/arrays.rs:105 | cards.rs `card_str`, `combo_str` | 45 | patterns.rs, turn_cards.rs done; better, error, 3way, limits |
| B21 | The class of two cards, and the 169 names in the order of a grid | study/spots.rs:407 and :442, library/sims/mod.rs:323, cards/combo_range.rs:180, play/session.rs:492; js: index in range.js:70, exploit.js:25, postflop.js:1741, solve.js:55, hand.js:152, name in simsmodel.js:77, boardview.js:18, nodelock.js:20 | theta-cards `class_of_cards`, `grid_class_name`; js/range.js `classOfCombo`, `CLASS_NAMES` | 110 | answer, exact, fixes, rare, size, better |
| B22 | A combo's index, the combos of a class, means by class, app | js range.js:42, :143, :160; exploit.js:34 and postflop.js:1750 `pioIndex`; nodelock.js:30; rangeviewer.js:833; nodecmds.js | js/range.js | 45 | nodecmds.js done; fixes, size, answer, exact |
| B23 | A board's picker and its cards drawn | js boardview.js:28, spotparts.js:29, handkit.js:294 (fields); play.js:32, practice.js:45, simscreen.js:66, spotparts.js:14, simsreport.js:38, rangeviewer.js:771, practicemodel.js:37, nodelock.js:49 (cards) | spotparts.js `boardPicker`, `cardEl` with a size | 110 | fixes, better, answer, exact, rare |
| B24 | Board text to cards, app | js simsmodel.js:183, boardview.js:24, handkit.js:291, spotparts.js:33, postflop.js:1739, nodelock.js:41 | simsmodel.js `boardCards` | 15 | fixes, answer, exact, rare |
| B25 | A date from days since 1970 (Hinnant's formula) | runtime/stored.rs:185, play/session.rs:1763, study/models/mod.rs:592, update/code.rs:170, history/tracker.rs:91, writer.rs:855, jdate.rs:751; the way back: jdate.rs:53, api/tracker.rs:90 | theta-runtime `dates.rs` (new) | 100 | error, better, size, hrc |
| B26 | Now, as seconds since 1970 | about 30 places with `duration_since(UNIX_EPOCH)` | the same `dates.rs` | 30 | many |
| B27 | Rounding to so many places | `round`, `r3`, `r4`, `r5`, `r6`, `round4`, `num` in eleven files of theta-study and library, and about sixty times written out | flop_report.rs `round`, moved to theta-runtime | 60 | many |
| B28 | An action in words | `action_label` in api/bunching.rs:70 and study/linestats.rs:196; myhands.rs:858, :887, :921; play/session.rs:498; `player_index` in spots/exploit.rs:56 and models/postflop.rs:31 | spots/action.rs for an answer; linestats.rs for HRC's words | 50 | hrc, limits, answer, exact, rare, better, size |
| B29 | A report's action keys in words | study/patterns.rs, study/report_summary.rs | report_summary.rs `short_key`, `verb` | 25 | done |
| B30 | SHA-256 as hex, base64 | api/cache/sums.rs, datagen/mixes.rs:354, hub.rs:107, source_id.rs:164 (stays: build.rs compiles it alone), cache.rs:848; base64 in arrays.rs, hub.rs, update/code.rs:27 (URL form) | mixes.rs and arrays.rs; better a `digest.rs` in theta-runtime | 40 | hub.rs's base64 done; error |
| B31 | FNV-1a | postflop/tree.rs:145, preflop/native/mapped.rs:149, preflop/realize.rs:1530, runtime/tuning.rs:626, study/spots/cfr_tree.rs:14 | theta-runtime; the values are in cache names and files | 20 | many |
| B32 | `median` | postflop/convergence.rs:153, study/models/vault.rs:328, api/tune.rs:368; quantiles in datagen/pilot.rs:26, play/lib.rs:382 | theta-runtime | 20 | size |
| B33 | Work spread over the cores, answers in order | preflop/fgs.rs:1809, preflop/nash/folded.rs:54, api/nash/montecarlo.rs:1045, fgs/review.rs:1018 | theta-runtime `resources.rs` | 70 | hrc, answer, exact, rare |

The app's parts, and programs.

| # | Job | Places | Stays | Size | Whose |
|---|---|---|---|---|---|
| B34 | An SVG element | js exploit.js:320, study.js:19, linechart.js:20, samplers.js:183, mttstacks.js:16, simspost.js:193, brand.js, play.js, myhands.js, ui.js | ui.js `svg` (new) | 30 | fixes, size, answer, exact |
| B35 | `1st`, `2nd`; `8-max`; megabytes; trailing zeros | `ordinal` in simstourney.js:33, spot.js:130, tourney.js:115; librarymodel.js:37 and library/sims/mod.rs:513; postflop.js:1818, multiway.js:33, about.js:11, filebrowser.js:18; `trim` in simsmodel.js:100, linechart.js:38, simscreen.js:501, answerunit.js:47 | ui.js `fmt` | 30 | fixes, limits, hrc |
| B36 | A card's ink on a colour | actions.js:19, simspost.js:401 | actions.js | 8 | answer, exact |
| B37 | Opening folded settings to show a field | advanced.js:194, ui.js:276 | ui.js | 5 | fixes, limits |
| B38 | A file's extension, a download | handkit.js, handtools.js, files.js:140, solve.js:532; filebrowser.js:29, handkit.js:209 | handkit.js `extOf`, filebrowser.js `downloadFile` | 12 | handtools.js, handkit.js done; fixes, rare |
| B39 | Copying a file whole through a temporary one | runtime/cache.rs:85, files.rs | files.rs `write_whole_with` | 8 | done |
| B40 | HRC's data folders | hrc/data.rs:10, preflop/native/mod.rs:311 | native | 9 | done |
| B41 | The library's folders of ranges and of structures | library/ranges.rs and structure.rs: `from_json`, `to_gson`, `string`, `add_custom_*`; gui/library.rs:94 and :118; `bounty_name` in api/library.rs:21 and gui/library.rs:86 | organize.rs's trait `Folder` | 120 | hrc |
| B42 | The command line's optional arguments; the measuring programs | cli/main.rs:987 (rare), :1614, :2050; theta-check's four programs (`canon`, `solve_*`) | one `put` of optional fields; a lib of theta-check | 150 | rare, answer; theta-check free |
| B43 | The tuning's classes | api/tune/preflop.rs:213, preflop_mc.rs:55, preflop_fgs.rs:126, flops.rs:239, device.rs:695 (the race of two devices and its record) | device.rs, over a closure | 150 | free, with a Mac to measure on |
| B44 | Ready-made settings: `onOff`, `bool`, blank | js pagesettings.js, multiwaysettings.js, preflopsettings.js, postflopsettings.js | advancedmodel.js | 15 | limits, rare |

## C. Two on purpose

The checked variants that the unsafe gate asks for (postflop/arena_checked.rs, sweep.rs `showdown_into_checked`, the `*_ref` and `*_unguarded` of fp8.rs,
simd.rs and tree.rs), the references and brute-force judges, `icm_by_place_classic`, the 1-player-at-a-time forms of lanes (lanes.rs beside sweep.rs, mtt_de
`on_field_lanes` beside `on_field`), the Metal and CubeCL kernels themselves, and the Java ports as long as HRC's mode is there. Each has a test that
compares it with its twin; they are in the counts (`copied` in `scripts/repeats_counts.txt`) and are not worked off.

## Order

1. A1, before anything else: one line in study/mode.rs, and it decides how exact a solve is.
2. B4 before the format is frozen.
3. A2, A4, A7 and A8 with or right after theta-fixes-app; B3 inside theta-size-models, before it lands.
4. B1 and B2 when both HRC branches have landed.
