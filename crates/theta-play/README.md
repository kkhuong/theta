# theta-play

Play vs theta: a human plays heads-up no-limit hold'em against theta (a service, layer 3,
[docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md); [docs/reference/play.md](../../docs/reference/play.md)). Moved out
of theta-api in refactor phase 4. It depends on theta-preflop, theta-postflop and theta-runtime only, **never on
theta-api**: a website can use it alone (`cargo build -p theta-play` builds no API).

| Module | What |
|---|---|
| `lib.rs` | The operations' work (`play_new`, `play_act`, `play_state`, `play_review`, `play_end`: JSON arguments in, the JSON and text views out as `Output`), stored and stateless sessions, per-session locks |
| `rules` | The table: structures, antes (none / online / live / custom, from the stack or on top), legal moves, the hand log |
| `session` | A session: settings, hands, theta's decisions (blueprint preflop, re-solves after the flop), the review records, stats |
| `preflop` | The preflop blueprint per structure (solved once, kept on disk and in memory) |
| `tree`, `flop`, `exact` | The street trees, the depth-limited flop solve and the exact turn / river re-solve (safe re-solving with the resolve gadget) |
| `matrix` | The one-street solver they and the blueprint run on: Discounted CFR over a betting tree with an equity matrix at its ends, with the safe re-solving gadgets |
| `tournament` | Heads-up freezeouts: levels, the clock, pause and resume |
| `hh` | The hand log in PokerStars' format |
| `review` | Decision grading (re-exported from theta-preflop `grade`, shared with theta-study's My Hands) |

theta-api's `play_*` operations give the schemas and wrap `Output`. In-memory state is in the resource manager's
registries (theta-runtime `registry`): `play.locks` (one lock per session; idle ones expire after
`THETA_PLAY_LOCK_IDLE_S`, default 600 s), `play.blueprints` (the `THETA_PLAY_BLUEPRINTS`, default 8, used last),
`play.solves` (the last 6 street solves) and `play.equity` (the last 4 equity matrices). Sessions themselves are files
(`THETA_PLAY_DIR`, else `play/sessions/` in theta's cache directory) or the caller's `state`.

Tests: `cargo test --profile fast-test -p theta-play` (`tests/play.rs`; long matches are `#[ignore]`d); the operations
through the API: theta-api `tests/play_api.rs`. Benchmark example: `cargo run --release -p theta-play --example
pf_perf_play -- turn|river` (`scripts/bench.sh` cases play_turn, play_river).
