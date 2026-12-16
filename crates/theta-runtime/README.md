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
| `compat` | HRC mode (`THETA_COMPAT=hrc`): reproduce HRC's behaviour exactly |
| `jmath` | `exp`, `ln`, `pow` with Java's exact results (the same bits on every platform) |
| `cache` | theta's cache directory (solve cache and table cache) |

Tests: `cargo test --profile fast-test -p theta-runtime`.
