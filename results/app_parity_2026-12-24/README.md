# The app has what the API has (2026-12-24, branch theta-app-parity)

Asked for by the owner: every feature of the CLI and the API in the app, the less used ones in an Advanced section; bunching on by
default in postflop solves whatever the payouts. Base: `theta-bunching-default` 6701c16d2, main, and `theta-continuation-seating`
3597513b2 (reviewed; the payout form needs its seating).

**Merge order:** not before `theta-2way-bunching-baseline` and `theta-3way-icm-baseline`. The app now sends bunching with tournament
payouts by default, and main's answers for that from a flop or turn are off until those two are in.

## The list
`before.md`: 90 operations, 1,123 arguments of their own (nested ones included): 243 missing, 8 partly there. Kept true by
`crates/theta-server/tests/app_coverage.rs` and its table. What a line proves: a module of the app builds an argument of that name.
It does not prove that the value reaches the server; the tests below do, for the screens done here.

## Postflop, 2-way
Payout models, everyone's stacks by seat, the other tables, bounties; bunching that asks who folded; the Advanced section; "Solved with".
Pictures: `postflop_form_before.png`, `postflop_form_after.png`, `postflop_form_after_phone_dark.png` (the app has one light theme, also
on a dark system), `postflop_who_folded.png`.

| Check | Result |
|---|---|
| 16 payout models from the form against the same question written by hand as an API call (`tests/payouts.rs`, a river, bunching on) | the same game values, strategy and iterations, all 16 |
| Every pair of Advanced settings on a river, each alone on a turn: what the form lets through is solved; what it stops is refused by the solver; what it greys out is refused or changes nothing | holds for all |
| 12 settings of the tree and the algorithm, each alone on a turn | each changes the answer |
| Page test `parity` (jsdom), Chromium at 1440x900, 1280x800, 390x844 | pass, no runtime errors |

Not checked here: a GPU (none on this machine; the device choice is sent and reported, `both` and `gpu` fell back to the CPU), HRC files as
the source of folds, flops and turns under every payout model.

Older page tests that fail the same way, with the same numbers, on the base version: `postflop` 5 checks, `sims` 2, `sims-reports` 1,
`exploit` 5, `simspre` 2 (they look for texts that were renamed since).
