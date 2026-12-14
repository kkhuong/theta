# Platforms

Where theta builds, how it was checked, what it uses of the hardware on each platform, and what can make its
numbers differ between machines. Kept by the platform stream (W3); first written 2026-12-14.

## Status (2026-12-14)

`cargo check --release --workspace --target <t>` from macOS (M3 Pro), `scripts/cross-check.sh`. Foreign targets
are checked with a stub C compiler (`scripts/stub-cc.sh`): `cargo check` never links, so this checks all Rust code
under that target's `cfg`, but not the C of QuickJS and mimalloc (those are built for real in Docker and CI).

| Target | check | build + tests | Notes |
|---|---|---|---|
| aarch64-apple-darwin | ok | ok (this Mac, other streams' runs) | primary |
| x86_64-apple-darwin | ok | not run (no Intel Mac; Rosetta possible) | CI: `macos-15-intel` |
| x86_64-unknown-linux-gnu | ok | CI only (Docker emulation of x86_64 on this Mac is too slow to be worth it) | primary |
| aarch64-unknown-linux-gnu | **fails in theta-upi** (`c_char` is `u8` there), see Issues | Docker, see "Linux test run" | primary |
| x86_64-unknown-freebsd | ok (with `bindgen` for rquickjs, see below) | CI VM job (weekly / on demand) | |
| x86_64-pc-windows-msvc | ok | CI | |
| x86_64-pc-windows-gnu | ok | CI cross-build from Linux (MinGW) | not run: tests would need Wine |
| theta-desktop (Tauri, own workspace) | ok on macOS | CI on Linux/macOS/Windows | Linux needs webkit2gtk-4.1 |
| theta-tracker (own workspace, `--features postgres`) | ok on macOS | CI | |

Scripts (all in `scripts/`):

- `cross-check.sh [targets...]`: the check above. Needs `rustup target add` for each target.
- `linux-test.sh [--amd64]`: copies the tree into the official `rust:1` image (4 CPUs, 4 GB by default:
  `THETA_DOCKER_CPUS`, `THETA_DOCKER_MEM`), builds the workspace and runs `cargo test --release --workspace --exclude
  theta-check`; prints the totals. Registry and target dir are Docker volumes, so reruns are incremental.
  `THETA_PATCH=file.diff` applies a patch to the copy only (to get past someone else's half-finished edit).
- `build-native.sh` / `build-native.ps1`: CPU-tuned build (below).
- CI: `.github/workflows/ci.yml` (runs once the public mirror has it: the mirror's root is `theta/`).

## Linux test run (Docker)

LINUX_RESULTS

## Hardware, per platform

### Threads

theta has two kinds of parallel code:

- **theta-core (preflop, ICM, FGS, Monte Carlo; from pie-rs)** uses `std::thread::scope`, not rayon. The thread
  count is `std::thread::available_parallelism()` unless the request gives `threads`. Workers either take small
  batches from an atomic counter (FGS values, `nash.rs` end values, `mtt_de`, `fgs/review`, `theta-data`), which
  balances itself, or get an equal static share (`McSolver::run_parallel`: `iterations / threads` deals each,
  all updating the same regrets without locks, as HRC does).
- **theta-postflop (from hiros-rs)** uses rayon: `par_iter_mut` over the flop's turn cards (`solver.rs`, `fast.rs`)
  and `rayon::join` for the two players' results. theta-upi builds its own pool per `go` with `set_threads`
  threads (default `available_parallelism()`); library callers use rayon's global pool (`RAYON_NUM_THREADS`).

What `available_parallelism()` returns:

| Platform | Value | Comment |
|---|---|---|
| macOS, Apple silicon | all cores, performance + efficiency (M3 Pro: 5 P + 6 E = 11) | no way to pin; macOS places threads by QoS. A process started at background QoS (`taskpolicy -b`, some launchd jobs) is kept on E cores. |
| macOS, Intel | logical CPUs (with Hyper-Threading) | |
| Linux | CPUs in the affinity mask, capped by the cgroup quota (`cpu.max`) | so `docker --cpus 4` gives 4 even though `nproc` shows all. |
| Windows | logical processors of the process's processor group(s) | above 64 logical processors, Windows 11 / Server 2022 spread a process over groups; older Windows give one group. |
| FreeBSD | CPUs in the cpuset | |

**Apple silicon P/E cores.** An E core of the M3 Pro does roughly half the work of a P core on this code (MEASURE).
Work handed out from a shared counter (most of theta-core, rayon's work stealing in theta-postflop) uses both
kinds fully. The static split in `McSolver::run_parallel` does not: with 11 threads each gets 1/11 of the deals,
the P cores finish first and wait for the E cores. See "Possible improvements".

### SIMD

- No explicit SIMD anywhere (no `std::arch` intrinsics, no `target_feature`), except `cpu_cycles()` in theta-upi
  (`cntvct_el0` on arm64, `rdtsc` on x86_64, 0 elsewhere).
- theta-postflop reproduces PioSOLVER's AVX arithmetic in portable code: `avx_approx.rs` emulates `vrcpps` /
  `vrsqrtps` bit for bit from a measured table, so the arm64 and x86_64 builds compute the same bits. It is scalar
  code; the compiler vectorises the plain loops (NEON on arm64, SSE2 on baseline x86_64, AVX2/AVX-512 with
  `target-cpu=native`).
- `f32::mul_add` (theta-postflop's DCFR update) is always a fused multiply-add. On arm64 that is one instruction. On
  **baseline x86_64 (no `fma` target feature) it is a call to the C library's `fmaf`**, which is much slower in a
  hot loop. Builds for x86_64 machines should use `scripts/build-native.sh` or at least `-C
  target-cpu=x86-64-v3` (Haswell and later: AVX2 + FMA). Results stay identical (FMA is exactly rounded both ways).

### Allocator

- `theta` (theta-cli) and `theta-server` use mimalloc (`#[global_allocator]`, `default-features = false`), built
  from C by `libmimalloc-sys` on every platform (MSVC needs the C++ build tools).
- `theta-upi` uses the system allocator. Its solver allocates a fresh `Vec` per node visit (`pio_cfr_walk`
  returns a vector), so it would profit most (see Issues: theta-upi belongs to the api stream).

### Where threads and memory are set today (to unify into one setting)

| Binary / entry | Threads | Memory |
|---|---|---|
| `theta` (theta-cli) | `--threads N` on `nash`/`load`/`histories`/`line-stats`/`bunching`/postflop solve; 0 = all cores (`available_parallelism`), 1 = repeatable Monte Carlo | postflop solve: `--memory-mb` (refuses a bigger tree); preflop: none (tree size is predicted, not limited) |
| JSON API (CLI `call`, MCP, HTTP) | `"threads"` in each operation's arguments (default 0 = all cores for `nash`/`selfplay`, 1 for `line_stats`) | `"memory_mb"` on the postflop solve |
| `theta-server` | per request, as above | live sessions: `THETA_LIVE_SESSIONS` (8), `THETA_LIVE_IDLE_SECONDS` (3600), `THETA_LIVE_MAX_BYTES` or `THETA_LIVE_MEMORY_PERCENT` (50% of RAM), `THETA_LIVE_AUTOSAVE_SECONDS` |
| `theta-upi` | `set_threads N` (Pio's command; default all cores), a rayon pool per `go` | Pio's `estimate_tree` / `build_tree` report only |
| library users of theta-postflop | rayon's global pool: `RAYON_NUM_THREADS` | none |
| theta-core internals (FGS, end values, DE-ICM, review, `theta-data`) | always `available_parallelism()`, not configurable | none |
| `theta-check` / `referee` | rayon global pool | `THETA_MEM_GB` (10), `THETA_COMPRESS=1` (16-bit storage); `scripts/referee_par.sh` sets them per job |

A single setting could be: `THETA_THREADS` (default: all cores) and `THETA_MEMORY` (bytes or % of RAM, default
e.g. 75%), read once in theta-core into a `Resources` value that every entry point uses as its default; per-request
`threads` / `memory_mb` stay as overrides. The internals that ignore it today (FGS, end values, DE-ICM) would then
nest correctly: a job given 4 threads should not start 11 FGS threads.

### Memory budgeting

- theta-core predicts the bytes of a preflop tree before building it (`mc/memory.rs`, `McSolver::tree_sizes`,
  exact to the allocation) and reports HRC's own estimate next to it.
- theta-postflop reports nodes and bytes at `build_tree` / `estimate_tree` (Pio's formula, `pio_mem.rs`).
- Machine memory is read per platform: Linux `/proc/meminfo` and `/proc/self/status`; macOS `sysctl hw.memsize`,
  `vm_stat`, `proc_pid_rusage`; FreeBSD `sysctl hw.physmem`; Windows `GlobalMemoryStatusEx` /
  `K32GetProcessMemoryInfo` (theta-server `system.rs`, theta-upi `session.rs`). Nothing yet refuses or
  shrinks a solve to fit the machine; the user splits work by hand (CLAUDE.md: jobs x threads, 16-bit storage).

### GPU

None yet. No Metal, CUDA, Vulkan or wgpu code or dependency anywhere. What is possible:

- **Metal (macOS, Apple silicon)**: unified memory, so the regret / strategy arrays of theta-postflop could be
  shared with the GPU without copies (`MTLBuffer` with `storageModeShared` over the existing allocation, via the
  `metal` or `objc2-metal` crates). The DCFR update per node (regret discount, regret matching, strategy sum) is
  a flat elementwise kernel over hands x actions; the showdown/fold evaluation per river node is the expensive
  part and maps to a sorted-strength prefix sum per node. Float results would not be bit-identical to the CPU
  (different FMA/rounding), so it must be a separate mode checked by theta-check against the CPU engine.
- **CUDA / Vulkan (Linux, Windows)**: the same kernels through `wgpu` (portable: Metal, Vulkan, DX12) would cover
  all three from one code base at some cost against hand-written Metal/CUDA.

## Floating point: what can differ between machines

pie-rs claimed bit-identical results on every platform. What holds in theta:

- **No implicit FMA, no reordering.** Rust never contracts `a * b + c` or reassociates float sums (there is no
  fast-math); `mul_add` is always fused, in hardware or in software. So the same code gives the same bits on
  arm64 and x86_64, portable or `target-cpu=native`, as long as the operations are the same.
- **Transcendental functions.** HRC-derived code (theta-core `jmath.rs`) uses fdlibm algorithms: `exp` and `pow`
  from the `libm` crate pinned at `=0.2.16`, `ln` ported in place. Those are bit-identical everywhere. But other
  code calls the platform's libm through `f64::exp`, `exp_m1`, `powf`, `ln`, `sin`/`cos`, which can differ in the
  last bit between macOS, glibc, musl, FreeBSD and the MSVC runtime:
  - `theta-core/src/mtt_de.rs` (DE-ICM: `exp`, `exp_m1`, the default MTT ICM method for large fields).
  - `theta-postflop/src/solver.rs` (DCFR discount weights: `powf`; one call per iteration, not per node).
  - `theta-api/src/gui/mttstacks.rs` (random stacks: `ln`, `sin`, `cos`).
  A last-bit difference can flip a tie and send a solve down another path. Fix: route them through `libm::`
  (pinned) like `jmath.rs` does (see Issues / Possible improvements).
- **Thread count and scheduling.** Results that depend on the number of threads, or on timing:
  - `McSolver::run_parallel` (Monte Carlo with `threads > 1`): threads update shared regrets without locks (HRC's
    method), so the result depends on interleaving. `threads: 1` with a `seed` is repeatable.
  - theta-postflop sums the flop's turn-card children with rayon `reduce` (`solver.rs`): the shape of the
    addition tree follows rayon's work splitting, which depends on stealing, so the last bits of a flop solve
    can depend on thread count and timing (MEASURED below). `set_threads 1` is repeatable.
- **Hash order.** `HashMap` with the default random hasher is used in theta-core (18 places); where its
  iteration order reaches output or float sums, two runs can differ. Not seen in tests.

## Possible improvements (not done tonight)

IMPROVEMENTS

## Issues for other streams

ISSUES
