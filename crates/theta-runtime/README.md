# theta-runtime

The runtime foundation of theta (layer 0, [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)). Depends on no other
theta crate. Moved out of theta-core (now theta-preflop) in refactor phase 1 ([docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md));
theta-preflop re-exports the modules under their old paths (`theta_preflop::tuning`, ...).

| Module | What |
|---|---|
| `tuning` | Speed knobs and the tuning file (`tuning.json`), the machine fingerprint |
| `resources` | Threads per workload, the memory budget and checks |
| `sysinfo` | Cores, performance cores, memory, CPU model, GPU (macOS, Linux, Windows, FreeBSD) |
| `interrupt` | Cancel tokens and phases of a running calculation |
| `control` | The control of the operation running on a thread: a cancel flag and a progress function (was theta-api's `control`; refactor phase 4) |
| `error` | The one error of every crate: its text, the fault, the contexts it passed through, its cause and where it was made; how to make, extend, decide by and print one is at the top of `error.rs`. A topic with cases has an enum of its own (`Case`), as `stored/error.rs` for files. `error/bridge.rs`: the way across for crates whose errors are still texts |
| `fault` | What an error means to a person: `code`, `field`, a plain sentence and a fix; every sentence is in `fault/said.rs` |
| `registry` | The resource manager: every in-memory registry of a long-running process with its limits (below) |
| `compat` | HRC mode: the `Compat` value the engines take as an explicit option (the hand's `HandSetup::compat`, an argument), and the process-wide mode (`THETA_COMPAT=hrc`, `mode()` / `set()`) that only the edges read (check-arch rule 6) |
| `jmath` | `exp`, `ln`, `pow` with Java's exact results (the same bits on every platform) |
| `tempdir` | `TempDir`: a temporary folder `$TMPDIR/theta-test-<tag>-<pid>-<n>` removed with its contents on drop, also when a test panics (refactor phase 6: every test's temporary folder) |
| `x86_level` | The x86-64 level a build was compiled for, the processor's x86-64-v3 features, and `select_build()`: first in each program's `main`, it starts the x86-64-v3 build next to a portable one unless `THETA_X86_LEVEL=baseline` (on by default since 2026-12-20; docs/PLATFORMS.md, "x86_64: AVX2 and FMA") |
| `cache` | theta's cache directory (solve cache, table cache, `realize/` for equity realization's tables, `spill/` for open solves moved out of memory); `realize_dir` moves the tables of the older `~/.cache/theta/realize` there once |

## The resource manager (`registry`)

Refactor phase 4: a long-running server, GUI or agent session must give memory back once its work is done
(`scripts/soak.sh` checks it). Every in-memory registry is a `Registry` (keys to values, with when each was last used
and the bytes it holds) with `Limits`: `max_entries` (least recently used first out), `max_bytes` (a dropping registry
drops, a spilling one names the entries to move to disk: `over_budget`), `idle` (expiry). An entry in use is never
dropped. `report()` lists every registry (name, entries, resident bytes, limits, how many were dropped, expired,
spilled); `sweep_all()` enforces the limits now.

Limits come from `setting(NAME, default)`: the environment variable `THETA_<NAME>`, else the tuning file's `limits`
object (`"limits": {"open_solves_mb": 4096}`), else the built-in default (a memory budget's is a share of this
machine's memory, `memory_share_mb`). They are resource limits, not speed knobs: `theta tune` does not list or measure
them.

| Registry | Owner | Limit (default) |
|---|---|---|
| `postflop.spots` | theta-api, open postflop spots | spilling, `THETA_OPEN_SOLVES_MB` (a quarter of the memory, at least 1 GB): idle spots over it go to a `.theta` file in `spill/` and come back on use |
| `postflop.models` | theta-api, play as model on open spots | goes with its spot |
| `api.jobs` | theta-api, background jobs | a finished job not asked about for `THETA_JOBS_KEEP_S` (3,600 s) |
| `study.reports` | theta-study, finished flop reports | `THETA_REPORT_CACHE` (64) entries, `THETA_REPORT_CACHE_MB` (256) |
| `study.line_stats` | theta-study, running line stats | while the sampling runs |
| `play.locks` | theta-play, per-session locks | idle `THETA_PLAY_LOCK_IDLE_S` (600 s), never one that is held |
| `play.blueprints` | theta-play, preflop blueprints | `THETA_PLAY_BLUEPRINTS` (8) |
| `play.solves`, `play.equity` | theta-play, street solves and equity matrices | 6 and 4 |

theta-api's live preflop sessions (`nash/live.rs`) keep their own limits (`THETA_LIVE_*`, the server's memory
setting; a session's thread and channels go with it) and are listed as `nash.live`.

Tests: `cargo test --profile fast-test -p theta-runtime`.
