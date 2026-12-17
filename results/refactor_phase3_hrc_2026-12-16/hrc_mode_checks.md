# HRC-mode checks left outside theta-hrc (refactor phase 3, HRC part)

**Superseded (refactor phase 6, 2026-12-17):** these checks now take HRC mode as an explicit option from their caller instead of the process-wide mode; where each takes it from: [results/refactor_phase6_hrc_option_2026-12-17](../refactor_phase6_hrc_option_2026-12-17/README.md).

HRC mode (`THETA_COMPAT=hrc`) brings back HRC 4.1.0's own behaviour, bugs included, where theta fixes it by default
([docs/reference/hrc-differences.md](../../docs/reference/hrc-differences.md), "HRC bugs reproduced on purpose").
Engines and foundations may not depend on theta-hrc (layer 2), so these checks stay where they are and read the mode
through `theta_runtime::compat` (`compat::hrc()`; theta-preflop and theta-cards re-export it as `crate::compat`).
Nothing was moved or changed. This list is for a later pass that decides whether any should become an explicit
engine option (an argument or a field of the setup) instead of the process-wide mode. Line numbers: branch
`theta-p3-hrc` on main b11efb0 (on 909b398 and 6f53b7b the same, but `mtt_de.rs` 51 and 588) (`grep -rnE 'compat::(hrc|mode)\(' crates/*/src`, comments left out).

## Engines and foundations (the ones to decide on)

| Place | What HRC mode keeps |
|---|---|
| theta-preflop `src/preflop.rs:22` | the two-way preflop equity table: HRC's doubles instead of theta's `count / total` |
| theta-preflop `src/preflop3.rs:260` | the three-way equity table: HRC's numbers (1 ulp apart in 42 % of the entries) |
| theta-preflop `src/fgs.rs:251` | FGS's three-way table of the current mode (the table cache key) |
| theta-preflop `src/tree.rs:608` | a geometric-size hint that is not a positive finite number: HRC takes the all-in, fixed mode fails the tree build |
| theta-preflop `src/betting.rs:630` | the uncalled part of the biggest bet: HRC returns it only through the "invested above the top pot" rule (raked); fixed returns it first |
| theta-preflop `src/spot.rs:195` | the Pio export walks to the first child instead of the check |
| theta-preflop `src/spot.rs:273` | the rake of the exported spot stays the hand's, also for unraked values |
| theta-preflop `src/nash.rs:1741` | players who checked before a showdown: HRC does not start them from nothing (its failure on ~9 % of random hands) |
| theta-preflop `src/mc.rs:906` | a locked fold where checking is possible: HRC drops it unless nothing is left to choose |
| theta-preflop `src/mc.rs:1087` | stores that keep sums apart: fixed mode brings the store up to date first |
| theta-preflop `src/mc/runouts.rs:132` | runouts per showdown: 1 in HRC mode (HRC's sampler) |
| theta-preflop `src/mc/ranges.rs:67` | drawing a hand class from a range: fixed mode moves past classes without weight |
| theta-preflop `src/mc/branch.rs:77` | a branch's ranges: fixed mode removes the known board's cards |
| theta-preflop `src/mc/branch.rs:297` | pruned sampling skips the player's first decision half the time (HRC) |
| theta-preflop `src/mc/branch.rs:422` | a frequency lock in a branch: HRC mode refuses (HRC fails at the next deal) |
| theta-preflop `src/mc/branch.rs:527` | a rebuilt branch: fixed mode keeps the other actions' stores and locks |
| theta-preflop `src/mc/linestats.rs:160, 231, 244, 751` | line stats: HRC's showdown and hand counts, and its sampled action (the first at which the running sum reaches `r`) |
| theta-preflop `src/fgs/review.rs:387, 396` | the FGS review's fold value: HRC's seat index instead of the seat after `j` |
| theta-preflop `src/fgs/review.rs:841` | the reviewed decisions: fixed mode ends the list at the hero's first action |
| theta-preflop `src/fgs/review.rs:870` | bounty hands: fixed mode takes the hand as its history has it, button included |
| theta-cards `src/range.rs:82` | range parsing: a whole percentage ("25%") is a share of hands only in fixed mode (HRC reads only "100.0%") |
| theta-cards `src/range_warn.rs:83, 200` | the range warnings that go with it (what is reported as read as nothing) |
| theta-cards `src/ranked.rs:131` | filling a range to a share by hand rank: HRC always gives the boundary class its fraction; fixed mode rounds a share within a millionth |
| theta-cards `src/bunching/panel.rs:151, 167, 220, 239` | the bunching panel: HRC's unknown-card count, its sample count (one more) and its dealing |
| theta-payout `src/mtt_de.rs:55` | MTT ICM `auto`: HRC keeps its approximation above `HRC_APPROXIMATES_FROM` players, fixed mode uses DE-ICM (`:734` is its test) |
| theta-payout `src/mttstacks.rs:398` | the MTT stack-distribution shape: fixed mode caps it at 2 |

theta-postflop has no HRC-mode check.

Not engines (for completeness; they are where they belong):

- theta-history (`writer.rs`, `tracker.rs`, `sites/mod.rs`, `fulltilt.rs`, `stars.rs`, `ipoker.rs`: 20 sites): hand
  histories, a compatibility crate since phase 4.
- theta-library (`structure.rs`, `organize.rs`, `archive.rs`, `export.rs`, `jfmt.rs`: 14 sites): HRC's library and
  export files.
- theta-hrc `src/settings.rs:315`: reading a save's settings.
- theta-api `src/cache.rs` (the mode is part of the solve-cache key: 5 sites), `src/bunching.rs:276`,
  `src/gui/library.rs:245`; theta-server `src/main.rs`, `src/system.rs` (`--compat`, `GET /api/server`: 7 sites);
  theta-cli `src/main.rs:1744` (`theta version`).
