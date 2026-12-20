# BB ante: blind first by default (2026-12-16)

Kevin's request (2026-12-16): the rooms he plays post the big blind first, then the BB ante (the 2024 TDA
recommendation). theta's default BB-ante order is now **blind first**; **ante first** stays an option everywhere.
A deliberate, approved external change.

## What the order changes

Only a big blind **short of blind + ante** posts differently. Example: 1.5bb behind at a 1bb blind + 1bb BB ante.

| Order | Blind (live) | Ante (dead) | Starting pot | Small blind (0.5bb posted) |
|---|---|---|---|---|
| blind first (`bb_blind_first`, Play `bb`, the default) | 1bb | 0.5bb | 2bb | faces 0.5bb more: call or fold |
| ante first (`bb_ante_first`) | 0.5bb | 1bb | 2bb | already matches 0.5bb: the hand runs out |

With a big blind that covers both, the chips and every answer are the same; only the order of the posting lines
(hand log, hand history) differs.

## Where

| Place | Before | Now |
|---|---|---|
| App spot form (`spot.js` `defaultForm`, `spotform.js`) | "Ante first" preselected; note "before the blind" | "Blind first" preselected and first, "Ante first" one click away; the note says "after the blind" and that the order matters only when the BB is short of blind + ante. A form without an order sends `bb_blind_first`. A form stored before this change is reset once to blind first (store key `preflop.bbBlindFirst`): its `ante_first` was the old default, not a choice. Imported setups keep their explicit order both ways. Summary line: "BB ante" (blind first), "BB ante, ante first". |
| Play (`theta-play` `rules::AnteType`) | `bb` = ante before the blind | `bb` = blind first (also read as `bb_blind_first`); new `bb_ante_first`. Live preset, `live` tournament preset and a level's `bb` post blind first. |
| Play app setup (`play.js`) | Live hint "posted before the blind"; custom: Both / BB ante; levels: none / each player / BB ante | Live hint "posted after the blind"; custom adds "BB ante, ante first"; levels add "BB ante, ante first"; pasted CSV `bb_ante_first` / `bb-ante-first` kept |
| Play CSV levels (`tournament.rs`) | `bb` | also `bb_blind_first`, `bb-blind-first`, `bb_ante_first`, `bb-ante-first` |
| `play_new` schema (`theta-api/src/play.rs`) | live "posted before the blind"; `ante_type` none/regular/bb | live "posted after the blind"; `ante_type` none/regular/bb/bb_blind_first/bb_ante_first, with the short-BB note |
| `theta play` CLI | help said "before the blind"; `--ante-type` regular/bb | help says "after the blind"; `--ante-type bb-ante-first` (or `bb_ante_first`) works |
| `theta nash --ante-type` help | — | adds that the two orders differ only for a short BB and that live rooms post the blind first (the default stays `regular`: no BB-ante default) |
| `nash` API | `ante_type` default `regular`, BB orders explicit | unchanged: the API takes the order given |
| HRC files (theta-save / theta-hrc), HRC mode, theta-history | explicit mapping `BB_ANTE_ANTE_FIRST` / `BB_ANTE_BLIND_FIRST`; a missing `anteType` reads as `REGULAR` | untouched (nothing there defaults to a BB order) |
| Docs | USAGE, reference/play.md, GUI.md, operations.md (regenerated), soak.rs header | default, option, and the short-BB-only note |

Left as they are on purpose (explicit orders, results identical because no BB is short): the benchmark and check
fixtures (`scripts/bench.sh`, `scripts/build-native.sh`, `fgs_bench`, `plateau_preflop`, `fgs_batch`), the
`models_ops` test and the golden cases that pass `bb_ante_first` (`models_preflop`, `nash_fgs_depth1`,
`nash_pushfold_3way_icm`, `nash_leafnet_icm`): unchanged, as required. The USAGE `models` example now passes
`bb_blind_first` (20bb heads-up: the same answer).

## Golden re-records (each deliberate)

| Golden | Case | What changed | Why |
|---|---|---|---|
| golden_api | `play_session` | ante text "posted before the blind" -> "after the blind" (table, review, hand log, history "Ante setting"); in each hand's log the BB ante line moves after the blinds; the hand history's posting lines reorder (`$sha` / `$string_len` of the history string). Cards, actions, strategies, results unchanged. | the `live` preset relied on the old default |
| golden_api | `play_stateless_rules` | the same for a custom `ante_type: "bb"` (0.5bb BB ante on top): text and log order only | `bb` relied on the old default |
| golden_cli | `help_play` | `--ante` live "posted after the blind"; `--ante-type` lists `bb` (after the blind) and `bb-ante-first` | the help described the old default |
| golden_cli | `ops_json` | `play_new` schema: the live text, the `ante_type` enum (+ `bb_blind_first`, `bb_ante_first`) and its description, the tournament levels' ante types | the schema described the old default |
| golden_cli | `help_nash` | `--ante-type` help adds the short-BB note and that live rooms post the blind first (wording only; default still `regular`) | docs wording asked for in the same change |

No other golden_api case (53 in all) or golden_cli case changed. golden_formats, golden_ranges and theta-pio's
golden were not re-run here (see Gates); nothing they cover (file formats, range texts, UPI) was touched.

## Tests added

- `theta-play` `rules::tests::short_big_blind_blind_first_by_default`: 1.5bb BB at 1bb blind + 1bb ante: `bb`
  posts a live 1bb blind and 0.5bb ante (the SB may call or fold, no raise); `bb_ante_first` posts the whole ante
  and 0.5bb blind (runs out); `"bb"` and `"bb_blind_first"` read as blind first.
- `theta-play` `tests/play.rs` `bb_ante_default_is_blind_first`: the `live` setting and the `live` tournament preset
  use `bb`; a real session with a 300-chip stack at 100/200 + 200 ante posts the blind first for `bb` and
  `bb_blind_first` and the ante first for `bb_ante_first`. `ante_presets_pots_and_stacks` and
  `antes_regular_and_bb` updated to the new default with the ante-first case kept.
- `theta-play` `tournament::tests` CSV: `bb_ante_first`, `bb-blind-first`.
- `theta-preflop` `betting::tests::antes_and_rake`: the engine's `BigBlindBlindFirst` (the API's `bb_blind_first`)
  and `BigBlindAnteFirst` for the same short BB.
- App smoke (`results/gui_merge_2026-12-16/smoke`): `preflop` checks that the Final table preset's order control
  shows "Blind first" selected with "Ante first" offered, the note says "after the blind", and the solve request
  sends `"ante_type":"bb_blind_first"`; `w3-tournament` checks the default, Ante first ("before the blind") and back;
  `play` checks the Live hint and the custom "BB ante, ante first" option.

## Gates (fast-test, slot b, 2026-12-16)

| Gate | Result |
|---|---|
| theta-play nextest (all its tests) | 25 passed, 5 skipped (the `#[ignore]`d long matches) |
| golden_api | 53 cases pass after the two re-records |
| golden_cli | pass after the three re-records |
| theta-preflop `antes_and_rake` | pass |
| app smoke, every page (`node run.mjs`, server from this checkout) | 29/29 pages pass, 0 runtime errors |
| `scripts/check-docs.sh` | docs cover every operation and command |
| `scripts/check-arch.sh` | 10 violations, the same list as main (no new) |
| `scripts/slot.sh verify b` | the test binaries name only this checkout |
| full nextest workspace suite, doctests, theta-check | **not run**: stopped during the build by the crash guard (disk fell to 23 GB free, under the 25 GB floor; other slots' build folders hold most of it). Run them at merge (`scripts/integrate.sh`). |
