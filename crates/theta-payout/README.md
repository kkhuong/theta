# theta-payout

The payout foundation of theta (layer 0, [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)): what final stacks
are worth. Depends only on theta-runtime. Moved out of theta-core (now theta-preflop) in refactor phase 1
([docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md)); theta-preflop re-exports the modules under their old
paths (`theta_preflop::equity`, ...).

| Module | What |
|---|---|
| `equity` | Chip EV and chip units (hundredths of a chip), Malmuth-Harville ICM by place (`icm_by_place`, `icm`), the batched `icm_many` (the same bits), `icm_with_busted` (theta-postflop's terminal ICM), payouts of players busting in a hand, the next hand's seating |
| `mtt`, `mtt_de`, `mttstacks`, `quad` | HRC's MTT ICM, DE-ICM (any field size), the stacks of the field, the integrator and normal distribution |
| `bounty` | Knockout and progressive (PKO) bounties, the bounty pool, the value of a mystery-bounty knockout |
| `satellite` | Satellite seats: regular (flat ICM) and milestone |
| `ladder` | Payout ladders: the standard ladder of a field (12.5 % paid, WSOP 15 %; shape fitted to three real ladders); a ladder by place, as the app reads it from a pasted lobby, put together and checked (`payout_ladder`) |

Tests: `cargo test --profile fast-test -p theta-payout` (`icm_matches_classic_bit_for_bit`, `icm_many`, DE-ICM,
and `tests/postflop_icm.rs`: theta-postflop's former ICM against `icm_with_busted`). The HRC fixtures and
`fgs_batch` stay in theta-preflop's tests.
