# Cross-platform efficiency, phase 1 (2026-12-18, slot d, branch theta-xplat-phase1)

Kevin's plan (docs/ROADMAP.md, "Next: cross-platform efficiency"): theta must run correctly and efficiently on Linux
and Windows, not only compile. Phase 1 is what this Mac (M3 Pro, 11 cores, 18 GB, macOS 26.5) can do and verify;
phase 2 (timings on real x86_64 Linux / Windows hardware) and phase 3 (GPU off macOS) are prepared, not done. The
write-up is docs/PLATFORMS.md (Status, "x86_64: AVX2 and FMA", "Per-OS audit (2026-12-18) and ranked fixes"); this
folder keeps the evidence. No timings: nothing here measures speed (Rosetta and Docker timings mean nothing).

## What ran, with the exact settings

| Check | Command | Result |
|---|---|---|
| Rust code of every target (tests, examples, benches too) | `scripts/cross-check.sh --all-targets` for aarch64/x86_64-apple-darwin, aarch64/x86_64-unknown-linux-gnu, x86_64-unknown-freebsd, x86_64-pc-windows-msvc, x86_64-pc-windows-gnu (rustc 1.99.1, stub C compiler) | all 7 ok, 0 warnings |
| x86_64 baseline under Rosetta 2 | `cargo nextest run --profile fast-test --cargo-profile fast-test --target x86_64-apple-darwin -j 6 -p theta-runtime -p theta-cards -p theta-payout -p theta-postflop -p theta-preflop -p theta-pio --no-fail-fast` (THETA_COMPAT=hrc, THETA_CACHE=off, THETA_TUNE=off from .cargo/config.toml) | 734 passed, 7 skipped (`logs/rosetta-x86_64-baseline.log`) |
| x86_64 x86-64-v3 under Rosetta 2 | the same with `CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS="-C target-cpu=x86-64-v3" THETA_X86_UNCHECKED=1` | 735 passed, 7 skipped (`logs/rosetta-x86_64-v3.log`) |
| Same bits, baseline vs v3 (x86_64, Rosetta) | `scripts/build-x86-v3.sh --target x86_64-apple-darwin --profile fast-test` (runs `scripts/same-bits.sh`; THETA_THREADS=4, THETA_MEMORY_MB=4096, THETA_CACHE=off, THETA_TUNE=off, THETA_COMPAT unset) | 20 of 20 cases the same (`logs/build-x86-v3-rosetta.log`) |
| Same bits, one arm64 build twice | `scripts/same-bits.sh DIR DIR` (fast-test build, native) | 20 of 20 the same: the cases repeat themselves |
| arm64 vs x86_64 | the normalised outputs of the two runs above compared | 19 of 20 the same; `nash_mtt_de` differs (`logs/arm64_vs_x86_64.txt`; DE-ICM uses the system `exp`) |
| Rosetta's CPU features | `probe/cpuid.rs` (`is_x86_feature_detected!`) and `probe/avx.rs` (AVX2 + FMA loop, `-C target-cpu=x86-64-v3`) under `arch -x86_64` | CPUID: SSE4.2 and POPCNT, no AVX / AVX2 / FMA / BMI / F16C / MOVBE / XSAVE; yet the AVX2 + FMA probe runs and prints the same hash as the baseline and arm64 builds (`cdc18bca6b81479e`) |
| aarch64 Linux, Docker | `THETA_COMPAT=hrc scripts/linux-test.sh` (rust:1 = rustc 1.100.1, fast-test, 4 CPUs, 4 GB) | built; 13 test binaries, 42 tests passed, 0 failed; theta-api's library tests killed by the 4 GB limit (SIGKILL); stopped because the Docker VM grew to 8.1 GB and swap grew 0.9 GB (`logs/linux-test-docker-arm64.log`) |
| clippy, CI's lint | `cargo clippy --release --workspace --target aarch64-apple-darwin -- -D clippy::correctness` | 2 errors (`eq_op`: Pio's `0.0f32 / 0.0f32`), fixed; then clean |
| check-arch / check-docs | `scripts/check-arch.sh --strict`, `scripts/check-docs.sh` | 0 violations; docs cover every operation and command |
| Public CI, first run | github.com/kkhuong/theta run 50370371363 (main at ce5c3b8) | Linux x86_64 and aarch64: 1237 passed, 2 failed (goldens: `ram_bytes` recorded from this Mac, and `nash_leafnet_icm` at the 9th digit under glibc); macOS: the same `ram_bytes` goldens; Windows: checkout failed (`r:0`); lint: clippy `eq_op`. Fixed here except `nash_leafnet_icm` (ranked fix 7) |
| Goldens after the rule-based masking | `cargo nextest run --profile fast-test --cargo-profile fast-test -p theta-api -p theta-cli --test golden_api --test golden_cli` | 2 passed (expected files unchanged) |

Ante structure: the same-bits cases are scripts/same-bits.sh's: preflop cases post a BB ante of 1bb first, from the
stack (`bb_ante_first`), as scripts/build-native.sh's always did; the postflop cases have no ante (the pot is dead
money at the root).

## Decisions and fixes

- **x86_64 AVX2 / FMA: an x86-64-v3 build beside the portable one**, started by it with `THETA_X86_LEVEL=auto`, off by
  default; no `unsafe`. Why not run-time dispatch, how it is checked, and phase 2's script (`scripts/x86-ab.sh`):
  docs/PLATFORMS.md, "x86_64: AVX2 and FMA".
- **Windows checkouts**: six stray UPI replies at theta's root (`r:0`, `r:0:c`, `x`, `1`, `-1`, `ok!`, committed in
  93188dd on 2026-12-14) removed; theta-pio's `output.txt` (rewritten by every test run, tracked) now goes to the
  session's output folder (`Session::set_output_dir`, tests: their TempDir) and is no longer tracked;
  `theta/.gitattributes` (`* -text`) keeps every file as stored; CI fails when tests leave a file in the checkout.
- **Machine memory read once**: theta-postflop's `estimate::physical_memory` and theta-website's `machine_memory` use
  `theta_runtime::sysinfo` (Windows and FreeBSD were None; Linux ignored the container limit).
- **Scripts for other machines**: `bench.sh` runs on Linux (GNU `time`) and in Git Bash (bash's `time`); its lock is
  per user off Kevin's Mac; `linux-test.sh` copies what a checkout holds (it missed the `results/` folders
  theta-study reads); `cross-check.sh --all-targets`.
- The per-OS audit and the ranked list of what needs hardware: docs/PLATFORMS.md.

## Not done here, and why

- **Timings of anything x86**: no x86 hardware; Rosetta timings mean nothing (Kevin's rule). Phase 2:
  `scripts/x86-ab.sh OUT_DIR` on an x86_64 machine.
- **aarch64 Linux full pass in Docker**: stopped by the memory rule (above); the public CI's `ubuntu-24.04-arm` job runs
  the whole suite on real aarch64 Linux instead.
- **x86_64 Linux in Docker**: would need an amd64 image (none on this Mac; not pulled) and hours of emulation; CI's
  `ubuntu-24.04` covers it.
- **Fixes inside the arena / sysinfo / resources / storage code** (huge pages, Windows large pages and processor
  groups, available memory of Windows jobs, P/E cores off macOS): wait for engine queue item 3 (arena storage) to merge.

## The public CI as the heavy merge gate (2026-12-18, measured on real merges)

| Merge | Gate mode | Mac's gate time | Mac load | CI |
|---|---|---|---|---|
| theta-xplat-libm (17:14) | full tier, whole suite here | about 1,535 s (nextest + doctests 1,373 s, build 90, app smoke 21, ...) | all 11 cores for ~25 min | mirror push after |
| theta-ci-gate (18:01) | full tier, whole suite here (the old integrate.sh) | about 936 s (nextest + doctests 782 s) | all cores ~15 min | mirror push after |
| theta-ci-gate + Windows fixes (18:18) | new full tier: fast local gates + CI on `ci/train-cba4109` | **243 s** (check-arch 12, build 4, check-docs 3, affected tests 140, stale paths 24, theta-check 22, app smoke 38) | a few cores for ~4 min | run 50431055615: 98 min, of which over an hour macOS runners queued; failed only on `macos-15-intel` (one runner-specific test), so the train left the branch unmerged |

So the Mac's own work per full-tier merge fell from 15-25 minutes of every core to about 4 minutes; a merge's wall time is now
the CI run's. Intel macOS (and the macOS theta-check, satellites and unsafe checks) left the `ci/**` matrix after that
first gated train: those runners are scarce and queued for over an hour; main's runs still cover them.
