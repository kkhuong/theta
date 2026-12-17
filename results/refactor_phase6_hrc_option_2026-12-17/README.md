# Refactor phase 6: HRC mode as an explicit engine option (2026-12-17)

Phase 6 item "HRC mode as an explicit engine option" ([docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md),
"Phase 6 additions"). Before: HRC-exact behaviour (HRC 4.1.0's own bugs reproduced) was chosen by one process-wide
setting, `theta_runtime::compat` (`THETA_COMPAT=hrc`, `compat::set`), which engine and foundation code read at 34
places ([results/refactor_phase3_hrc_2026-12-16/hrc_mode_checks.md](../refactor_phase3_hrc_2026-12-16/hrc_mode_checks.md)).
After: the engines and foundations take the mode as an explicit option, a `theta_runtime::compat::Compat` value
passed in by their caller, and never read the process-wide setting. The process-wide setting stays at the edges only
(programs, server, theta-api's operations, services, compatibility crates, tests and examples), where it is turned
into the option. A check-arch rule keeps it that way.

Branch `theta-p6-hrc-option` (slot b) on main 48bd282. Code moved, not changed: no golden or fixture re-recorded.

## The design

- **`Compat`** (theta-runtime `compat`): `Fixed` (default) or `Hrc`, now `Copy + Eq + Hash + Default` with
  `is_hrc()`, `from_hrc()`, `name()`. `compat::mode()` / `hrc()` / `set()` / `name()` / `from_env()` are the
  process-wide setting, for the edges.
- **On the hand: `HandSetup::compat`** (theta-preflop `betting`). The hand's setup is the solve's settings, and
  everything solved on a hand reaches it: the tree build (`Position::setup`), the Nash and Monte Carlo solvers
  (`solver.setup`), the FGS calculator (its template). `HandSetup::new` gives `Fixed`; `with_compat(c)` sets it. It
  is copied where a hand's code no longer sees the setup:
  - `BettingState::compat` (from `BettingState::new(setup)`): the pots at the end (`end_state`);
  - `Valuation::compat` (from `Valuation::new(model, setup)`): MTT ICM's method;
  - FGS's tables per mode (`Tables::compat`), so the threshold solver and the review see it;
  - `RangeDealer::compat`, `Branch::compat` (the Monte Carlo samplers), `PlayerStats::compat` (line statistics);
  - `continuation::Spec::compat` (the continuation tables' future hands; part of the in-process table cache key).
- **As an argument** where there is no hand: `parse_range(text, compat)`, `range_warn::warnings(text, compat)`,
  `RankedFiller::top(share, compat)`, `bunching::panel::Panel::from_line(players, line, compat)` (kept in the panel),
  `MttMethod::resolve(others, compat)`, `mttstacks::Generator::new(.., compat)`, the equity tables
  (`preflop::matchup / range_matchup / class_equities`, `preflop3::table`), `rangetools::two_way / three_way /
  class_equity`, `realize::equity_vs / smooth`, `leafnet::rows / rows_icm / predict / predict_icm`,
  `mc::sample_weighted`, `mc::remove_known_board`, `mc::linestats::sampled_action`, `LineStats::new`,
  `mc::memory::tables`, `fgs::tables_bytes(Some(compat))`, and the Monte Carlo decision's `reset(regrets, compat)` /
  `set_targets(.., compat)` (the API passes the solver's `setup.compat`).
- **Tables cached per mode.** Every process-wide cache that was filled from the mode of its first use now has one
  slot per mode: the two-way table (already), the three-way table (already), the Nash solver's dense two-way and
  three-way frequency tables (`nash::two_way`, `three_way_frequency`), FGS's pair / triple tables, the leaf net's
  class strengths. Before, these kept the first mode's numbers for the life of the process (a latent mix-up when
  `compat::set` changed the mode later; it could only happen in tests).
- **The edges** set the option from `compat::mode()`: theta-api where it builds a hand (`nash`, `handconfig`,
  `archive`, `postflop::multiway`) and where it parses ranges, fills ranges, builds the MTT field or loads a saved
  line; theta-hrc's `settings::hand_of` (every hand read from a save); theta-history's `Hand::setup` (hand histories,
  so the FGS review); theta-study's ICM spot and range texts; theta-library's GTO Wizard import; theta-play's preflop
  blueprint table. They read it per call, so `theta-server --compat` and `THETA_COMPAT` behave as before.

## The 34 sites and where the mode now comes from

Line numbers are those of the phase 3 list (b11efb0); the file is the same.

| # | Site | What HRC mode keeps | Mode now from |
|---|---|---|---|
| 1 | theta-preflop `preflop.rs:22` | two-way table: HRC's doubles | argument of `matchup` / `range_matchup` / `class_equities` (callers: the Nash solver's `setup.compat`, eqr's `setup`, FGS's tables' mode, `rangetools` / `realize` arguments; theta-play: the process mode at its service edge) |
| 2 | theta-preflop `preflop3.rs:260` | three-way table: HRC's numbers | argument of `preflop3::table(compat)` (same callers) |
| 3 | theta-preflop `fgs.rs:251` | FGS's three-way table of the mode | `TripleTable::load(compat)` from `fgs::tables(compat)`: the calculator's `template.compat` (the hand's) |
| 4 | theta-preflop `tree.rs:608` | geometric hint that is not a positive number | `pos.setup.compat` (the hand) |
| 5 | theta-preflop `betting.rs:630` | rake on the uncalled bet | `final_state.compat` (`BettingState`, copied from the hand) |
| 6 | theta-preflop `spot.rs:195` | Pio export walks to the first child | `tree.setup().compat` |
| 7 | theta-preflop `spot.rs:273` | the exported spot's rake | `setup.compat` (the tree's hand) |
| 8 | theta-preflop `nash.rs:1741` | checked-before players at a showdown | `self.setup.compat` (the Nash solver's hand) |
| 9 | theta-preflop `mc.rs:906` | locked fold beside a check | `Decision::current(.., compat)` from the Monte Carlo solver's `setup.compat` |
| 10 | theta-preflop `mc.rs:1087` | stores that keep sums apart | `Decision::reset(regrets, compat)` / `set_targets(.., compat)`: the solver's `setup.compat` (theta-api passes it) |
| 11 | theta-preflop `mc/runouts.rs:132` | one runout per showdown | `self.setup.compat` |
| 12 | theta-preflop `mc/ranges.rs:67` | guide-table draw of a class without weight | `GuideTable::sample(rng, compat)`: `RangeDealer::compat` / `Branch::compat` (from the solver's hand); `sample_weighted(.., compat)` |
| 13 | theta-preflop `mc/branch.rs:77` | known board left in a range | `remove_known_board(.., compat)`: `reach_combos` passes `self.setup.compat`; theta-api's saved-line reach passes the process mode |
| 14 | theta-preflop `mc/branch.rs:297` | pruned sampling skips the first decision | `self.setup.compat` |
| 15 | theta-preflop `mc/branch.rs:422` | frequency lock refused on rebuild | `setup.compat` (the solver's hand, `replace_branch`) |
| 16 | theta-preflop `mc/branch.rs:527` | rebuilt branch keeps stores and locks | same |
| 17 | theta-preflop `mc/linestats.rs:160` | HRC's showdown count | `PlayerStats::compat` (from `LineStats::new(players, compat)`: the line sampler's solver hand) |
| 18 | theta-preflop `mc/linestats.rs:231` | HRC's hand count (PFR, VPIP) | same |
| 19 | theta-preflop `mc/linestats.rs:244` | HRC's WTSD denominator | same |
| 20 | theta-preflop `mc/linestats.rs:751` | HRC's sampled action | `sampled_action(.., compat)`: the solver's `setup.compat` |
| 21 | theta-preflop `fgs/review.rs:387` | FGS review fold value: HRC's seat index | `ThresholdSolver`'s `tables.compat` (the tables of the review's mode) |
| 22 | theta-preflop `fgs/review.rs:396` | same, overcall | same |
| 23 | theta-preflop `fgs/review.rs:841` | reviewed decisions end at the hero's first action | `hand.setup.compat` (`ReviewHand`; theta-history's `Hand::setup` sets the process mode) |
| 24 | theta-preflop `fgs/review.rs:870` | bounty hands built from stacks and blinds | same (the hand built there gets it too) |
| 25 | theta-cards `range.rs:82` | a whole percentage is a share only when fixed | `parse_range(text, compat)` argument |
| 26 | theta-cards `range_warn.rs:83` | the warnings that go with it | `warnings(text, compat)` argument (and the parser's own note) |
| 27 | theta-cards `range_warn.rs:200` | same | same |
| 28 | theta-cards `ranked.rs:131` | the boundary class always gets its fraction | `RankedFiller::top(share, compat)` argument |
| 29 | theta-cards `bunching/panel.rs:151` | HRC's unknown-card count | `Panel::compat` (from `Panel::from_line(.., compat)`: the solver's hand, or the saved hand's in theta-api) |
| 30 | theta-cards `bunching/panel.rs:167` | sample counter one above | same |
| 31 | theta-cards `bunching/panel.rs:220` | same, parallel | same |
| 32 | theta-cards `bunching/panel.rs:239` | HRC's dealing | same (passed to `sample_steps`) |
| 33 | theta-payout `mtt_de.rs:55` | MTT ICM `auto` keeps HRC's approximation | `MttMethod::resolve(others, compat)`: `Valuation::compat` (the hand's) |
| 34 | theta-payout `mttstacks.rs:398` | the automatic shape above 2 | `Generator::new(.., compat)` argument (theta-api's `mttstacks` passes the process mode) |

`mtt_de.rs:734` (the 35th line of the old grep) is a unit test; it now checks both modes explicitly.

No site was left reading the global: each had a hand, a solver, a table or a caller to take the mode from. The
closest calls were the range parser (60 callers; every one now says its mode), and theta-play's blueprint table and
theta-api's saved-line reach, which have no hand of an engine to read it from: they are service / API code and read
the process mode there, at the edge.

Callers that are theta's own features (realization smoothing, the leaf net's features, Play's blueprint) read the
equity table of the mode they run in, as before (that kept the same bits in the tests, which run in HRC mode).

## The check-arch rule

`scripts/check-arch.sh` rule 6 `compat`: a source file of theta-runtime (except `compat.rs`), theta-cards,
theta-payout, theta-preflop, theta-postflop or theta-save that names `compat::hrc`, `compat::mode`, `compat::set`,
`compat::name`, `compat::from_env` (also inside a `use compat::{..}` list) or `compat::*` outside a comment is a
violation. Tested by adding `theta_runtime::compat::hrc()` and a `use ...::{Compat, mode}` to theta-cards: one
violation reported, strict mode fails. On the branch: `check-arch.sh --strict` = 0 (deps 0, dup 0, api-solver 0,
unsafe 0, size 0, compat 0).

## The test: both modes in one process

`crates/theta-preflop/tests/compat_one_process.rs` (`hrc_and_fixed_mode_in_one_process`), one process:
- the HRC fixtures `mtt_icm_120_others` (MTT ICM `auto`, 120 players at other tables: HRC's approximation in HRC
  mode, DE-ICM in fixed mode; 66 of 2,353 numbers differ, hero EV 1.812681896867817 vs 1.8126783392244314) and
  `3way_bb_ante_cfr` (the three-way table: 30 numbers differ in the last bits) are solved in HRC mode and in fixed
  mode, with the process-wide mode set to the opposite of each solve's own (`compat::set`): the HRC-mode solve is
  HRC's recorded result (the fixture's end stacks, EVs, exploitability), the fixed one differs;
- both are solved again at the same time on two threads: each gives the same bits as alone;
- a heads-up push / fold hand with full rake (5 %), both modes at once on two threads: after a fold to the shove
  HRC mode rakes the uncalled shove, fixed mode only the matched blinds (199,000 of 200,000 chips left).

A probe of more fixtures found no difference between the modes for `hu_10bb_chipev`, `hu_raked_nfnd` (no flop no
drop), `3way_icm_50_30_20` and `tree_hu_limp_check_down`, one number for `hu_equal_blinds`, two for `fgs_depth1`.

Four tests that switched the process-wide mode in the middle (`fixed_pio`, `fixed_rake`, `fixed_reach`,
`fixed_geometric_hint`) now build their hands in each mode instead.

## Speed spot check

A refactor move, so a short A/B only: `scripts/bench.sh ab` of release builds of main 48bd282 (base) and the branch
(new), alternating, under the benchmark lock, 3 repeats, the preflop cases `nash6`, `mtt150`, `fgs_ft6_1`,
`fgs_ft6_2`, `fgs_ft9_2`, `mc6_det`, `tables_warm` (settings and ante structure as in `scripts/bench.sh`: chip EV /
ICM cases post a 1bb BB ante first, from the stack; `THETA_COMPAT` unset, so fixed mode). The machine went quiet
right away (load 3.9 at 04:46). Medians ([spotcheck_ab.txt](spotcheck_ab.txt), [spotcheck_base.md](spotcheck_base.md),
[spotcheck_new.md](spotcheck_new.md)):

| case | base wall s | new wall s | time | RSS |
|---|---|---|---|---|
| tables_warm | 0.030 | 0.030 | +0.0 % | +0.0 % |
| fgs_ft6_1 | 0.070 | 0.070 | +0.0 % | +0.1 % |
| fgs_ft6_2 | 0.570 | 0.570 | +0.0 % | -0.2 % |
| fgs_ft9_2 | 15.33 | 15.45 | +0.8 % | +1.9 % |
| mtt150 | 0.050 | 0.050 | +0.0 % | +0.1 % |
| nash6 | 1.70 | 1.60 | -5.9 % | +0.0 % |
| mc6_det | 3.06 | 3.19 | +4.2 % | +0.0 % |
| mc6_det, 7 repeats again | 3.09 | 3.06 | -1.0 % | +0.0 % |

Every answer identical (same fingerprints). `mc6_det` was flagged at +4.2 % with 3 repeats (one new repeat at 3.44 s);
7 repeats give -1.0 %: noise. CPU time of the same cases within 1 % (fgs_ft9_2 156.8 s both).

## Gates

On the branch, in slot b's build folder (`fast-test` profile):
- full suite: `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace`: 1,150 tests, all passed
  (14 skipped as before); doctests (`cargo test --profile fast-test --doc --workspace`): 16 crates, no failure;
- `theta-check river_polar river_srp turn_srp`: 3 PASS;
- `scripts/check-docs.sh`: every operation and command documented;
- `scripts/check-arch.sh --strict`: 0 violations (compat 0);
- `scripts/slot.sh verify b`: the test binaries name only this slot's checkout.

No golden test, fixture or theta-check expectation was changed. Test edits: the callers say their mode
(`compat::mode()` at these edges, so each test runs in the mode it ran in before), the four tests above build their
hands in each mode, and the in-crate unit tests of the engines name `Compat::Hrc` (what `cargo test` ran them in).
