# theta-study

The study services (layer 3, [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)), moved out of theta-api in refactor
phase 4. They depend on the engines (theta-preflop, theta-postflop), the compatibility crates (theta-history),
theta-library and theta-runtime; never on theta-api or theta-play. theta-api's operations name them, list their
schemas and wrap their `Output`.

| Module | What (operations) |
|---|---|
| `postflop` | Hand categories (`hand_categories`), the node study (`postflop_study`), the quiz (`postflop_quiz`), flop reports (`postflop_report`: sets, by class, compare, standard sizes, villain model, cache) |
| `report_summary` | A report's "In short" sentences |
| `flopsets` | The 1,755 strategically different flops and their subsets |
| `best_size` | `postflop_best_size`: reports of the same spot with each size |
| `spots::auto_sizing` | `postflop_auto_sizing`: the best bet and raise sizes per street, player and kind from a rich menu (nodelocked EV loss, rounds), with each menu's EV / EQ / EQR and split of actions |
| `street_cards` | `postflop_turn_cards`, `postflop_river_cards`: the strategy by turn or river card, grouped by what the card does |
| `patterns` | `postflop_patterns`: study patterns of a spot family: a flop report by texture class, then the class's flops solved and their turn and river cards grouped (frequencies by size, EV, EQ, EQR, pattern sentences) |
| `report_queue` | `report_queue`: reports run one after another, kept across runs |
| `myhands` | `my_hands`: the hero's imported hands graded against theta's solves |
| `linestats` | `line_stats`, `line_stats_control`: HRC's Line EV Sampling of a saved Monte Carlo hand (the sampling, its sessions, the panel's text; theta-api opens the hand) |
| `rarespots` | `rare_spots` of `nash` and `load`: which decisions deals are aimed at, one or all that are not solved yet (the deals: `theta_preflop::mc::aimed`) |
| `models` | Player models: profiles and presets (`model_*`), raise corrections, the VAULT builder (`model_from_vault`), models on preflop seats (`nash` `models`), play as model postflop (`postflop_play_as_model`'s fitting) |
| `review` | The review of imported hands against push/fold Nash ranges (`review_hands`): what the FGS review needs of a parsed hand |
| `plots` | HRC's node plots of a hand of the enumerated engine as data (`nash` `plots`: hot/cold equity, range vs hands, players and best response); theta-api finds the decisions and actions they name |
| `rangeev` | `filter_by_edge` and `ev_graph`: HRC's Filter by Edge and Quick Graph on the per-hand EVs of one range |
| `why` | The words of `postflop_why`'s lines: the names of the kinds of hand and of bet that theta-postflop's `exploit` returns as numbers and an enum |
| `equity` | The `equity` argument of `nash` and `postflop_solve` (chip EV with rake, ICM, MTT ICM, satellites, FGS, bounties): type, schema, conversion to theta-preflop's `EquityModel` |
| `cash` | Live cash-game presets (`theta nash --cash`, `postflop_solve`'s `cash`); theta-api re-exports it as `theta_api::cash` |
| `gtow` | `gtow_range`: GTO Wizard ranges (text, combos, a saved tree) as 1326 weights, for `postflop_solve` and the folded ranges of `bunching` |
| `host` | What a study service asks of the program it runs in (below) |
| `spots::storage` | `postflop_solve`'s `storage`: auto (the default: f32 when it fits the memory limit, else 16bit, else compact), f32, 16bit, compact; which and why in `run.estimate` |
| `spike_guard` | The spike guard's arguments (`spike_guard`, `spike_grace`), JSON (`run.checks`, `run.spike_guard`, `accuracy_warning`) and text for `postflop_solve`, every operation on its solve loop and `postflop_solve_multiway`; the detector is theta-postflop's `convergence` |

**The postflop sessions and the host.** The 2-way postflop sessions are `spots` (refactor phase 6, from theta-api's
`postflop.rs` and `postflop/`): open spots under the resource manager's memory budget (`postflop.spots`), solve, nodes,
locks, save / load, UPI, the exploit tools (`spots::exploit`), play as model (`spots::as_model`), the equity model
(`spots::icm`) and bunching (`spots::bunching`); theta-api lists these operations and dispatches them here. A flop
report, the turn cards and the reports' villain model solve on them directly, so they run without theta-api.
`host` is what is left for the program to provide: `host::call` runs an operation as `theta_api::call` does (the solve
cache, model names inlined; My Hands, the report queue, a range fill, the import and review of hands), and
`host::preflop_line` reads a saved or live Monte Carlo hand's line (`bunching.from_preflop`; the live sessions are
theta-api's). theta-api installs itself as the host before its first operation.

In-memory state is in the resource manager's registries (theta-runtime `registry`): `study.reports` (finished
reports: the `THETA_REPORT_CACHE`, default 64, used last, within `THETA_REPORT_CACHE_MB`, default 256, of JSON) and
`study.line_stats` (the running samplings by name).

Tests: `cargo test --profile fast-test -p theta-study` (the parts that need no API: models, corrections, report
maths, the review fixtures against HRC); the operations end to end are theta-api's `tests/models_ops.rs`,
`tests/study_*.rs` and the goldens.
