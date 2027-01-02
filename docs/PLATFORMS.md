# Platforms

Where theta builds, how it was checked, what it uses of the hardware on each platform, and what can make its
numbers differ between machines. Kept by the platform stream (W3); first written 2026-12-14.

## Install and build

theta is built from source with Rust's own tools. Every platform needs the same steps; what differs is how to
get a C compiler (QuickJS and mimalloc are compiled from C during the build), and for the GPU path, its driver.

### Setup (scripts/setup.sh, scripts/setup.ps1; 2026-12-19)

One command does all of it: finds the system, CPU and GPUs, installs what is missing, picks the cargo features, builds,
builds a copy tuned for this processor (kept only if it gives the same bits), runs a tiny river solve with
`"device": "gpu"` and checks where it ran, and prints a one-screen summary (what it
installed, which GPU path is active, or exactly why not and the fix).

    scripts/setup.sh                                              # macOS, Linux, FreeBSD
    powershell -ExecutionPolicy Bypass -File scripts\setup.ps1    # Windows

| Option (`.ps1`) | |
|---|---|
| `--dry-run` (`-DryRun`) | print the plan with every command; change nothing (no install, no download, no build) |
| `--yes` (`-Yes`) | accept every install without asking (CI, containers, rented GPU pods); otherwise it asks before each one, and without a terminal to ask on it installs nothing and prints the command |
| `--deps-only` (not on Windows) | the GPU dependencies and their check only, no Rust, no build: what `scripts/gpu-cloud` pods run before building (`scripts/setup.sh --deps-only --yes`; exit 0 when Vulkan sees the GPU) |
| `--gpu` / `--cpu` (`-Gpu` / `-Cpu`) | build the GPU path even without a GPU found (a software adapter: Mesa lavapipe; what CI does) / build without it and install no driver |
| `--portable` (`-Portable`) | skip the copy tuned for this processor. By default (release profile), after the portable build setup runs `build-native.sh` / `.ps1` (same features, through `THETA_FEATURES`): a `-C target-cpu=native` build into `target-native/release/`, used only if its answers on the same-bits solves are byte-identical, else the portable build (GTOpen 1.51's idea; results/setup_2026-12-19 for its extra build time) |
| `--profile P` (`-CargoProfile P`) | cargo profile, default `release` (CI: `fast-test`) |
| `--no-verify` (`-NoVerify`) | skip the GPU solve at the end |

What it does per system and GPU:

| System | GPU found | Installs (only what is missing, after asking) | Build |
|---|---|---|---|
| macOS, Apple silicon | Apple GPU (Metal is part of macOS) | Rust (rustup), the Command Line Tools (`xcode-select --install`) | `--features gpu` (the Metal kernel) |
| macOS, Intel | | the same | CPU (the Metal kernel targets Apple silicon) |
| Linux | AMD / Intel | the Vulkan loader and `vulkaninfo`, Mesa's Vulkan driver (RADV / ANV): apt `libvulkan1 vulkan-tools mesa-vulkan-drivers`, dnf `vulkan-loader vulkan-tools mesa-vulkan-drivers`, pacman `vulkan-icd-loader vulkan-tools vulkan-radeon` / `vulkan-intel`, zypper `libvulkan1 vulkan-tools libvulkan_radeon` / `libvulkan_intel`, apk `vulkan-loader vulkan-tools mesa-vulkan-ati` / `mesa-vulkan-intel` | `gpu-cubecl` |
| Linux | NVIDIA | the loader and `vulkaninfo`, and NVIDIA's GL/Vulkan user-space libraries of **exactly the running kernel driver's version** (`/proc/driver/nvidia/version`, else `nvidia-smi`): on a host the distribution's package of that version (Ubuntu `libnvidia-gl-<major>` or `-server`, Debian `nvidia-vulkan-icd`, Fedora RPM Fusion `xorg-x11-drv-nvidia-libs`, Arch `nvidia-utils`, openSUSE `nvidia-gl-G06`); in a container the libraries from NVIDIA's installer of that version (below); then `nvidia_icd.json` if missing | `gpu-cubecl` |
| Linux | none | a C compiler if missing (`build-essential`, `gcc`, `base-devel`, `build-base`) and Rust | CPU |
| FreeBSD | AMD / Intel | `vulkan-loader vulkan-tools mesa-dri` (pkg) | `gpu-cubecl` (not tested) |
| Windows | NVIDIA / AMD / Intel (Vulkan ships with the GPU driver: nothing installed for it; setup looks for Vulkan 1.2 and, where it is missing, says to update the graphics driver) | Rust (`rustup-init.exe` from static.rust-lang.org), the Visual Studio C++ build tools (winget) | `gpu-cubecl` |
| Windows | none | Rust, the build tools | CPU |

- **Never** a kernel driver, never a different driver version than the one loaded, never a package from outside the
  system's package manager except rustup's official installer (asked first, the only thing run from a download) and,
  in a container, NVIDIA's own installer archive (extracted, not run). If the NVIDIA versions cannot be matched it
  says so and theta stays on the CPU; the fix it prints is to update the driver and its user-space package together.
- **NVIDIA in a container** (Runpod and other GPU clouds: the runtime mounts only the compute part of the host driver,
  so wgpu finds no adapter; results/gpu_cloud_2026-12-19_nvidia_l4_phase0): setup downloads
  `NVIDIA-Linux-<arch>-<version>.run` of the host driver's version from download.nvidia.com, extracts it (its own
  checksum is checked; the installer is never run, so nothing the runtime mounted is replaced and no kernel module is
  touched), copies only NVIDIA's own `lib*nvidia*.so.<version>` files the container lacks next to the mounted ones,
  runs `ldconfig` and writes the ICD file. The distribution's packages are not used there: they would try to replace the
  runtime's mounted compute libraries. Running the installer with `--no-kernel-module` was the other option; the
  extraction (scripts/gpu-cloud/nvidia_vulkan.sh first) is what was proven on an L4 with driver 595.112.13.
  Where the runtime does mount the graphics libraries and the ICD (Runpod RTX 4090, driver 580.196.07), setup adds
  only what NVIDIA's GLX library links against (`libglvnd0`, `libegl1` on Ubuntu): without libglvnd the loader skips
  the ICD and Vulkan lists no device.
- `auto` stays on the CPU until `theta tune` has measured the GPU faster on that machine, so building with the GPU
  feature changes no answer and no speed by itself; only `"device": "gpu"` (or `THETA_DEVICE=gpu`) asks for it.
- Exit status: 0 done (the GPU path works, or there is no GPU and the CPU build is right); 1 a step failed; 2 usage;
  3 a GPU was found (or `--gpu` asked for) but solves cannot use it yet. Safe to run again: a second run installs
  nothing and rebuilds only what changed.
- Test overrides (CI's container matrix, `.github/workflows/setup.yml`): `THETA_SETUP_GPU=nvidia:VERSION[:NAME]`,
  `amd`, `intel` or `none` replaces the GPU detection, `THETA_SETUP_CONTAINER=0|1` the container detection,
  `THETA_NVIDIA_VERSION` the NVIDIA driver version.
- CI (setup.yml, on every CI run): dry runs for each GPU vendor and real installs (the loader, `vulkaninfo`, Mesa's
  software driver; for NVIDIA in Ubuntu the extraction of driver 595.112.13's libraries) in Debian 12, Ubuntu 24.04,
  Fedora 41, Arch, openSUSE Tumbleweed and Alpine containers; a real setup on the Ubuntu runner
  and the Windows runner (lavapipe as the GPU), each ending in a solve that must run on the GPU; a dry
  run on macOS. Not tested by CI: real NVIDIA, AMD and Intel GPUs (Linux hosts and Windows), FreeBSD.
- On a real NVIDIA GPU: `scripts/gpu-cloud/runpod.sh run --script scripts/gpu-cloud/setup_check.sh` runs
  `scripts/setup.sh --yes` on a bare `ubuntu:24.04` pod, then `theta tune --quick` and a `gpu_only` solve
  (results/gpu_cloud_2026-12-20_setup_check: RTX 4090 in a container, 11 minutes end to end, GPU path active).
  The tuned build needs Python for its same-bits check; setup installs `python3` when there is none (asked).
- Whether the GPU feature (`gpu-cubecl` since the WGSL kernel's retirement, 2026-12-22) should be a default feature:
  results/setup_2026-12-19/README.md (measured `gpu-wgpu`).

### By hand

| OS | Before the first build |
|---|---|
| macOS (Apple silicon or Intel) | `xcode-select --install` (command line tools), then Rust: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \| sh` |
| Linux (x86_64, aarch64) | a C compiler and git: Debian/Ubuntu `sudo apt install build-essential git curl`, Fedora `sudo dnf install gcc gcc-c++ git`; then rustup as above |
| FreeBSD | `pkg install rust llvm git` (rquickjs generates its bindings there, which needs libclang: `export LIBCLANG_PATH=/usr/local/llvm19/lib` or whichever `llvm*` is installed) |
| Windows (x86_64) | Rust from <https://rustup.rs> with the default MSVC toolchain, and Visual Studio Build Tools with "Desktop development with C++" (rustup offers to install it). Git for Windows as installed: `theta/.gitattributes` (`* -text`, 2026-12-18) checks every file out as stored, so `core.autocrlf` no longer matters. |
| Windows, GNU toolchain | possible (`rustup target add x86_64-pc-windows-gnu`, MinGW-w64 gcc/g++ on `PATH`); built by CI, not tested |

**The compiler** is named in `theta/rust-toolchain.toml`: 1.101.0, for every build (yours, CI's, the desktop app's, the GPU pods'). With rustup nothing is to be done: the first `cargo` in the folder fetches it.
Rust from a system's package manager does not read that file: 1.97.1 or newer builds (`rust-version`), older is refused. 1.97.0 itself builds wrong code from right Rust in some settings: an ante of 0 was refused in
incremental builds. `crates/theta-runtime/tests/compiler.rs` runs that case in nine settings with the compiler at hand, and fails where a workflow or a script names another version.
Targets belong to one version: those added to another toolchain (for `cross-check.sh`, `check-mac-gpu.sh --type-check`, `build-x86-v3.sh --target`) are added again with `rustup target add TARGET`, run inside `theta/`.

Then, in the `theta` directory:

    cargo build --release                # about 5-10 minutes the first time (fat LTO)
    cargo test --release --workspace --exclude theta-check

The programs land in `target/release/` (`.exe` on Windows):

| Program | What it is |
|---|---|
| `theta` | the CLI: preflop, ICM, ranges, Monte Carlo, postflop, `theta call <operation>` (docs/USAGE.md) |
| `theta-website` | MCP + HTTP API + web GUI |
| `theta-upi` | Pio-style UPI command interpreter (2-way postflop) |
| `theta-data` | builds and inspects the preflop all-in tables (`2wh.dat`, `3wh.dat`) and converts data files to theta's `.tdat` |
| `theta-release` | the release tool (`scripts/ship.sh`) |

**Data files.** A normal build carries its tables inside (theta's `3wh.tdat`, `2wh.tdat` and the abstractions'
`.tdat` files). The programs also look in `THETA_DATA_DIR` and in `crates/theta-preflop/data` of the source tree they
were built from (theta's `.tdat` first, then HRC's `3wh.dat` / `.dat.br`), so a slim build
(`--no-default-features`) moved elsewhere needs `THETA_DATA_DIR` pointing at a copy of `crates/theta-preflop/data`.

**CPU-tuned build** (optional, for the machine it is built on): `scripts/build-native.sh` (macOS, Linux, BSD) or
`powershell -ExecutionPolicy Bypass -File scripts\build-native.ps1` (Windows). It builds `theta`, `theta-upi` and
`theta-website` with `-C target-cpu=native` into `target-native/release/`, runs the same solves with both builds,
and prints the directory to use: the tuned one only if every result is byte-identical. `--fast` / `-Fast` uses
thin LTO. Worth it most on x86_64 (AVX2 + FMA, see SIMD below); on Apple silicon the portable build already
targets the M1 and later. For x86_64 builds that run on any machine since 2013-2015, `scripts/build-x86-v3.sh` builds an
x86-64-v3 copy next to the portable one, which the portable programs start on a processor that has AVX2 (the default
since 2026-12-20; `THETA_X86_LEVEL=baseline` turns it off; "x86_64: AVX2 and FMA"). On x86_64 the tuned build avoids
gather / scatter instructions (`+prefer-no-gather,+prefer-no-scatter`): with them it was twice as slow on an Intel
Xeon and up to 22 % slower on AMD Zen 4 (results/cpu_x86_2026-12-20).

**Threads and memory**: all cores and the available memory (without swapping) by default; one setting for every program
(`THETA_THREADS`, `THETA_MEMORY_MB`, per-call `threads` / `memory_mb`): "Where threads and memory are set" below.

**Known platform issues** (details and fixes under "Issues" at the end; the per-OS audit of 2026-12-18 and its ranked
fix list are below, "Per-OS audit"):

- FreeBSD and other BSDs: the build needs libclang (`pkg install llvm`) for QuickJS's bindings.
- x86_64: the portable build vectorises at SSE2 width and runs theta-pio's fused multiply-adds (Pio's arithmetic)
  through the C library's `fmaf`; the x86-64-v3 build (`scripts/build-x86-v3.sh`, same bits) is 5-15 % faster on real
  x86 hardware and is started by default when it is there ("x86_64: AVX2 and FMA").
- Windows with more than 64 logical processors: theta counts one processor group (at most 64); ranked fix 2.
- Programs moved away from the source tree need `THETA_DATA_DIR`.
- Fixed 2026-12-18: aarch64 Linux compiles (Issues, 1); no test writes to `/tmp` (Issues, 2); Windows could not check
  the repository out (files named `r:0`, `r:0:c`: Issues, 8).

## Status (2026-12-18)

Two kinds of checks. **check**: `cargo check --release --workspace --all-targets --target <t>` from macOS (M3 Pro),
`scripts/cross-check.sh --all-targets` (tests, examples and benches too). Foreign targets are checked with a stub C
compiler (`scripts/stub-cc.sh`): `cargo check` never links, so this checks all Rust code under that target's `cfg`,
but not the C of QuickJS and mimalloc. **build + tests**: real builds and test runs, on this Mac (natively, under
Rosetta 2, in Docker) and in CI, which runs in the public repository github.com/kkhuong/theta since 2026-12-18
(`.github/workflows/ci.yml`; first run 50370371363 on main at ce5c3b8).

| Target | check | build + tests | Notes |
|---|---|---|---|
| aarch64-apple-darwin | ok | this Mac: the whole suite (`scripts/test-affected.sh`, every merge's gates); CI `macos-15`: all three shards pass (run 50431055615, 2026-12-18) | primary |
| x86_64-apple-darwin | ok | this Mac under Rosetta 2, correctness only: theta-runtime, -cards, -payout, -postflop, -preflop, -pio (734 tests) pass as baseline and as x86-64-v3 (735), and `same-bits.sh` finds the two builds' answers identical ("x86_64: AVX2 and FMA"); CI `macos-15-intel` (run 50431055615): every test but `os::tests::machine_figures` (the peak-RSS check, on that runner only; the test now prints the value it got) | on main only: its runners queue for an hour |
| x86_64-unknown-linux-gnu | ok | CI `ubuntu-24.04`: **all pass** (run 50431055615, the three shards; before the fixes 1237/1239: the goldens' recorded RAM and the leaf net's `tanh`); `x86-v3`: same bits baseline vs x86-64-v3 on 20 cases, the solver crates' tests on v3, `THETA_X86_LEVEL=auto` seen exec'ing the v3 program | primary |
| aarch64-unknown-linux-gnu | ok (the `c_char` issue is gone) | CI `ubuntu-24.04-arm`: **all pass** (run 50431055615); Docker here: builds, 42 tests passed before the run was stopped (memory, "Linux test run") | primary |
| x86_64-unknown-freebsd | ok (with `bindgen` for rquickjs, see below) | CI VM job (weekly / on demand): not run yet | |
| x86_64-pc-windows-msvc | ok (tests compile) | CI `windows-2025`: **all three shards pass** (run 50431055615) after the fixes of Issues 8 and 9 and a graceful socket close in theta-website; `x86-v3`: same bits and the v3 solver tests pass | |
| x86_64-pc-windows-gnu | ok | CI cross-build from Linux (MinGW): builds (run 50370371363) | not run: tests would need Wine |
| theta-desktop (Tauri, own workspace) | ok on macOS | CI `satellites`: Linux, macOS and Windows build (run 50431055615) | Linux needs webkit2gtk-4.1 |
| theta-tracker (own workspace, `--features postgres`) | ok on macOS | CI `satellites` as above | |

Scripts (all in `scripts/`):

- `cross-check.sh [--all-targets] [targets...]`: the check above. Needs `rustup target add` for each target (all seven
  are installed on this Mac).
- `linux-test.sh [--amd64]`: copies what a checkout holds (tracked and new files) into the official `rust:1` image
  (4 CPUs, 4 GB by default: `THETA_DOCKER_CPUS`, `THETA_DOCKER_MEM`, `THETA_TEST_THREADS`), builds the workspace and
  runs its tests in the fast-test profile (`THETA_PROFILE=release` for the shipped one; `THETA_TEST_FILTER`);
  prints the totals and the failed tests. Registry and target dir are Docker volumes, so reruns are incremental.
  `THETA_PATCH=file.diff` applies a patch to the copy only (to get past someone else's half-finished edit). `--amd64`
  needs an amd64 image (not on this Mac; emulated it would take hours).
- `build-native.sh` / `build-native.ps1`: CPU-tuned build (above); `build-native.sh --check DIR_A DIR_B` compares two
  existing builds with `same-bits.sh`. The `.ps1` is a port of pie-rs's and has not been run (no Windows / PowerShell
  here).
- **What fails only on Windows** (2026-12-24, `results/windows_kinds_2026-12-24`), in the order to use them:
  `scripts/check-windows.sh` reads the source (two seconds; group 10 of check-arch, so pre-ci runs it; a line that is
  right says why in a `windows: REASON` comment; `--rules` says what to do instead); `scripts/wine-tests.sh` runs the nextest
  profile `windows-first` on Windows builds under Wine on Linux, and says what Wine cannot show; CI's `windows-first` job runs the
  same profile on Windows. The shared code: `theta_runtime::files` (replace a file, write one whole, names Windows
  accepts) and `theta_runtime::tempdir` (`canonical` without `\\?\`, `TempDir`). A test that fails on Windows only goes
  into the profile, and its kind into the check when a text can show it.
- `build-x86-v3.sh`, `same-bits.sh`, `x86-ab.sh`: the x86-64-v3 build, the byte-for-byte answer check of two builds,
  and phase 2's A/B on real x86 hardware ("x86_64: AVX2 and FMA").
- CI: `.github/workflows/ci.yml`, the root workflow of github.com/kkhuong/theta (pushed from the monorepo's theta/
  with `git subtree` after each merge; `gh run list -R kkhuong/theta` shows the runs). Jobs: `test` (five targets,
  each in 2 to 4 parts, 14 for a merge train on Linux x86_64: `scripts/ci-part.mjs`, each part builds only the test programs it runs;
  part 1 adds every program and example, the doctests, check-docs, check-arch, the smoke test and the saves; every part fails when its
  tests leave a file in the checkout),
  `windows-first` (trains only, which run nothing else on Windows: the tests that meet Windows itself, in two parts),
  `theta-check` (the postflop-solver cross-check, Linux and macOS), `x86-v3` (Linux and Windows: the
  x86-64-v3 build's answers against the baseline's with `THETA_X86_LEVEL=auto` under `strace`; nightly, weekly and on demand also the solver crates' tests on that build),
  `satellites`, `windows-gnu`, `freebsd` (weekly / on demand), `lint`, and the unsafe gate's heavy checks:
  `unsafe-checks` (nightly Miri and AddressSanitizer on ubuntu-24.04 and macos-15 for every push to main, the weekly
  schedule and on demand; the whole-suite ASan weekly / on demand) and `kani` (the proof harnesses spread over up to
  6 jobs by measured time, ubuntu-24.04: all of them weekly and on demand, the ones whose covered code changed on pull
  requests and on main's push; docs/agents.md section 9).

## Linux test run (Docker)

**2026-12-18** (`THETA_COMPAT=hrc scripts/linux-test.sh`, fast-test profile, rust:1 = rustc 1.100.1, aarch64 Linux in
Docker Desktop, 4 CPUs / 4 GB): this Mac had no Docker image left (the VM disk had been emptied on 2026-12-16), so
`rust:1` (arm64) was pulled. The workspace built, including theta-study (which reads `results/` folders the old
fixed file list did not copy: `linux-test.sh` now copies what a checkout holds, tracked and new files). 13 test
binaries ran, 42 tests passed and none failed, but theta-api's library tests were killed by the container's 4 GB
limit (SIGKILL: four test binaries at a time, each sizing its solves to half of the container's available
memory). The run was then stopped: the Docker VM had grown to 8.1 GB of the Mac's memory and swap grew by 0.9 GB
(the rule: stop Docker when swap grows); image and volumes were removed afterwards. aarch64 Linux is now covered by
the public CI's `ubuntu-24.04-arm` job (Status). To repeat here, give the container more memory or fewer test
threads (`THETA_DOCKER_MEM=6g` or `THETA_TEST_THREADS=2`), on an otherwise idle Mac.

**2026-12-14:**

`scripts/linux-test.sh` on 2026-12-14, Debian `rust:1` image (rustc 1.100.1), aarch64 Linux in Docker Desktop's VM
on the M3 Pro, 4 CPUs / 4 GB, thin LTO, with the aarch64 `c_char` patch to theta-pio (Issues, 1) applied to the
copy:

- Build: ok (whole workspace including theta-check, theta-multiway).
- `cargo test --release --workspace --exclude theta-check --no-fail-fast`: **642 passed, 39 failed, 3 ignored** (sum of the `test result` lines; 40 test names are reported FAILED, one
  binary's summary line is missing from the log).
  That tree had no `.cargo/config.toml` yet, so the tests ran with `THETA_COMPAT` unset (fixed mode) instead of HRC
  mode, and `docs/operations.md` and `.githooks/pre-commit` were missing. Every failure is one of those:
  - HRC-mode tests run in fixed mode (34): theta-preflop lib (4), `history_fixtures` (2), `mc_fixtures` (5),
    `nash_fixtures` (2), `review_fixtures`, theta-library (5), theta-script `context_api_values`, theta-api
    (branch, bunching, json_export, linestats, pio x3, postflop_export, selfplay x2, tracker, viewer,
    `library::tests::libraries_on_disk`), theta-website `refuses_api_requests_addressed_to_unknown_hosts` (asserts
    the compat name is `hrc`).
  - missing files (5): `operations_md_is_up_to_date`, four theta-update `publish` tests (`.githooks/pre-commit`).
  - stale after the rename (1): theta-update `reads_release_json` expected `pie-rs-version.txt` (fixed).
- **Same bits as macOS.** The same theta-preflop tests run on the Mac with `THETA_COMPAT=fixed` fail with exactly
  the same numbers to the last printed digit: MC fixtures (`strategy checksum 441434.4538700781`, `stored values
  -44500894022.73926`, `convergence indicator 2195.990425619763`), DE-ICM over 120 players at other tables
  (`end equity 1.7787269313589473`, which uses the system `exp`: glibc and Apple agree on these arguments), and an
  ICM review value compared as raw bits (`4578293044899563438`). So aarch64 Linux and macOS compute the same floats
  on these paths.
- The rerun in HRC mode was stopped half-way (the Mac ran out of memory with three streams building; Docker was
  shut down). With the root files now in place, `THETA_COMPAT=hrc scripts/linux-test.sh` is the check to repeat;
  on the Mac the affected crates pass (theta-preflop lib 122/122, theta-update, theta-library, theta-script,
  theta-save, theta-data all green).
- x86_64 Linux: compiled by `cargo check` only; Docker would emulate it with QEMU on this Mac (several times
  slower than the arm64 run, which already took about 45 minutes), so it is left to CI (`ubuntu-24.04`).

## Hardware, per platform

### Threads

theta has two kinds of parallel code:

- **theta-preflop (preflop, ICM, FGS, Monte Carlo; from pie-rs)** uses `std::thread::scope`, not rayon. The thread
  count is `theta_preflop::resources::threads()` (the call's `threads`, else `THETA_THREADS`, else
  `available_parallelism()`). Workers take small batches from an atomic counter (FGS values, `nash.rs` end values,
  theta-study's review of imported hands, `theta-data`, and since 2026-12-14 `McSolver::run_parallel`: 1024 deals at a time, all threads
  updating the same regrets without locks, as HRC does), which balances itself across fast and slow cores.
  `mtt_de` splits its nodes into equal parts (each node costs the same). A worker runs with a budget of one thread
  (`resources::as_worker`), so FGS inside an end valuation, or DE-ICM inside FGS, does not start threads of its own.
- **theta-postflop (from hiros-rs)** uses rayon: `par_iter_mut` over the flop's turn cards (`solver.rs`, `fast.rs`)
  and `rayon::join` for the two players' results. theta-upi builds its own pool per `go` with `set_threads`
  threads (default `THETA_THREADS`, else `available_parallelism()`); theta-api builds a pool of
  `resources::threads()` per solve (2-way and the postflop engine's 3-player mode); other library callers use rayon's global pool (`RAYON_NUM_THREADS`).

What `available_parallelism()` returns:

| Platform | Value | Comment |
|---|---|---|
| macOS, Apple silicon | all cores, performance + efficiency (M3 Pro: 5 P + 6 E = 11) | no way to pin; macOS places threads by QoS. A process started at background QoS (`taskpolicy -b`, some launchd jobs) is kept on E cores. |
| macOS, Intel | logical CPUs (with Hyper-Threading) | |
| Linux | CPUs in the affinity mask, capped by the cgroup quota (`cpu.max`) | so `docker --cpus 4` gives 4 even though `nproc` shows all. |
| Windows | `GetSystemInfo().dwNumberOfProcessors`: the logical processors of one processor group (at most 64) | read in std's source, 2026-12-18: above 64 logical processors theta uses one group's count, though Windows 11 / Server 2022 would spread its threads over every group; process affinity and job-object CPU limits are not read (Per-OS audit, ranked fix 2). |
| FreeBSD | CPUs in the cpuset | |

**Apple silicon P/E cores.** An E core of the M3 Pro has lower clocks and much less L2 (4 MB shared by the 6 E cores, 16 MB by the 5 P
cores: `sysctl hw.perflevel1.l2cachesize`), so it does perhaps half a P core's work on this code (not measured
here). `theta_preflop::sysinfo::performance_cores()` reports the P cores.
Work handed out from a shared counter (theta-preflop, including Monte Carlo since 2026-12-14) and rayon's work
stealing (theta-postflop) use both kinds fully. Before, `McSolver::run_parallel` gave every thread 1/11 of the
deals; measured on an idle M3 Pro that cost only ~3% (macOS moves threads between P and E cores, so equal shares
finish within 0.2-0.3 s of each other), not the ~30% estimated earlier. The E cores add about 40-50% to the P cores'
Monte Carlo throughput (5 threads 9.5-11 s, 11 threads 6.8-7.3 s for 5M deals of an 8-max tree):
`results/perf2_2026-12-14.md`.

### SIMD

- No explicit SIMD anywhere (no `std::arch` intrinsics, no `#[target_feature]`): the hot loops are plain Rust that LLVM
  vectorises (`crates/theta-postflop/src/simd.rs` says why the hand-written NEON / AVX2 versions were dropped). The
  only instruction picked by architecture is `cpu_cycles()` in theta-pio (`cntvct_el0` on arm64, `rdtsc` on x86_64).
- theta-pio reproduces PioSOLVER's AVX arithmetic in portable code: `avx_approx.rs` emulates `vrcpps` /
  `vrsqrtps` bit for bit from a measured table, so the arm64 and x86_64 builds compute the same bits.
- `f32::mul_add` appears only in theta-pio (`avx_approx.rs` and the v4 walks, `walk/v4_large.rs`: Pio's fused
  multiply-adds); theta's own kernels (theta-postflop, theta-preflop) have none, so they round every multiply and add
  separately on every target. A `mul_add` is always fused: one instruction on arm64 and on x86_64 with FMA, a call to the
  C library's `fmaf` on baseline x86_64 (exactly rounded too, so the bits are the same, but a call per element in a hot
  loop and nothing vectorised around it).
- Vector width: NEON (4 floats) on arm64; on x86_64 the portable build targets the baseline (SSE2, 4 floats; macOS
  x86_64: SSE4.1), half of what AVX2 does. Next section.

### x86_64: AVX2 and FMA (2026-12-18)

Settled in phase 1 of the cross-platform plan (docs/ROADMAP.md); measured in phase 2 on five x86 machines on 2026-12-20
("Phase 2 measured" below).

**Decision: an x86-64-v3 build next to the portable one, started by the portable one (`THETA_X86_LEVEL` unset or
`auto`; on by default since 2026-12-20, `baseline` turns it off).** Compared with run-time dispatch:

| | x86-64-v3 build beside the baseline | run-time dispatch (`is_x86_feature_detected!` + `#[target_feature]` copies) |
|---|---|---|
| what gets AVX2 / FMA | every loop of every crate: the postflop kernels, theta-pio's `mul_add` walks, the 8- and 16-bit storage codecs, the preflop engine, the evaluator (BMI2, LZCNT, POPCNT too) | only the loops given a copy; the recursive walks between them stay baseline (a `#[target_feature]` function is only vectorised where the loop is inlined into it), so each kernel needs its own copy |
| `unsafe` | none | one site per call into a `#[target_feature]` function, each through the unsafe gate (`safety/unsafe_sites.toml`, Miri cannot check the AVX2 path on this Mac) |
| same bits | by construction: Rust never contracts `a * b + c` into an FMA nor reorders float sums, and `mul_add` is exactly rounded in hardware and in `fmaf` alike | the same argument |
| cost | two x86_64 binaries per program (built twice, shipped twice); a launcher | larger code and a second copy of each kernel to keep in step; nothing for code not copied |
| desktop app | needs its own v3 build and the same launcher (it embeds the server) | free |

The v3 build is the upper bound of what dispatch could gain, with no `unsafe`, so it is what phase 2 measures first;
if it is not about 2 % faster anywhere, neither is dispatch, and both are dropped (our rule: keep only what
measures faster). If it is faster, phase 2 decides between shipping the two builds and moving the winning loops to
dispatch.

**How it works** (`crates/theta-runtime/src/x86_level.rs`):

- `scripts/build-x86-v3.sh [--target T] [--fast] [--bench] [--profile P]` builds `theta`, `theta-upi`,
  `theta-website` and `theta-data` twice (`--target` always given, so build scripts stay baseline; the v3 one with
  `CARGO_TARGET_<T>_RUSTFLAGS=-C target-cpu=x86-64-v3` in `target-x86-64-v3/`), copies the v3 programs into an
  `x86-64-v3/` folder next to the baseline ones and runs `scripts/same-bits.sh` on the two.
- `theta_runtime::x86_level::select_build()`, the first call in each of those programs' `main`: unless
  `THETA_X86_LEVEL=baseline` (or `v1`, `off`), a baseline build whose processor has every x86-64-v3 feature (AVX,
  AVX2, BMI1, BMI2, F16C, FMA, LZCNT, MOVBE, XSAVE and v2's, as `is_x86_feature_detected!` reports them, which includes the OS saving AVX
  state) starts `x86-64-v3/<its own name>`: `exec` on Unix (same process, arguments, environment and exit code),
  on Windows a child with the same console and arguments whose exit code it returns (Ctrl+C reaches both; the
  parent ignores it through `theta_runtime::os::on_stop`). `baseline`, `v1` or `off`: the program runs itself (the
  default until 2026-12-20). Anything else: a warning, then the program runs itself. A missing sibling or a processor without the features: the
  program runs itself, silently.
- A v3 build started on a processor without its features stops at once with a message (exit code 1);
  `THETA_X86_UNCHECKED=1` lets it run under an emulator that hides them. Best effort: the check is compiled for v3 too,
  so a processor without AVX may stop on an illegal instruction first (`auto` never starts v3 there).
- **Rosetta 2 on this Mac (macOS 26.5) runs AVX2 and FMA code** (a probe with `ymm` registers and `vfmadd` gave the
  same bits as the baseline and as arm64) **but its CPUID does not report AVX, AVX2, FMA, BMI or F16C** (only up to
  SSE4.2 and POPCNT; `sysctl machdep.cpu.features` under `arch -x86_64` agrees). So `auto` never picks v3 under Rosetta,
  which is right; the v3 programs and tests run there with `THETA_X86_UNCHECKED=1`.
- Untouched by it: the tuning file is shared by both builds (its fingerprint names the machine, not the build), and
  the solve cache keys include the executable's size and time, so the two builds keep separate cache entries.

**Checked on this Mac (2026-12-18)**, correctness only (no timing means anything under translation):

- x86_64-apple-darwin, baseline, under Rosetta: the test suites of theta-runtime, theta-cards, theta-payout,
  theta-postflop, theta-preflop and theta-pio (fast-test profile, 734 tests): **all pass**, theta-pio's UPI goldens
  byte for byte and theta-postflop's and theta-preflop's recorded values included, which were recorded on arm64.
- The same suites built with `-C target-cpu=x86-64-v3`, under Rosetta with `THETA_X86_UNCHECKED=1` (735 tests: one
  more, `a_v3_build_has_every_v3_feature`): **all pass**. The v3 `theta-upi` holds about 16,000 AVX (`ymm`) and
  `vfmadd` instructions, the baseline's 81.
- `scripts/build-x86-v3.sh --target x86_64-apple-darwin --profile fast-test`: `same-bits.sh` finds **every answer the
  same** in all 20 cases (5 preflop models, 5 postflop solves in f32 / 16-bit / compact storage and under ICM, and the
  UPI turn and river scripts under 5 algorithms, Pio's FMA walks included).
- Across instruction sets: the same 20 answers from the arm64 build (native) and the x86_64 build agree byte for byte
  except `nash_mtt_de` (Monte Carlo, one thread, seed 3, under DE-ICM), whose frequencies drift apart (7,083 of 11,241
  numbers differ), most likely because DE-ICM is the only case that calls the C library's `exp` / `expm1`, whose arm64
  and x86_64 versions can differ in the last bit, and one flipped comparison sends the seeded sampling down another path ("Floating point" below; ranked fix 7).
  HRC's MTT method (`nash_mtt_hrc`, fdlibm `exp` in `jmath`) agrees.
- Logs and probes: `results/xplat_phase1_2026-12-18/`.
- In CI (the public repository's `x86-v3` job, ubuntu-24.04 and windows-2025, whose AMD / Intel processors have
  AVX2): the same build and comparison natively in every run, the solver crates' tests on the v3 build in the nightly, and on Linux an `strace`
  check that the baseline starts `x86-64-v3/theta` (unset or `auto`) and does not with `THETA_X86_LEVEL=baseline`.

**Phase 2 (real x86 hardware): `scripts/x86-ab.sh OUT_DIR [--reps 5] [--skip-long]`** checks the processor, builds
both with the benchmark examples (fat LTO, as shipped), stops unless `same-bits.sh` agrees, runs `scripts/bench.sh ab`
(the two builds alternating case by case under one lock; bench.sh runs on Linux with GNU `time` and, untried so far, in Git Bash with
bash's `time` since 2026-12-18), then `bench.sh compare` in exact mode, and writes `OUT_DIR/README.md` with the machine
and the medians. It decided the default below (2026-12-20).

**In CI, nightly** (decided 2026-12-18: Windows speed is measured in CI; Linux will also get a rented session): the
`x86-nightly` job (windows-2025 and ubuntu-24.04, cron 07:40 UTC, never on a push) runs `scripts/ci-x86-nightly.sh`:
`x86-ab.sh` (same bits first, then the two builds alternating), then a large-pages trial on the portable build
(Linux: transparent huge pages `always` against the runner's default, rounds alternated; Windows: mimalloc's large OS
pages, which need the "Lock pages in memory" right; mimalloc reports when it is missing). Results: the run's summary
and the `x86-nightly-<os>` artifact (90 days). Shared runners are noisy: read ratios over several nights.

**Phase 2 measured (2026-12-20, results/cpu_x86_2026-12-20)** on rented x86 machines: AMD EPYC 9654 (Zen 4) and EPYC
9575F (Zen 5) CPU pods, the hosts of GPU pods with an AMD Threadripper PRO 5995WX (Zen 3), an Intel Xeon Platinum 8352V
(Ice Lake) and an AMD EPYC 7B12 (Zen 2). Postflop spots without ante; preflop cases with a 1bb BB ante.

- **x86-64-v3 against the portable build: 5-15 % faster, the same bits** (`same-bits.sh` on every machine). K72r
  (every thread): Zen 3 -5.2 %, Zen 4 -13.7 %, Ice Lake -8.7 %; turn -11 to -14 %; play_turn -8 to -15 %; nash6 -5 to
  -10 %. The only slower medians were one-thread cases of 0.1-5 s on the noisiest hosts, whose repeats overlap. So
  `THETA_X86_LEVEL` now defaults to `auto` (crates/theta-runtime/src/x86_level.rs); `scripts/same-bits.sh` and
  `scripts/bench.sh` set `THETA_X86_LEVEL=baseline` so that each runs the build it is given.
- **The tuned build and gathers.** With AVX-512, `-C target-cpu=native` lets LLVM turn the card-indexed reads at the
  end of the showdown and fold sweeps (`card[a]`, `reach[same[h]]`, the write `out[h]`) into gather / scatter
  instructions (29 in the Ice Lake build, none in x86-64-v3). The native build was **twice as slow as x86-64-v3 on the
  Intel Xeon** (turn 0.82 vs 0.41 s, K72r 139 vs 66 s) and 4-22 % slower on Zen 4; x86-64-v4 (AVX-512, generic tuning)
  was slow on Zen 5 too. With `-C target-feature=+prefer-no-gather,+prefer-no-scatter` (LLVM tuning features: same
  instruction set, same answers) native is as fast as x86-64-v3 or a little faster (Ice Lake turn 0.39 s), so
  `scripts/build-native.sh` / `.ps1`, which `scripts/setup.sh` runs by default, add them on x86_64. On Zen 3 (AVX2
  only) native, native without gathers and x86-64-v3 are equal.
- **Profile** (callgrind, one thread, turn: `perf` is not allowed in the pods): the showdown sweep is 55-68 % of the
  instructions with v3, `fold_into` 9-12 %, `walk` 3-5 %, `regret_match_into` 2.5-4 %; with compact storage the 8-bit
  encode 22-26 %. The sweep's serial f64 prefix sums fix the answer's bits, so it stays as it is (a branch-free
  zero-reach add, the same bits, measured no faster). Since 2026-12-23 the terminals of a river subtree are swept four at
  a time, one per SIMD lane, each lane with its own serial sums and so the same bits (`river.rs`, `lanes.rs`;
  results/cpu_speed_2026-12-23: with the encoder below, 2-way turn iterations take 0.75-0.8x the time in f32 and 0.6x
  in 16 bits, 3-way turns 0.6x on x86-64-v3; the portable SSE2 build gains less). arm64 (results/cpu_speed_arm64_2026-12-24): on by default, Apple silicon included
  (M3 Pro, 11 cores: 2-way turn iterations 0.68-0.78x the time, flops 0.72-0.83x, 3-way turns 0.54-0.60x); `THETA_RIVER_PHASES=1` / `0` turns it on or off anywhere, with the same answers.
- **Lanes in AVX registers** (2026-12-24, `simd::v`): the lane kernels' four f64 go through one AVX register in the v3 and
  native builds; the compiler had left the ICM kernels' inner loops scalar. ICM iterations and checks 5-12 % faster, 3-way
  chip EV up to 8 %, 2-way unchanged, the same bits (results/cpu_micro_2026-12-23; prefetch, unchecked reads and a
  profile-guided build gave nothing on top).
- **16-bit rows** (2026-12-23): Rust's saturating float-to-integer casts compile to one conversion per entry; the
  encoder now clamps, adds 1.5 x 2^23 and reads the code from the float's low bits, and takes the dither's hash as a
  running sum (`tree::whole`, `tree::dithers`): 3-5x faster per entry with v3, the same codes. arm64 has the running sum
  and keeps the casts, which NEON does on vectors.
- **Compact storage, 8-bit guard** (`fp8::guard_words`): rows with an odd number of hands were ORed one byte at a
  time; now word by word (a row that starts mid-word: `(w[j] >> 8) | (w[j + 1] << 8)`). Encode 2.5-4.6x faster on
  odd rows, equal on even ones; the compact turn solve 9.5-14 % faster and the compact river 14-16 % (Zen 2, Zen 3, Zen 5,
  Ice Lake, and this Mac: turn -13 %, river -16 %), the same codes (`fp8` tests against the byte encoder) and the same fingerprints.
- Not changed: dispatch inside one binary (`#[target_feature]` copies) is not needed while the v3 build exists and
  the native build has no gathers; the portable build stays SSE2 (its compact storage is 25 % slower than v3's on
  Zen 5: SSE2 has no 32-bit multiply for the codec's hash), which the default `auto` now skips where v3 is present.

### Allocator

- `theta` (theta-cli), `theta-website` and `theta-upi` use mimalloc (`#[global_allocator]`, `default-features =
  false`), built from C by `libmimalloc-sys` on every platform (MSVC needs the C++ build tools).

### Memory mapped from the OS, and files mapped between processes

- **Postflop trees** (`theta_postflop::arena`, streams W31 and W33): the row arenas (regrets, strategy sums) and the
  node arena (node bodies, child and action lists) are blocks of 1 MiB and up mapped from the OS, `mmap` / `munmap`
  (`libc`) on every Unix, the system heap (`VirtualAlloc` behind `HeapAlloc` for blocks this size) on Windows, and
  returned when the tree is dropped. Sizes are padded to 16 KiB, a multiple of every supported page size (4 KiB
  x86_64, 16 KiB Apple silicon, 4-64 KiB aarch64 Linux). No allocator behaviour is assumed. A row block holds at most
  2^32 entries and a metadata chunk 4 GB (since 2026-12-18 the handles keep 32-bit offsets and lengths: 16 bytes on
  every target); a larger arena is several blocks, each the rest of the tree's exact count.
- **Preflop tables** (`theta_preflop::native::mapped`, stream W33): the decoded three-way and FGS tables are files in
  theta's cache directory (`~/Library/Caches/theta/tables` on macOS, `$XDG_CACHE_HOME/theta/tables` or
  `~/.cache/theta/tables` on Linux and other Unix, `%LOCALAPPDATA%\theta\cache\tables` on Windows;
  `THETA_TABLE_CACHE_DIR`), mapped read-only with `memmap2`: `mmap` on Unix, `CreateFileMappingW` / `MapViewOfFile`
  on Windows, so concurrent processes share the pages. The values start at byte 4096 (aligned for `f64` on every
  platform; checked at run time) and are stored in the machine's own byte order with a tag in the header: a file
  from a machine of the other order (none of the supported targets, all little-endian, but checked) is rebuilt.
  Replacing a file is a write to a temporary file and a rename: on Unix processes that still map the old file keep
  it; on Windows a mapped file cannot be replaced, so a process that rebuilt the table while another maps the old
  one keeps its numbers in its heap. Any failure to write or map falls back to the heap with the same numbers
  (`THETA_TABLE_CACHE=off` forces that).

### Where threads and memory are set

One setting since 2026-12-14 (`theta_preflop::resources`; user guide: docs/USAGE.md §15):

- **Threads**: a call's `threads` (JSON operations, `--threads` in the CLI; the JSON API applies it to the whole
  call, down to FGS and DE-ICM), else `THETA_THREADS`, else every core. A worker thread of a parallel part runs with
  a budget of one, so nested parallel code does not multiply threads.
- **Memory**: a call's `memory_mb` (`memory_limit_mb` for multiway), else `THETA_MEMORY_MB`, else
  `sysinfo::available_memory()` (half of it before 2026-12-18). Postflop, multiway and Monte Carlo preflop refuse a tree above it before
  allocating (with the estimate in the message).

| Binary / entry | Threads | Memory |
|---|---|---|
| `theta` (theta-cli) | `--threads N` on `nash`/`load`/`subtree-from`/`histories`/`line-stats`/`bunching`/postflop solve; 0 = `THETA_THREADS` or all cores; 1 = repeatable Monte Carlo | `--memory-mb` on `nash` (Monte Carlo) and postflop solve; default `THETA_MEMORY_MB` or the available memory |
| JSON API (CLI `call`, MCP, HTTP) | `"threads"` in any operation's arguments is the budget of the call (line statistics default to 1) | `"memory_mb"` (postflop, Monte Carlo `nash`), `"memory_limit_mb"` (multiway) |
| `theta-website` | per request, as above; `THETA_THREADS` in its environment is the default; a live session keeps the budget of the call that started it | live sessions: `THETA_LIVE_SESSIONS` (8), `THETA_LIVE_IDLE_SECONDS` (3600), `THETA_LIVE_MAX_BYTES` or `THETA_LIVE_MEMORY_PERCENT` (50% of RAM), `THETA_LIVE_AUTOSAVE_SECONDS` |
| `theta-upi` | `set_threads N` (Pio's command); default `THETA_THREADS`, else all cores | Pio's `estimate_tree` / `build_tree` report only |
| `theta-data` | `THETA_THREADS`, else all cores | none |
| library users of theta-postflop | rayon's global pool: `RAYON_NUM_THREADS` | none |
| `theta-check` / `referee` | rayon global pool | `THETA_MEM_GB` (10), `THETA_COMPRESS=1` (16-bit storage); `scripts/referee_par.sh` sets them per job |

### Memory budgeting

**Machine memory, portable:** `theta_preflop::sysinfo` (2026-12-14): `total_memory()`, `available_memory()`,
`cores()`, `performance_cores()`, no dependencies, one implementation per OS:

| OS | total | available now |
|---|---|---|
| Linux | `/proc/meminfo` `MemTotal`, capped by the tightest cgroup limit on the path to the root | `MemAvailable`, capped by the least cgroup room on that path (`sysinfo::cgroup_memory`, 2026-12-19: v2 each level's `min(memory.max, memory.high)` - (`memory.current` - `inactive_file`), a parent's limit (systemd slice, a container's outer group) included; v1 `limit_in_bytes` lowered to `hierarchical_memory_limit`, - (`usage_in_bytes` - `total_inactive_file`)), so Docker / systemd / Kubernetes limits count and the group's page cache does not count as used |
| macOS | `sysctl hw.memsize` | what the kernel gives without swapping (since 2026-12-18, `sysinfo::mac_available`, below): free (with speculative) + purgeable + the file cache above `vm.vm_page_filecache_min` + the other inactive pages x (1 - 1/compression ratio) while the compressor has room (`host_statistics64`) |
| FreeBSD | `sysctl hw.physmem` | free + inactive + cache pages |
| Windows | `GlobalMemoryStatusEx` `ullTotalPhys` | `ullAvailPhys` |
| others | None | None |

**macOS: what the machine gives without swapping** (2026-12-18, results/arena_storage_2026-12-18; our rule: compressing
other programs' idle pages is normal and fine, growing swap is not). `sysinfo::mac_available`: free (with speculative)
+ purgeable + the file-backed pages above `vm.vm_page_filecache_min` (XNU drops file pages only above that floor,
about a quarter of this Mac's RAM, and it moves) + the other inactive pages x (1 - 1/r), r the compressor's ratio (at
most 2: pages compressed to make room for a growing allocation went at 1.3-1.5): what compressing them frees, as far
as the compressor stays under 40 % of the RAM in core (past that the kernel swaps compressed segments out: swap began
at 43 %). Checked against this 18 GB Mac by growing an incompressible allocation until swap grew (`grow.sn`): at 10:06
(VS Code and Claude Code open, 3.2 GB in swap, compressor at 6 % of the RAM) it says 5.8 GB, where a compact solve
reached 7.5-8.2 GB; at 14:05 (compressor at 44 %) 0.12 GB, where 256 MB more swapped; at 14:15 (compressor at 12 %)
3.6 GB, where the allocation swapped after 1.8 GB while other slots' test suites grew at the same time; at 14:36
(compressor at 9 %) 5.4 GB, where it got 5.1 GB. The figure is a snapshot, not a reservation. The formulas before: free +
purgeable + every file-backed page (7.1 GB at 10:06), and theta-pio's `show_memory` (hiros's
`kern.memorystatus_level`, the "memory free percentage", 70-75 % here, 13.7 GB at 10:06), whose figure
`postflop_solve`'s estimate reported; a version of the morning of 2026-12-18 (free + purgeable + file cache above the
floor: 3.3 GB at 10:06) was too cautious. theta-pio's macOS `show_memory` (and its checks before `build_tree` /
`rebuild_tree` / `add_all_flops`) reads this figure now.

**The default memory limit is the available memory** (`theta_runtime::resources::default_memory_limit`, when neither
`memory_mb` nor `THETA_MEMORY_MB` is set; on every OS since 2026-12-18): half of it before, a second margin on a figure
that is already what can be had without swapping (Linux `MemAvailable`, Windows `ullAvailPhys` are that too; their
formulas are unchanged), which pushed `storage: "auto"` to 16-bit or compact (slower) for trees that fit in f32.
`auto` takes f32 whenever the f32 estimate (within 2 % of the peak) fits the limit. On this Mac at 14:52 (editors and
other slots' work running, 5 GB in swap; `results/arena_storage_2026-12-18/grow/limits_final.txt`) the default limit
was 5.6 GB (3.5 GB before: half of the older formula; 1.9 GB with the morning's version), and `auto` took f32 for the
K72 flop (4.6 GB; 16-bit before, compact with the morning's version), f32 for a one-size GTO Wizard flop (2.6 GB),
compact for the light GTO Wizard flop (f32 11.4 GB, 16-bit 5.9 GB: just over) and f32 for a GTO Wizard turn. While builds and test suites run the figure can fall to a few hundred MB for a
moment (two integrate gates on 2026-12-18 refused 389-432 MB Monte Carlo trees), so the default limit is never below
the RAM / 8 (`resources::MEMORY_FLOOR_DIVISOR`: 2.25 GB here): a solve that small always runs, the machine making
room by compressing idle pages. Tests run with `THETA_MEMORY_MB=4096` (`.cargo/config.toml`), independent of the
machine. Monte Carlo `nash` and multiway use the same default; `theta tune`'s calibration still caps a
calibration spot at half the available memory (its own margin).

Estimates of whether a solve fits should compare with `available_memory()`, not the total. **Checked on every OS**
(2026-12-19, results/mem_xplat_2026-12-19; CI job `mem-xplat`, on demand and on `ci/mem*` branches): on GitHub's
ubuntu-24.04 (x86_64, arm64), macos-15 (arm64), macos-15-intel and windows-2025 runners `available_memory()` reads
within 0.1 % of `free -b`'s available (Linux) and 0.4 % of `FreePhysicalMemory` (Windows); on macOS it is
16-27 % under vm_stat's free + speculative + purgeable + inactive on the arm64 runner and from 2 % under to 5 % over
it on the Intel one (`mac_available` counts compressible pages at most at ratio 2). Peak memory against the estimate: macOS
and Windows 1-14 MB under it on every spot; Linux 17-40 MB over (the process 16 MB larger, mostly the program's own
file-backed pages, and glibc's malloc about 5 MB more per solving thread), so the Linux estimate adds 21 MB + 5 MB
per thread on trees that deal cards (theta-postflop `estimate::os_overhead`; `THETA_MEMORY_OVERHEAD=none` leaves it
out, as the tests do). The cgroup logic is unit-tested with fixture files (v2 leaf and parent limits, `memory.high`,
a namespaced container, v1 hierarchical limits, a hybrid system); the runners themselves have no cgroup memory limit. theta-website (`system.rs`) and theta-postflop's estimate read `sysinfo` since 2026-12-18 (they had their
own copies: `ps` / `vm_stat` / `sysctl` subprocesses on macOS, None on Windows).

- theta-preflop predicts the bytes of a preflop tree before building it (`mc/memory.rs`, `McSolver::tree_sizes`,
  exact to the allocation) and reports HRC's own estimate next to it.
- theta-pio reports nodes and bytes at `build_tree` / `estimate_tree` (Pio's formula, `pio_mem.rs`).
- The process's own use (resident, peak) is read by theta-website and theta-pio: Linux `/proc/self/status`, macOS
  `proc_pid_rusage` / `ps`, Windows `K32GetProcessMemoryInfo`.
- Limits: `memory_mb` / `THETA_MEMORY_MB` (postflop, multiway, Monte Carlo preflop: refused before allocating),
  theta-website's live sessions (`THETA_LIVE_*`), the referee's `THETA_MEM_GB`. The enumerated preflop engine and FGS
  have no estimate and no limit yet. Splitting work into jobs is still by hand (CLAUDE.md: jobs x threads, 16-bit
  storage), now with `THETA_THREADS` / `THETA_MEMORY_MB` per job.

### Speed settings per machine (`theta tune`)

Thread counts per part, batch and lane sizes, the postflop kernel's thread split and the CPU/GPU crossover are
measured on each machine (`theta tune`; the quick profile runs by itself before the first solve) and saved in
`tuning.json`: `~/Library/Application Support/theta/` (macOS), `$XDG_CONFIG_HOME/theta/` or `~/.config/theta/`
(Linux, BSD), `%APPDATA%\theta\` (Windows), or `THETA_TUNING_FILE`. The file records the machine (CPU model,
cores, performance cores, memory, OS, architecture, GPU), theta's version and the CPU's default river walk; another of these measures
again. Thread candidates: on Apple silicon every core, the performance cores and between; on other systems every
core, a half and three quarters (`available_parallelism`, so a container's CPU quota counts). Without a GPU path
(Linux, Windows, a macOS build without `--features gpu`) the device knobs (`postflop.device`, `batch.device`) are not
measured and solves stay on the CPU.
Measured on the M3 Pro: `results/tune_2026-12-14.md`. `THETA_TUNE=off` uses the built-in defaults.

### GPU

A Metal path of the 2-way DCFR loop (theta-postflop, feature `gpu`, off by default; `objc2-metal` is a
macOS-only, optional dependency, so Linux and Windows builds and the default macOS build are unchanged). The `gpu`
feature passes through theta-api, theta-cli and theta-website, so `postflop_solve` can use it (`device`, USAGE.md
section 9):

    cargo build --release -p theta-cli -p theta-server --features gpu      # theta and theta-website with the GPU
    cargo test  --release -p theta-postflop --features gpu --lib gpu      # both kernels and the routing (gpu_kernel)
    cargo test  --release -p theta-api --features gpu --test gpu
    cargo run   --release -p theta-postflop --features gpu --example gpu_bench -- both 100 [plain|icm|exact] [f32|li|compact]
    THETA_CHECK_GPU=1 cargo run --release -p theta-check --features gpu -- river_polar river_srp turn_srp   # the device: "gpu" kernel

- **When it pays** (measured 2026-12-14, `results/finish_2026-12-14.md`, medians of 3, 11 CPU threads): exact
  bunching 8.3x faster on a river and 4.7x on a turn; chip EV and ICM no faster (river 0.15 vs 0.08 ms, turn 3.9 vs
  3.1-3.7 ms, small flop 94 vs 83 ms per iteration). `device: "auto"` uses the crossover measured on the machine
  itself (`theta tune`: CPU vs GPU per tree class `street/size/feature`, saved in the tuning file; USAGE.md §15,
  "Auto-tuning"); a class not measured is the CPU's, and the answer says so (docs/DEVICES.md has the rules, the reasons and which device is faster where).
  `"gpu"` forces it. On a machine whose cores are busy with other work the GPU also wins plain turns
  (7-21 ms on the loaded CPU, below).
- **Design**: the tree is flattened breadth-first into shared-memory buffers (unified memory: no copies, the CPU
  reads the results in place). Per iteration and traverser: regret matching (only the decisions of the player
  updated last), reaches down one dispatch per depth (only that player's; terminals read theirs from the parent),
  terminal values (since 2026-12-20 `term_ps`, GTOpen 1.55.3's idea: one threadgroup of 128 threads per terminal,
  prefix sums of the opponent's reach by strength and per card segment, then each hand reads its sums from positions
  precomputed per board, the subtree kernel's sweep layouts; O(m_o + m_p) per terminal; 1.4-2.3x the kernel before
  it on rivers, 1.9x on turn_srp and a small flop, results/gtopen_port_2026-12-20; the kernel before it, one threadgroup
  of 64 threads with a binary search per hand, is `set_prefix_terminals(false)`), then values and the regret / strategy-sum update
  up one dispatch per depth. f32 throughout (Metal has no f64), so results agree with the CPU to float noise
  (exploitability 0.387 vs 0.403 % pot after 100 turn iterations), not bit for bit; `write_back` puts the state into
  the `Game`, whose readers then check it. Other terminal kernels, kept as options: the CPU's sequential sweep in 8
  threads per terminal (`set_threadgroup_terminals(false)`, ~20 % slower) and a per-hand n^2 loop
  (`set_direct_terminals(true)`, ~3x slower).
- **Commands of about half a second** (`gpu_commands.rs`, 2027-01-01): macOS ends a command that takes too long ("GPU Timeout"), and the
  spot is then solved on the CPU. The first command has one iteration, each later one as many as take half a second by the time of the
  one before, 50 at most; no cut changes a bit of the answer. On an M3 Pro a turn (4.1 ms an iteration) keeps its 50 iterations in a
  command, a small flop (about 100 ms) gets 5. Where one iteration alone takes too long there is nothing to cut: the CPU solves, with the reason in
  the answer. CubeCL's kernel takes the same steps.
- **theta-check** against postflop-solver with theta solved on the GPU: river_polar, river_srp, turn_srp all PASS
  (turn: 120 iterations in 0.9-1.0 s, value diff 0.012 % pot, per-hand EV diff 0.57 / 0.16 % pot;
  `results/engine2_2026-12-14/check_gpu*.txt`).
- **Measured** (M3 Pro, 14-core GPU, theta-check's turn_srp, `results/engine2_2026-12-14.md`): 4.1 ms per iteration
  vs 36-38 ms on one CPU thread and 7-21 ms on 11 threads (idle to loaded by other jobs): **~1.7x the whole CPU when
  idle, 2-5x under load, 9x one core, and the CPU stays free**. River trees are too small: 0.2 ms vs 0.08 ms.
  On the turn about 60 % of the GPU time is the terminal kernel, the rest the per-depth dispatches.
  A small flop (Kh7d2c, one 75 % bet per street, no raises; `gpu_bench flop`): 94-107 ms per iteration on the GPU vs
  908 ms on one thread and 166 ms on 11 loaded threads, exploitability 0.474 vs 0.466 % pot after 60 iterations;
  1.3 GB of GPU buffers.
- **Covered since** (2026-12-14 evening): payoff tables (ICM, bounties: per-terminal win / lose / split values in the
  terminal coefficients), exact bunching (kernel `term_bx`: a dense matrix-vector product per terminal over the
  board's pair weights), theta-api's `postflop_solve` (`device`), and unified memory without staging copies (the
  shared buffers are filled straight from the nodes: a small flop's peak 3.13 -> 2.15 GB).
- **The last-iterate modes** (2026-12-18, `results/gpu_compact_2026-12-18/README.md`): `low_memory` and
  `storage: "compact"` (DCFR+, no strategy sums; the compact river's 8-bit rows decoded and encoded on the GPU, the
  same encoder as the CPU's bit for bit, in a library compiled with fast math off). The f32 and 8-bit regret arenas
  are wrapped in place; each 8-bit row's scale (in its node) is copied back after each chunk. The GPU also follows the
  CPU's rule of skipping what lies below a node neither player reaches (a per-pass stamp from `down`). Exact
  bunching 7.4-7.6x per iteration on a river, 4.7-5.0x on a turn; chip EV and ICM 0.5-0.97x (the CPU is faster), so
  `auto` takes the GPU only for exact bunching, as with f32. The GPU's working rows (about 1 GB for the small flop,
  vs 150 MB for its compact CPU solve) mean the compact storage saves no memory there. Where the time goes (flop:
  terminals 65 %, reach rows 17 %, values 13 %) and what would beat the CPU on chip EV (a subtree-major kernel)
  are in that README.
- **Two kernels; the faster one runs** (subtree kernel merged 2026-12-19, `results/gpu_subtree_2026-12-18/README.md`
  and its `merge/`; routing re-measured 2026-12-20, `results/gpu_speed_2026-12-20/README.md`). `device: "gpu"` runs
  `theta_postflop::gpu_kernel::GpuRun`, which picks:
  - the **breadth-first** kernel (`gpu::GpuSolver`, the design above) wherever it measured faster
    (`gpu_kernel::subtree_slower`): since its prefix-sum showdowns (`term_ps`) turns and river trees of
    `MIN_BREADTH_FIRST_RIVER_NODES` = 64 nodes or more in f32, low_memory and compact storage (smaller river trees run
    on the subtree kernel, faster there), as well as flop trees (the subtree kernel's top tree is walked by one threadgroup) and ranges
    under 64 hands; and for what the subtree kernel does not take yet (exact bunching);
  - the **subtree-major** kernel (`gpu_subtree::SubtreeSolver`): the tree cut into units of about equal work, one
    threadgroup walking each unit depth-first with the terminal sweep fused in, then the nodes above the cut in tiers of walks
    side by side (2026-12-24, `THETA_METAL_TIERS=0`: one threadgroup as before; M3 Pro: flops 1.6-1.8x, turns 1.1-1.2x). f32 storage with sums (DCFR) or without (low_memory, DCFR+), the compact storage's 8-bit rows, the
    16-bit storage (2026-12-21, results/gpu_cubecl_storage_2026-12-21: the CPU's rounding bit for bit per row; on the suit-reduced
    tree since 2026-12-25, results/sixteen_bit_reduced_2026-12-25), chip
    EV, rake, ICM and bounty payoff tables, chance nodes. About 16x less GPU working memory than the breadth-first
    kernel (1.8 vs 29.6 MB on a turn), so it runs where the breadth-first kernel's working rows
    (`gpu_kernel::breadth_first_bytes`, an upper bound of `GpuSolver::bytes`) would not fit half the available memory,
    and `run.gpu_kernel_note` says so. The CPU+GPU split (device both) always uses it.

  The answer's `run.gpu_kernel` is `breadth_first` or `subtree`, with `run.gpu_kernel_note` giving the reason; `marginal` bunching runs on every kernel (2026-12-24), separable bunching and other CFR variants solve on the CPU
  (`run.device_note`), as before. Storage 16bit (2026-12-21) always takes the subtree kernel (the breadth-first one
  refuses it); auto sends it to the GPU only for a class (`chipev-16bit`, `payoffs-16bit`) `theta tune` measured faster;
  16-bit with exact bunching, with node locks or on device both solves on the CPU. `auto` is unchanged on this Mac: `theta tune` measures `device: "gpu"` per class
  (now the routed kernel), and no class here is faster on the GPU but exact
  bunching. A bigger Apple GPU (Max, Ultra) can measure otherwise and `auto` then follows its own measurement.
  **Suit symmetry on the GPU** (2026-12-20, results/gtopen_port_2026-12-20): all three kernels (breadth-first and
  subtree Metal, CubeCL) solve the suit-isomorphic tree as the CPU builds it, a left-out card read through its twin with
  the hands' suits swapped, twin hands kept exactly symmetric (orbit representatives at the traverser's decisions):
  1.04-3.96x faster and a third to two thirds less GPU memory on paired and trips flops and two-tone turns, never
  slower; exact bunching and device both still build the full tree. `gpu_bench` `ISO=1` builds the reduced tree.
  `gpu_bench` with `GPU_SUBTREE=1` runs the subtree kernel (`GPU_SUBTREE_UNITS=N` a fixed unit target), `GPU_PS=0`
  the breadth-first kernel's terminals before `term_ps`, `GPU_BUILDS=N` times N set-ups in a row. Since `term_ps` the
  breadth-first kernel measured faster than the subtree one on river_srp (0.097 vs 0.156 ms) and turn_srp (1.98 vs
  2.97 ms) at ~16x the GPU memory; the routing follows since 2026-12-20 (results/gpu_speed_2026-12-20: turns 1.0-2.1x,
  141-node rivers 1.0-1.28x on the breadth-first kernel; 33-node rivers 0.68-0.97x, so those stay on the subtree kernel). `BOARD=`,
  `MENU=big` and `RANGES=wide` run gpu_bench's trees on other boards, menus and ranges. Keeping the GPU
  set-up between flops (GTOpen 1.55.1) gains nothing measurable on Metal: Metal caches compiled shaders itself, and a
  flop's set-up is the CPU's table building (same README).
- **CPU and GPU on one solve** (`device: "both"`, engine `theta_postflop::gpu_split`, 2026-12-19): each pass the
  subtree kernel's units are split between the GPU and the CPU (each walks its units over the same shared rows), then
  the CPU walks the top tree. The GPU's share of the work is given (theta tune) or calibrated (iterations 2-8 bisect it to where both sides finish together). Fixed shares give the same bits every run. `gpu_bench` with `GPU_SPLIT=0.4` (or
  `auto`) runs it. Measured on the M3 Pro (results/gpu_both_2026-12-19): low_memory 1.10-1.26x over the CPU (turn,
  small flop), compact 1.13-1.34x, f32 a tie (0.93-1.06x); `auto` takes it only where theta tune measures it faster.

- **Both: the CPU and the GPU together** (2026-12-19, `results/device_both_2026-12-19/README.md`). `device: "both"` on
  `postflop_solve` (one solve split between them: the split engine, pending) and on `postflop_report` (a GPU worker
  solving whole flops beside the CPU worker, against a player model too since 2026-12-24; on Metal and on CubeCL;
  USAGE.md §9). `theta tune` measures cpu, gpu and both per class and
  writes both only where it measured fastest (tuning file format 2; a format-1 file is measured again); the batch
  device (`batch.device`) is measured on a 4-flop report. Without a GPU path, or off macOS until the cross-platform
  kernel exists and was measured, `postflop_solve`'s both falls back to the CPU with the reason, and auto stays on the CPU.

### 3-player solves on the GPU (Metal, 2026-12-21)

`postflop_solve_multiway` with `"device": "gpu"` runs 3-player spots, chip EV and (2026-12-24, not yet run on a Mac:
`results/3way_icm_gpu_2026-12-24`) every tournament payoff, on a native Metal kernel of its own
(`gpu_multiway`, feature `gpu`, macOS). Regrets, strategy sums, strategies, reach and value rows are GPU buffers in f32,
separate from the game's storage: a 16-bit game needs six to seven times its state in GPU memory (a label tree: 445 MB, 3.0 GB), and a spot over half the
GPU's recommended working set solves on the CPU with the reason. The library is compiled with fast math off, which the
double-float sums need, so it never ran through wgpu (not offered on a Mac). Off the Mac the CubeCL version runs
the same spots ("3-player solves" under "GPU kernels off the Mac: CubeCL" below). `results/gpu_3way_2026-12-21/README.md`.

### GPU runtime for Linux and Windows (CUDA, HIP): removed 2026-12-22

theta-postflop's `gpu_rt` module (feature `gpu-rt`, 2026-12-16, after GTOpen PR #220's idea: CUDA driver API + NVRTC
and HIP + hipRTC loaded at run time) was removed on 2026-12-22 (the owner's call): it never ran on real hardware, no
solver path used it, and CubeCL's CUDA runtime is Theta's CUDA path ("GPU kernels off the Mac: CubeCL" below).
- **Covered since** (2026-12-15, stream W31): the GPU's regret and strategy-sum buffers are the `Game`'s own arenas
  (theta's flat storage, `theta_postflop::arena`), wrapped without a copy: a small flop's peak 2.05 -> 1.03 GB, same
  speed, the same bits as the copied path (`results/layout_2026-12-15`).
- **Not yet**: big flops (the GPU still keeps the current strategy, 4 bytes per entry, plus reaches and a value row
  per node), 16-bit storage, separable bunching, and the 3-player mode (`multiway`, was theta-multiway). (2026-12-16: wgpu was
  first left out as a large dependency for machines whose CPUs have more cores; 2026-12-19 it carries the subtree
  kernel behind its own off-by-default feature, because it is the one backend testable on GPU-less CI.)
- **Vulkan (Linux, Windows)**: the subtree kernel in CubeCL through its wgpu runtime, next section.

### GPU kernels off the Mac: CubeCL (decided 2026-12-20)

**Native Metal stays on the Mac; CubeCL is the GPU kernel everywhere else** (NVIDIA through CUDA or Vulkan, AMD,
Intel), replacing the hand-written WGSL kernel (retired 2026-12-22, below). theta-postflop's `gpu_cubecl` (feature `gpu-cubecl`) is the
subtree walk written once in Rust (`#[cube]`) over the same host plan (`subtree_plan`), run by CubeCL's CUDA runtime
(`gpu-cubecl-cuda`: LLVM NVPTX, the PTX loaded by the driver), its wgpu runtime (SPIR-V on Vulkan; Linux and Windows) or its native
Metal runtime (macOS, the Mac's comparison path). The evaluation that led here (answers bit for bit,
CUDA 0.5-1.0x the WGSL kernel's time on an RTX 4090, Metal 1.02-1.45x the native kernel):
results/gpu_cubecl_2026-12-20/README.md.

    cargo build --release -p theta-cli -p theta-server --features gpu-cubecl        # Linux / Windows: Vulkan
    cargo build --release -p theta-cli -p theta-server --features gpu-cubecl-cuda   # NVIDIA: CUDA first (bundled LLVM: +minutes, ~90 MB binary)
    cargo test  --release -p theta-postflop --features gpu-cubecl --lib -- gpu_cubecl gpu_kernel   # against the CPU, the router
    cargo build --release -p theta-cli --features gpu,gpu-cubecl                    # a Mac with both: THETA_GPU_KERNEL=cubecl

**No WGSL on a Mac** (decided 2026-12-24, results/mac_no_wgsl_2026-12-24). macOS has two GPU routes: Theta's native Metal kernels
(`gpu`, the default) and CubeCL on its own Metal runtime (`gpu-cubecl` with `THETA_GPU_KERNEL=cubecl`). CubeCL's WGSL route
(wgpu) missed three of the CPU's bars on the turn Ks7d2c5h there, where CubeCL's Metal runtime passes them. wgpu is not
in a Mac build at all: the runtime is chosen by the system in theta-postflop's `Cargo.toml` (`cubecl-metal` does not use
wgpu), and `scripts/check-mac-gpu.sh` (CI's lint job) keeps it out. `THETA_CUBECL_RUNTIME=wgpu` and `THETA_GPU_KERNEL=wgpu` on a Mac are refused
with that reason on every path (2-way and 3-way postflop, reports, preflop), whichever kernel would have run: `gpu_only` is an
error, `gpu` and `auto` solve on the CPU and say why. A Mac's tuning file from a build with CubeCL is measured again
(the fingerprint's features now say `gpu-cubecl-metal`). `gpu-cubecl-metal` as a cargo feature is the same as
`gpu-cubecl`; `gpu-cubecl-msl` (wgpu's MSL on Metal) is gone.

**No WGSL on Vulkan** (decided 2026-12-24, results/no_wgsl_2026-12-24). CubeCL compiles Theta's kernels to SPIR-V for Vulkan. It
would fall back to WGSL without a word on a driver that lacks what SPIR-V needs (the Vulkan memory model with device
scope, buffer device addresses; Vulkan 1.2 or later has both), so Theta asks CubeCL for the device itself (`gpu_cubecl::wgpu_client_minimal`) and
refuses such a driver with the reason: the solve runs on the CPU, or `gpu_only` is an error. OpenGL adapters are refused, and SwiftShader (Chromium's
Vulkan driver in software), which runs the SPIR-V kernels and gives wrong values. 3-way solves on Vulkan run on
the GPU where the driver passes the double-float probe (`gpu_df_cube::df_refusal`), as on every runtime, and on the CPU with the reason elsewhere: NVIDIA's
(RTX 4090, L4) and Mesa's lavapipe do not pass it, AMD's and Intel's were not tried. Their plans have a bounds check (below).

**No DirectX 12** (decided 2026-12-25, results/drop_dx12_2026-12-25). Off the Mac the GPU means CUDA or Vulkan 1.2 or later. Theta takes the
best Vulkan adapter (discrete, integrated, virtual, then software). A card without a usable Vulkan driver is passed over: beside an integrated GPU that has one,
the integrated GPU is the GPU, and `run.gpu_kernel_note` (and stderr) names the card; Theta knows such cards from DirectX 12's list on Windows and from the PCI
bus on Linux (NVIDIA, AMD, Intel). `auto` uses it only where `theta tune` measured it
faster than the CPU. Where nothing is left, the CPU solves and the reason names the card and says to update the graphics driver; `gpu_only` is an error with
the same words. A software adapter never stands in for a card unless
`THETA_GPU_ADAPTER` or `THETA_GPU_FALLBACK=1` asks for it; on a machine without any card, `gpu` still runs on it. **Not known:** a card on another bus (some ARM
boards) is not seen, so nothing is said of it; a container sees its host's cards, also one it was not given; and why Vulkan does not list a card (no
driver, one that does not start, no right to open the device) is not told apart. A card that fails for another reason (lost, no memory) is not replaced by another.
On Linux the reason ends in the package to install where the driver is missing, and is told as it is otherwise.
`WGPU_BACKEND` without Vulkan in it (`dx12`) is refused by name; a tuning file measured on DirectX 12 is measured again.

**Routing** (`gpu_kernel`, 2026-12-20; branch theta-cubecl-router). `device: "gpu"` / `"both"` / `"auto"` (when auto
picks the GPU) run the kernel family `THETA_GPU_KERNEL` names, else the platform's default:

| `THETA_GPU_KERNEL` | Kernel | Default where | `run.gpu_kernel` |
|---|---|---|---|
| `metal` | native Metal: subtree-major, breadth-first fallback (`gpu`) | macOS with feature `gpu` | `subtree`, `breadth_first` |
| `cubecl` | CubeCL (`gpu-cubecl`) | everywhere else | `cubecl` |
| `wgsl` | retired 2026-12-22: an error naming `cubecl` (the WGSL kernel and `gpu-wgpu` are gone) | never | — |

- **CubeCL's runtime**: `THETA_CUBECL_RUNTIME` (`cuda`, `wgpu`; on macOS `metal`), else on macOS `metal`, the only one
  there, elsewhere `cuda` (when built and the driver starts: `cuInit` fails on some containers, results README) then
  `wgpu` (SPIR-V on a Vulkan device CubeCL requests). A runtime that did not start is named in `run.gpu_kernel_note` and on stderr
  ("CubeCL cuda: no device (...); using NVIDIA GeForce RTX 4090 (CubeCL wgpu) instead"), never silent. `THETA_GPU_ADAPTER` picks the wgpu adapter
  (the rule in the WGSL section below). One device per process; its compiled kernels are reused by every later solve of the same
  shape (the JIT: 0.3-0.6 s on the Mac, 0.8-4.8 s with CUDA, on the first solve of a shape).
- **Never a silent CPU solve**: a `THETA_GPU_KERNEL` value this build lacks or does not know is the reason in
  `run.device_note` / `run.device_warning` and on stderr; what CubeCL refuses (below) solves on the CPU with its reason.
- **`theta tune` and observed.json learn it like the other kernels**: the GPU identity in the tuning fingerprint is
  "CubeCL cuda: NVIDIA GeForce RTX 4090" (kernel, runtime, device), and the features list has `gpu-cubecl`, so a
  measurement of another kernel or runtime is redone; auto picks CubeCL only for a class it measured faster.
- **Supported**: chip EV with rake, ICM and bounty payoff tables, DCFR (f32 with sums) and low_memory (DCFR+ last
  iterate), chance nodes, rivers, turns and flops, suit-isomorphic trees kept reduced (2026-12-22, as the CPU builds
  them), node locks (2026-12-21, below); since 2026-12-21 (results/gpu_cubecl_storage_2026-12-21) the compact
  storage (bit-identical to the native Metal kernel), exact bunching (a direct loop over the opponent's hands per
  board matrix) and the 16-bit storage (regret and sum of an entry in one u32 word). **Refused with the reason** (CPU
  solve): separable bunching, 16-bit with exact bunching or with locks (`marginal` runs in every storage, 2026-12-24); `device: "both"` is Metal-only (the CPU+GPU split needs shared memory).
- **Node locks** (2026-12-21, Metal breadth-first and subtree, CubeCL): the host plan
  carries each locked decision's entry (`subtree_plan::lock_entry`: a flag per hand, learns / frozen / plays the
  locked row, then the locked rows), read where the strategy is formed and where the traverser's rows are updated,
  as the CPU's `street::play`, `street::learn`: a locked hand plays its row and keeps its regrets and sums, a
  frozen hand (theta-pio's `combo_lock_node`) plays its regret match and does not learn, a locked node updates
  nothing. The lock path is compiled in only for a tree that has a lock (Metal `LOCKS`, CubeCL `Shape::locks`), so
  unlocked solves run the same kernels as before. A lock set mid-solve restarts the averages before the GPU takes
  the sums (`Game::settle`), as the CPU's `iterate`. Per-action incentives (theta-pio's `set_incentives_node`) are
  refused with the reason (every GPU kernel ignored them silently before 2026-12-21). Differential tests:
  `theta-postflop` `gpu_lock_tests` (every kernel against the CPU's locked solve; locked and frozen rows unchanged
  bit for bit).
- **How the tree is cut** (2026-12-24, `subtree_plan::tiers`, results/gpu_speed_2026-12-24): many small units (one river
  board each, so its showdown layout stays in registers), then the nodes above them in tiers of walks that run side by
  side, one launch a tier, up to the root. The sizes are the pair with the least estimated time for the device's
  multiprocessors (`num_streaming_multiprocessors`, 64 where the runtime does not say). Before, the cut stopped at 256 units
  and one workgroup walked everything above them. `THETA_GPU_TIERS=T,F` forces the sizes (most terminals of a unit, most
  cost of an upper walk), `THETA_GPU_SUBTREE_UNITS=N` the old cut. The cut never changes the bits.
- **Two forms of the walk** (2026-12-24): from 5 terminals per multiprocessor (640 on an RTX 4090: every real turn and
  flop) `gpu_cubecl::flat`, a loop with two hands a thread; below that `visit`, inlined once per level, a hand a thread. The
  two give the same bits at the same workgroup size; two hands a thread groups the prefix sums differently, so the last
  bits of the terminal sums can differ. `THETA_CUBECL_FLAT=0|1` and `THETA_CUBECL_TG=THREADS` force them (A/B).
  What they compute is written once: regret matching, locks, terminals and the update (`flat::close`: discounts, averaging,
  the last iterate, the packed rows) are functions both walks call. Each has its own order of the walk and its own sums over
  cards; the test `cut_and_flat_keep_the_bits` compares them (storages, locks, rake, payouts, bunching, reduced trees).
- **Kernels are shared between boards** (2026-12-24): a row of hands is as long as the workgroup is wide, so the same tree on
  another board, with a few more or fewer hands, does not compile again.
- **Shared memory**: none. CubeCL has no API to import host memory, so the rows are copied to the device and back at
  `sync_strategy_sums` / `finish`, in chunks of at most 32 MB (2026-12-22; since 2026-12-24 copied on every core, a new game's zeros written by the device; Theta's sharing rule is reachable only
  through native Metal).
- **Rounding on CUDA** (2026-12-24, results/cuda_bunching_2026-12-24): CubeCL's CUDA compiler fuses multiply-adds, the CPU and
  software Vulkan do not. One iteration agrees to about 1e-6 of the largest regret, but where two actions are worth exactly the same
  the last bit picks the path, so early iterates can differ visibly; converged answers do not. Compare kernels from one state (the
  test helper `steps_agree`) or after convergence, not mid-solve.
- **Tested**: the Mac (M3 Pro) through CubeCL's Metal runtime, every CPU bar and the router; CI's
  `gpu cubecl` jobs on Mesa lavapipe (Vulkan) on Linux and, since 2026-12-25, on Windows (`windows-lavapipe`, the same Mesa version;
  results/vulkan_windows_2026-12-25), plus a `postflop_solve` with
  `device: "gpu"` that must report `run.gpu_kernel: "cubecl"` and agree with the CPU. Real NVIDIA / AMD / Intel runs
  come in a separate Runpod session (CUDA and Vulkan; what they must answer is in the results README).
- **Setup** (`scripts/setup.sh`, `setup.ps1`) builds `gpu-cubecl` (alone since the WGSL kernel's retirement,
  2026-12-22), since CI's `gpu cubecl` job passed (2026-12-20). `gpu-cubecl-cuda` with an
  NVIDIA driver comes after the NVIDIA session (its bundled-LLVM build is untested on user machines).

**3-player solves** (`gpu_multiway_cubecl`, 2026-12-21, results/gpu_3way_cubecl_2026-12-21; design:
[gpu_multiway](design/gpu_multiway_2026-12-21.md)). The Metal kernel's host plan, solve loop, checks and router
(`gpu_multiway_plan`, `gpu_multiway_check`, `gpu_multiway_route`) with the kernels written in `#[cube]`:
- **CUDA is the only runtime off the Mac that has solved with it.** The terminal sums are double-float (two f32,
  `gpu_df_cube`), which breaks where a compiler reorders or fuses f32 arithmetic. Before a solve the device computes a
  sum and products that f32 cannot hold (`df_refusal`, cases in `gpu_df_check`); one that gets them wrong is refused
  and the CPU solves, with the reason in the returned note. wgpu fails on NVIDIA's Vulkan driver (RTX 3090); it
  failed on Metal too and is not offered there. AMD and Intel cards: untested; decided by the probe at run time.
- **Products**: CUDA fuses `*` with a later `-`, so a double-float product must form its rounded part with
  `fma(a, b, 0)`, never `a * b`.
- **`auto`** takes CUDA from 10,000 decisions (`auto_min_decisions`): a river ran slower than on the CPU, a turn of
  10,410 decisions 3.6x faster (RTX 3090 against 6 threads of a Ryzen 7 5800X). Rivers have become faster since (next
  item); the minimum was not changed.
  Chip EV only: ICM, bounties and FGS stay on
  the CPU under `auto` whatever was measured (`results/3way_icm_gpu_2026-12-24`), until the owner changes it.
- **Terminals of a pass at once** (2026-12-24, `Plan3::fused`, results/gpu_speed_2026-12-24): where every terminal's value
  row fits in 128 MB (rivers, small turns) they are launched together before the walk up instead of depth by depth, and a
  launch of fewer terminals than the card has multiprocessors runs 512 units a cube. The bits are the same.
  `THETA_GPU3_FUSE=0` turns it off. On native Metal too (M3 Pro: a river 3.6x, a turn 1.13x; the turn's buffers grow from 209 to
  396 MB, so a tree that would pass half the GPU's working set runs depth by depth instead). The solve loop also waits for the device only
  at a check, not after every iteration (Metal: still every iteration, a command buffer each).
- **The plan is checked on every runtime** (2026-12-24, `gpu_multiway_plan::bounds` and `gpu_multiway_cubecl::bounds`; CubeCL checks nothing on CUDA; native Metal runs the first
  with its own tables, not yet run on a Mac): every index the 3-way
  kernels compute (rows, lists, children, payoffs, card segments, rank table, terminal tables, suit twins, the pairs of opponents' hands) is proven in range on the
  host before the first launch; a plan that fails is refused with the reason and the CPU solves.
- **ICM, bounties, FGS** (2026-12-24): one more kernel, `pairs` (`gpu_multiway_cubecl/pairs.rs`), after the terminals' own;
  a chip-EV solve never launches it.
- **Untested on CUDA** (2026-12-21): the router's current CubeCL arms, and spots where the second opponent has the
  larger range.
- **Tables that differ from Metal's on purpose**: a rank table per river context (where each strength starts and ends
  in each card's hands) replaces a binary search per hand and card, and the walk over every hand is cut in 32 chunks.
- **Env**: `THETA_GPU3_DF=0` sums in compensated f32 (a comparison, not a mode to use). On a Mac the tests run on
  CubeCL's native Metal runtime.

**Bounds checks, per backend** (the decision; implemented on branch theta-cubecl-unchecked after the WGSL kernel's
plan checker `shader_bounds` merges, which the CubeCL kernel shares: same plan, same table layout):

| Runtime | CubeCL's checked launch costs | Default | Why |
|---|---|---|---|
| CUDA | nothing: **the checked launch checks nothing** (measured 2026-12-24 on an NVIDIA L4: a write past a buffer lands in the next one; the 6-8 % seen between two pods was not a check) | as Vulkan below, 2-way and 3-way (`gpu_multiway_cubecl::bounds`) | CubeCL's CUDA compiler has no such pass |
| CubeCL's native Metal (MSL) | nothing measurable (M3 Pro, every spot) | checked, and the plan proved as above | whether it really checks is **not measured** (`which_checked_launches_check` on a Mac) |
| wgpu on Vulkan (SPIR-V) | nothing: **the checked launch checks nothing** (measured 2026-12-24: a write past a buffer lands in the next one, which WGSL kept out) | every plan must pass `bounds::check` before its first launch, else the solve is refused with the reason | the kernel has no other protection: buffers are raw device addresses |

Since 2026-12-24 a plan that fails `bounds::check` is refused on every CubeCL runtime, whatever the runtime's own checks do
(`tests::which_checked_launches_check`, run by name, says which runtimes check). The check also refuses a buffer whose indices pass 2^32
(the kernel multiplies in 32 bits; an 8-bit row's index is in bytes, so compact storage's river rows may take 4 GB at most). Every kernel has a proof: 2-way
(`subtree_plan::bounds`), 3-way (`gpu_multiway_plan::bounds`, with `gpu_multiway_cubecl::bounds` for CubeCL's own tables) and the preflop ones
(results/preflop_kernel_bounds_2026-12-24). A new kernel needs one before it runs on CUDA or Vulkan.

The unchecked launch is `unsafe` (`CubeclSolver::iterate`, listed in safety/unsafe_sites.toml). Its SAFETY argument is
the host-side plan's bounds: the plan must pass `shader_bounds` (every index the kernel computes from the tables is in
range: node rows inside `entries`, layouts inside their tables, value slots inside `vrow`, card places inside the
sweep rows) before any launch, checked or not; a plan that fails is refused. The checked path stays
in the tests: each CubeCL suite runs checked and unchecked and compares the bits (`THETA_CUBECL_CHECKED=1` forces
checked anywhere, `THETA_CUBECL_UNCHECKED=1` unchecked anywhere, for A/Bs).
The native Metal subtree kernel (gpu_subtree) has no checked launch: it runs the same check (`subtree_plan::bounds`,
Metal's buffer layout) on every plan before it makes a buffer and refuses a plan that fails. Reduced (suit-isomorphic)
trees are checked too since 2026-12-22 (their orbit, permutation and mirror tables; before, such plans launched
unchecked); tests `gpu_subtree::tests::reduced_plans_with_bad_mirror_tables_are_refused_before_launch` and
`checked_reduced_runs_give_the_same_bits`.

**The preflop kernels** (Monte Carlo and FGS, 2026-12-24; [results](../results/preflop_kernel_bounds_2026-12-24/README.md)). CubeCL's "checked" launch turned
out to check nothing on CUDA and on SPIR-V, so every launch of either kernel, on every runtime and on native Metal, first needs a proof
on the host that no index leaves its buffer: `mc_gpu::bounds` and `fgs::gpu::bounds`, on the tables that are uploaded, the numbers of the launch and the
buffers as they were made. A plan or batch that fails is not launched; the CPU solves and the answer says why (`gpu_only`: an error). Behind it, 64 guard words
after each buffer a kernel writes are compared after the launch. Cost: under 0.2 ms per batch.

**Feature parity: what the WGSL kernel lacked and native Metal has, in order** (estimates are working days of one
agent; each item lands as its own small branch with the CPU bars, the differential tests and a Mac A/B):

| # | Item | What it takes | Estimate | Depends on |
|---|---|---|---|---|
| 1 | Node and layout caching (the native kernel's last speed gap) | node records and terminal coefficients in workgroup memory for a unit that fits (NCAP), the fold layout and the unit's showdown layout in registers, the top walk's unit rows prefetched | 1 | **done, opt-in** (`THETA_CUBECL_CACHE=1`, branch theta-cubecl-cache): bit-identical to native Metal with the plane sweep; on an RTX 4090 it is 1 to 17 % slower on every spot but the smallest river (results/gpu_speed_2026-12-24), so it stays opt-in; refused on WARP (wrong turn values there only; D3D12 hardware unverified) |
| 2 | Bounds checks per backend | the table above; `shader_bounds` moved to `subtree_plan` | 0.5 | theta-wgpu-unchecked merged |
| 3 | Suit-isomorphic trees | the kernel side of theta-gpu-iso (its `subtree_plan` changes and the WGSL kernel's iso reads, ported to `#[cube]`) | 0.5-1 | theta-gpu-iso merged |
| 4 | Compact storage (8-bit rows) | `rows8` plans: the 8-bit decode in regret matching, the per-row scale, the left-out hands (`lt8`), the DCFR+ encoder with its seed and per-hand guard (`encode8`), byte writes through u32 words | 1.5-2 | **done** 2026-12-21 (branch theta-gpu-cubecl-storage): bit-identical to native Metal on every lever |
| 5 | Flop trees | the plan already cuts flops; tests and a Mac A/B on gpu_bench's small flop (on Metal the subtree kernel's serial top walk lost to breadth-first, 0.63-0.67x: a parallel top walk or a CPU top walk) | 1-2 | 1 |
| 6 | Exact bunching | on CubeCL as a direct loop per terminal over the opponent's hands and the board's weight matrix (`subtree_plan::bunching_tables`); the native Metal subtree kernel still refuses it (Metal runs it breadth-first) | 2-3 | **done on CubeCL** 2026-12-21 |
| 7 | Batch mode (the batch report's GPU worker) | its gates (`report_with_a_gpu_worker`) opened to the portable family; `report_model_device` (reports against a player model) already runs on it | 0.5 | — |
| 8 | Both (CPU+GPU split) | a split with copies: per pass the GPU's unit rows to the host and back, or the CPU's units' rows to the device; worth it only where PCIe is fast enough (measure) | 2-3 | NVIDIA measurements |
| 9 | Trees larger than the card's memory: host-paged turn groups (GTOpen PR #255, below) | discrete NVIDIA / AMD cards only; see the next paragraph | 5-8 | 3-6, NVIDIA run |
| 10 | Remove the WGSL kernel | everything it did on native Metal and CubeCL, tested against the CPU | 0.5 | **done** 2026-12-22 (the owner's decision: Metal and CubeCL only; branch theta-wgpu-retire) |

**Item 9: big flops on discrete cards** (approved 2026-12-20; plan only, nothing implemented). Source:
GTOpen PR #255 (github.com/MatthewPDingle/GTOpen/pull/255, open, Apache-2.0, head 2c59dc8: `crates/solver/src/gpu/paging.rs`,
`crates/solver/src/compact.rs`), "Host-paged turn groups and a compact host store". Its design:
- the turn groups whose regret and strategy arenas do not fit on the device stay in page-locked host memory; the device
  keeps the resident part (the root and the groups that fit) plus two windows the size of the largest paged group;
- a double-buffered pipeline on an upload and a download stream fills one window while the compute stream sweeps the
  other: a traverser-p sweep uploads both players' regrets and S_p and downloads R_p and S_p; an evaluation sweep
  uploads both strategy sums. The kernels read the same values from other addresses, so the answers are bit for bit
  those of the resident layout; the copies are forked and joined inside each sweep, so CUDA graphs still capture it;
- the layout is chosen before anything is allocated, paging as few bytes as possible, with a page-locked host budget
  (default 80 % of available RAM) that refuses with the exact numbers;
- a compact host store keeps only the strategy blocks a suit-isomorphic traversal reaches (1/1.7 of the arenas on
  two-tone flops, 1/3.7 on monotone, all on rainbow) plus a per-node view (representative block, hand permutation).

How it maps onto Theta (re-implemented in Theta's own layout, credited in the file headers and `NOTICE` only if code is
copied, per the outside-code rule):
- **Units are already the paging grain.** `subtree_plan`'s cut gives units (turn or river subtrees) with contiguous row
  ranges; paging a set of units is the same idea as paging turn groups, with the top walk resident.
- **Theta's 8-bit compact storage** (`storage: "compact"`, parity item 4) shrinks what is paged 2-4x: the host keeps the
  8-bit rows and scales, the windows hold them as the kernel reads them, so PCIe bytes per iteration drop by the same
  factor. f32 paging comes first (simpler, the bit-for-bit test against the resident layout), 8-bit after item 4.
- **Suit isomorphism** (item 3) plays the compact host store's part: Theta's isomorphic trees already store only the
  representatives, so the host side needs no second store; the plan pages the representatives' rows.
- **Refuse before start still holds.** `estimate::gpu_working_bytes` and `choose_device` gain the paged layout: device
  bytes = resident units + two windows, pinned host bytes = the paged units' rows, each against its budget (the device's
  memory, the memory limit `limit_mb` for the host), and the PCIe bytes per iteration for the note. A layout over
  either budget is refused with both numbers before the tree is built for the GPU, as today; `auto` picks a paged GPU run
  only where `theta tune` measured it faster than the CPU (paging adds PCIe time per iteration).
- **CubeCL's gap**: it exposes streams but no page-locked host allocation or async copy API of its own; on CUDA this
  needs cudarc's pinned buffers and copy streams beside CubeCL's client (or an upstream addition), the main risk in the
  estimate. Vulkan / AMD: host-visible memory through wgpu's mapped buffers, slower; measured before it is offered.
- **Irrelevant on Apple silicon**: unified memory has no device copy to page; native Metal already wraps the game's own
  arenas, and a tree that does not fit RAM does not fit either way.
- Target: big flop trees on a 24 GB RTX 4090 (and 8-16 GB cards), measured in a Runpod session against the resident
  layout (same bits) and the CPU (time to the target).

### CubeCL evaluation (2026-12-20)

`examples/cubecl_bench.rs` times the CubeCL kernel against the hand-written kernels. Verdict at the time: keep the
hand-written Metal and WGSL kernels; CubeCL's Metal kernel gives the native kernel's exact bits but is 1.02-1.45x
slower; CubeCL-CUDA is the fastest NVIDIA path measured (0.5-1.0x the WGSL kernel's time). The decision above
keeps the Mac on native Metal and moves the rest to CubeCL. Details: results/gpu_cubecl_2026-12-20/README.md.

### The hand-written WGSL kernel (wgpu: Linux, Windows; 2026-12-19, retired 2026-12-22)

**Retired 2026-12-22** (the owner's decision: Theta supports native Metal on the Mac and CubeCL everywhere else): the
hand-written WGSL kernel (`gpu_wgpu`, feature `gpu-wgpu`, `THETA_GPU_KERNEL=wgsl`, `THETA_WGPU_CHECKED`,
`THETA_WGPU_MATH`, `examples/wgpu_bench.rs`, `wgpu_vs_metal.rs`, and Theta's wgpu-hal 31 copy for IEEE math) was removed
once CubeCL did everything it did, each item tested against the CPU on native Metal and on CubeCL
(handoff matrix; `gpu_check`'s ICM, bounty, tiny-range, flop and reduced-tree classes, CubeCL's chunked copies and
adapter rule). `THETA_GPU_KERNEL=wgsl` is now an error naming `cubecl`. CubeCL's wgpu runtime keeps the same
backends, the same software adapters in CI and the same environment:

| OS | Backend (preferred first) | Hardware | Tested | Measured (speed) |
|---|---|---|---|---|
| Linux | Vulkan | NVIDIA (proprietary driver), AMD and Intel (Mesa RADV / ANV) | CI: Mesa lavapipe (Vulkan on the CPU), every merge | no |
| Windows | Vulkan | NVIDIA, AMD, Intel drivers (all ship Vulkan) | CI: Mesa lavapipe (Vulkan on the CPU) | no |
| macOS | Metal (the native kernel, feature `gpu`, is the Mac's path; CubeCL's native Metal runtime, `gpu-cubecl`, is the comparison path; no wgpu since 2026-12-24) | Apple GPUs | this Mac (M3 Pro): the same tests | no (not the Mac's path) |

- Environment: `THETA_GPU_ADAPTER` (part of an adapter's name: `nvidia`, `radeon`, `intel`, `llvmpipe`),
  `THETA_GPU_FALLBACK=1` (a software adapter), `WGPU_BACKEND` (`vulkan` or unset). Without them Theta (`theta_runtime::cubecl_device::first_usable`) takes a
  discrete GPU, then integrated, then virtual, on Vulkan. None of these apply on a Mac.
- Memory: what a solve took of the device goes back when its buffers are gone, but for at most 256 MB (less on a card under 8 GB) that stays for the
  next solve; a set-up that finds no memory asks for the rest and tries once more (`theta_runtime::cubecl_memory`, results/gpu_memory_2026-12-26).
- Copies: regrets and strategy sums go to the device and back in chunks of at most 32 MB straight between the rows
  and CubeCL's staging memory (`gpu_cubecl::CHUNK`), no whole-tree host copy.

#### Rented-GPU sessions (Runpod; scripts/gpu-cloud, 2026-12-19)

`scripts/gpu-cloud/bench_gpu.sh` runs the measurement inside a GPU container with no key or SSH: clones the public
mirror at a commit, builds `--release --features gpu-cubecl`, runs the CubeCL kernel's tests and the CPU vs CubeCL timings
(`cubecl_bench` example: `cargo run --release -p theta-postflop --features gpu-cubecl --example cubecl_bench -- SPOT
[iterations] [plain|icm] [f32|li] [cpu|cc_min]`; it measured the WGSL kernel until 2026-12-22), and prints `results/gpu_cloud_<date>_<gpu>/` as a base64 tarball between
markers in its log. `scripts/gpu-cloud/runpod.sh` (on the Mac) shows prices and balance, launches only with `--yes`
under the owner's **$30 budget** (worst-case cost and the account's spending, deposited minus balance, shown first;
refused past $30; the per-run ledger is `results/gpu_cloud/ledger.tsv`), and stops every pod three ways: the
container's `timeout` with terminate-on-exit, Runpod's `stopAt`, and a local watchdog; `run` always terminates and records the cost. Commands, the console settings and how results come back:
scripts/gpu-cloud/README.md. Postflop spots, no ante; the dead money is in the pot. Runpod containers get only the
compute part of the NVIDIA driver (phase 0: wgpu found no adapter, results/gpu_cloud_2026-12-19_nvidia_l4_phase0), so
`nvidia_vulkan.sh` adds the host driver version's graphics libraries from NVIDIA's installer (extracted, no kernel
module) and checks `vulkaninfo` before anything is built; `theta tune` and the device notes now say whether a build
lacks the GPU feature or the machine lacks an adapter.

## Speed regressions in CI (2026-12-20)

Decided 2026-12-20: Windows speed matters too, because Theta has Windows users. GitHub's minutes are free
for the public repository, so every push to main times a few solves on four runner types and flags a clear slowdown
the day it lands. Files: `.github/workflows/perf.yml` (called by ci.yml), `scripts/perf-ci.sh` (the measurement),
`scripts/perf_calib.rs` (the calibration workload), `scripts/perf_ci.py` (comparison and rebaseline),
`results/perf_ci/baseline.json` (the baseline) and `results/perf_ci/README.md` (the noise measured when it was set up).

**What runs where.** One job each on `ubuntu-24.04` (linux-x86_64), `ubuntu-24.04-arm` (linux-aarch64),
`windows-2025` (windows-msvc, timed through Git Bash) and `macos-15` (macos-arm64); Intel macOS is left out (few
runners, long queues). When: pushes to main and `workflow_dispatch` of ci.yml or perf.yml; a push to `perf/**`
runs perf.yml alone (`scripts/ci-branch.sh REF --prefix perf`). Not on merge trains (`ci/**`) or pull requests.
Each job builds the benchmark programs (release, thin LTO as in ci.yml's release jobs; rust-cache per runner type),
then `scripts/perf-ci.sh` runs one untimed warm-up round and seven timed rounds (nine when rebaselining) of ten
`scripts/bench.sh` cases: `turn`, `river2k`, `save`, `treebuild`, `play_turn`, `fgs_ft9_1`, `fgs_ft6_2`, `mtt1000`,
`nash6`, `mc6_det` (postflop DCFR on every core and on one thread, a `.theta` save + load, a tree build, Play's turn
re-solve, FGS at two depths, the MTT DE-ICM tree, enumerated 6-max Nash, one-thread Monte Carlo; settings and ante
structure as in `scripts/bench.sh list`: postflop no ante, preflop BB ante 1bb first, from the stack). Never `k72r`
(6-8 minutes on a runner) or `report`.

**Normalising.** `scripts/perf_calib.rs` (standard library only, compiled with plain `rustc -O` in a second) is a
fixed mix of a dependent integer and floating-point chain, a regret-matching-like vector pass over 4 MB and a stream
over 64 MB, timed best-of-3 on one thread (SINGLE) and as one copy per logical CPU at once (MULTI), before the first
round and after every round. A case's normalised time is the median over rounds of its wall time divided by the
calibration around that round (SINGLE for the one-thread cases `river2k`, `treebuild`, `mc6_det`; MULTI for the
rest). A busier or slower runner slows both; a slower Theta slows only the case.

**Deciding.** `perf_ci.py report` compares each case's normalised time with the baseline entry of the same runner
type **and processor model** (one label lands on different processors: AMD EPYC and Intel Xeon on x86_64), using the
case's tolerance (15 %, wider where the baseline's own runs or rounds spread more or the case is a few timer ticks long,
at most 40 %; results/perf_ci/README.md has the noise behind it):

| status | meaning | shows as |
|---|---|---|
| `ok` | within the tolerance | table only |
| `faster` | below the baseline by more than the tolerance: a speed-up landed (rebaseline) | table only |
| `slower?` | above it in this run | notice annotation |
| `slower? (noisy)` | above it, but the run's middle rounds (all but the fastest and slowest) spread more than 30 % | table only |
| `REGRESSION` | above it in this run and in main's previous run on the same runner type, each against the baseline of its own processor | **warning annotation** |
| `FAILED` | the case failed or its processes disagreed | warning annotation |

main's previous result comes from that run's `perf-NAME` artifact (read-only, `gh api .../actions/artifacts`).
A processor the baseline does not know is compared for information only (a notice says so). The job never fails on
timings: the table is in the job summary and the numbers in the artifact `perf-NAME` (90 days). It fails only when
the programs do not build or a script breaks.

**Rebaseline** after an intended speed change, a runner image or compiler change that moves every case, or to add a
processor: `gh workflow run perf.yml -R kkhuong/theta --ref main -f rebaseline=true` (dispatching needs the repository
owner's rights: their own `gh`, or Actions > perf > Run workflow on github.com; the agents' token gets HTTP 403). Its `rebaseline` job merges the
four new results into the committed baseline (other processors kept) and uploads `baseline.json` as the artifact
`perf-baseline`; commit it to `results/perf_ci/baseline.json` by hand (nothing is committed or opened
automatically). Several runs can be merged locally: `snake scripts/perf_ci.py rebaseline --baseline
results/perf_ci/baseline.json --out results/perf_ci/baseline.json DIR...` with the downloaded `perf-*` artifacts.

**What it can detect:** a slowdown of about 15 % or more in one of the ten solves on any of the four OSes, Windows
included, within two pushes to main; a case that crashes; a Windows-only or arm64-only slowdown (each OS has its own
baseline). **What it cannot:** slowdowns under the tolerance (use `scripts/bench.sh ab` on a quiet machine: 2-3 %
there is real); anything in cases it does not run (large flops, `k72r`, `report`, memory, the GPU paths, Intel
macOS); fat-LTO effects (CI builds thin LTO); which commit caused it when several land between two runs (bisect
with `bench.sh ab`); a slowdown that also slows the calibration (a compiler regression in plain loops); and changes
on a processor the baseline lacks. Shared runners also move in steps when GitHub changes images or hardware: if every
case on one OS moves together, suspect the runner and rebaseline.

## Per-OS audit (2026-12-18) and ranked fixes

Cross-platform phase 1 (docs/ROADMAP.md): what theta does today on each OS, whether it is efficient, the fix, and
whether this Mac can verify it. Fixes inside `crates/theta-postflop/src/arena.rs`, `crates/theta-runtime/src/sysinfo.rs`,
`resources.rs` and theta-postflop's storage code wait for the arena-storage item (engine queue item 3) to merge.

| Area | macOS | Linux | Windows | Efficient? |
|---|---|---|---|---|
| Threads: how many | `available_parallelism` = every core, P + E (`sysinfo::cores`) | CPUs in the affinity mask, capped by the cgroup quota (std reads `cpu.max` / `cpu.cfs_quota_us`): right in containers | std's `GetSystemInfo().dwNumberOfProcessors`: the logical processors of **one processor group, at most 64**; process affinity and job-object CPU limits are not read | no on Windows above 64 logical CPUs (ranked 2) |
| Threads: kinds of core | P cores from `hw.perflevel0` (tuner candidates: all, P only, between) | none: `performance_cores()` is None; Intel hybrid (Alder Lake and later) P/E split unknown | same | partly: work is handed out dynamically (atomic counters, rayon stealing), so E cores do not hold the others back, but `theta tune` cannot try "P cores only" (ranked 4) |
| Threads: placement | macOS places threads by QoS | no NUMA awareness: a multi-socket server's arena pages land where the tree is first written | no NUMA awareness, no group pinning | unknown until measured (ranked 5) |
| Memory: solver arenas | `mmap` anonymous blocks of 1 MiB and up (16 KiB pages) | `mmap` with `madvise(MADV_HUGEPAGE)` from 2 MiB (2026-12-24): 2 MiB pages under Ubuntu's `madvise` default too | the system heap (`VirtualAlloc` behind `HeapAlloc` for blocks this size), no large pages | yes on Linux since 2026-12-24 (ranked 3); Windows large pages need an admin-granted privilege (ranked 9) |
| Memory: total and available | `sysctl hw.memsize`; available from `host_statistics64` (being made honest by item 3) | `MemTotal` / `MemAvailable`, both capped by the cgroup limits on the path to the root (a parent's too), the group's inactive page cache not counted as used (2026-12-19): right in containers | `GlobalMemoryStatusEx`; a job object's memory limit (Windows containers, sandboxes) is not read | yes, but Windows jobs (ranked 6) |
| Memory: copies of that code | fixed 2026-12-18: theta-postflop's `estimate::physical_memory` (Linux without the cgroup cap, macOS through a `sysctl` subprocess, None on Windows and FreeBSD) and theta-server's `machine_memory` (`sysctl` / `vm_stat` subprocesses) now read `theta_runtime::sysinfo` | | | yes |
| Files: paths | `~/Library/Caches/theta`, `~/Library/Application Support/theta` | `$XDG_CACHE_HOME` / `~/.cache/theta`, `$XDG_CONFIG_HOME` / `~/.config/theta` | `%LOCALAPPDATA%\theta\cache`, `%APPDATA%\theta`; home from `USERPROFILE` | yes |
| Files: temporary | `TempDir` under `$TMPDIR`; theta-website points `TMPDIR`, `TMP` and `TEMP` at its workspace | same | `%TEMP%` (std) | yes; since 2026-12-18 no test writes into the working folder or the source tree (CI checks the checkout stays clean) |
| Files: mapped between processes | preflop tables `mmap`ed read-only (memmap2), shared pages | same | `CreateFileMappingW` / `MapViewOfFile`; a mapped file cannot be replaced, so a process that rebuilt a table keeps it in its heap | yes |
| Files: names and line endings | | | fixed 2026-12-18: `r:0` / `r:0:c` (colons) made the repository impossible to check out on Windows; `theta/.gitattributes` (`* -text`) keeps LF fixtures LF and the CRLF fixtures CRLF whatever `core.autocrlf` is | yes |
| Process spawning | `ioreg` (GPU name), `df` (cache disk space), `ps` (theta-website's resident memory) | `df`, `/proc` | no `df`: the solve cache's free-disk check is skipped (only `THETA_CACHE_MB` limits it); updates rename running `.exe` files aside (theta-update) | small costs, once per call; Windows disk check missing (ranked 8) |
| Desktop app (Tauri) | WKWebView | webkit2gtk-4.1 (CI `satellites`) | WebView2 (built into Windows 11; Windows 10 needs Microsoft's runtime) | the server runs in the app's process, so the x86-64-v3 switch needs its own app build (ranked 1) |
| GPU | Metal (2-way DCFR, `--features gpu`) | the subtree kernel in CubeCL (`--features gpu-cubecl`: Vulkan; `gpu-cubecl-cuda`: CUDA first; 2026-12-20), tested on lavapipe in CI, RTX 4090 measured in the evaluation | the same through Vulkan, tested on lavapipe in CI | correct everywhere; speed off macOS unmeasured: phase 3 |

**Numbers of this Mac in the code** (2026-12-18; per-machine values belong in the tuning file). `theta tune`'s
quick profile runs by itself before the first solve on a machine (about 15 s; not under `THETA_TUNE=off`, as in tests
and CI) and saves the thread counts of the main parts, the CPU/GPU crossover per tree class, and the one-thread speeds
`mc_estimate_scale` and `postflop_estimate_scale` (this machine's time over the M3 Pro's). What still rests on the
M3 Pro:

| Assumption | Where | Today | Proposal |
|---|---|---|---|
| Postflop time per work unit, 3 ns on one M3 Pro thread | `theta_postflop::estimate::NS_PER_UNIT`, theta-study `spots` | scaled by `postflop_estimate_scale` when tuned | fine once tuned |
| Thread speed-up of the estimates: `threads.min(11)`, 50 % (postflop) / 55 % (Monte Carlo) per extra thread | `estimate.rs`, `nash/montecarlo.rs` | the M3 Pro's 11 cores and P/E mix: a 64-core machine is estimated as 11 threads | quick profile: also time the turn spot and 200k deals on every core, save the measured speed-up, use it instead of the fitted curve (theta-api `tune.rs`; next) |
| Multiway time per work unit, 2.9e-9 CPU s | `theta_postflop::multiway::solver::UNIT_SECONDS` | **scaled by `postflop_estimate_scale` since 2026-12-18** (it ignored the tuning file before) | a multiway reference in the quick profile if its error stays large |
| Monte Carlo deals per CPU-second, 175k | `nash/montecarlo.rs` | scaled by `mc_estimate_scale` when tuned | fine once tuned |
| GPU crossover rule, bunching build times | theta-study `spots::choose_device`, theta-cards `bunching` | the built-in rule (GPU only for exact bunching) applies only without a measurement; no GPU path off macOS | fine; Metal only |
| Knob defaults (`postflop.split` 5, `mc.deal_batch` 1024, `fgs.chunk` 64, `icm.lanes` 8, `deicm.lanes` 4) | `theta_runtime::tuning` | measured by the default / thorough profiles; the quick one measures threads and device only | `theta tune` (default profile) once on a new machine; phase 2 records whether the M3 Pro defaults hold on x86 |
| Memory margins: a solve fits under 80 % of RAM; the default limit is half the available memory | `estimate.rs`, `resources` | ratios, not this Mac's numbers | fine |

**Ranked fix list** (value for players first; "here" = verifiable on this Mac, "hardware" = phase 2):

1. **x86_64 AVX2 / FMA**: measured 2026-12-20 on five x86 machines ("Phase 2 measured"): v3 5-15 % faster, now the
   default behind `THETA_X86_LEVEL`. Still to do: ship the v3 programs in release archives, give theta-desktop
   the same launcher and a v3 app build, then decide on dispatch for the hottest loops (section above).
2. **Windows above 64 logical processors** (Threadripper, EPYC, Xeon workstations): count with
   `GetActiveProcessorCount(ALL_PROCESSOR_GROUPS)`; Windows 11 / Server 2022 spread a process's threads over all groups
   by themselves, older Windows need each worker placed with `SetThreadGroupAffinity`. In `sysinfo::cores` (after item
   3) and the rayon pools built from it (hardware: a Windows machine with more than 64 logical CPUs).
3. **Linux transparent huge pages for the solver arenas. Done 2026-12-24**
   ([results/cpu_micro_2026-12-23](../results/cpu_micro_2026-12-23/README.md)): `madvise(MADV_HUGEPAGE)` on arena blocks of 2 MiB
   and more. The first iteration, which touches the whole arena, takes 0.16-0.71 of the time (page faults); later ones do not
   change; a flop solve to 0.3 % took 0.98 of the time on a virtual machine. Same peak memory.
4. **Intel hybrid P/E cores**: `performance_cores()` for Linux (`/sys/devices/cpu_core/cpus`, else `cpu_capacity`)
   and Windows (`GetSystemCpuSetInformation`, `EfficiencyClass`), so `theta tune` tries P-cores-only as on Apple
   silicon. sysinfo.rs, after item 3 (hardware: Alder Lake or later).
5. **NUMA** (multi-socket servers; EPYC / Threadripper in NPS2/NPS4 modes): first measure `numactl --interleave=all`
   (no code); then interleave or first-touch the arenas from the threads that use them (`mbind` /
   `set_mempolicy`). arena.rs, after item 3 (hardware).
6. **Windows memory limits of job objects** (containers, sandboxes): `QueryInformationJobObject` for the job's
   limit, as the cgroup limit on Linux. os.rs / sysinfo.rs, after item 3 (hardware or a Windows container in CI).
7. **The same last bits on every OS** (Issues, 4). **Done 2026-12-18 except DE-ICM** (the owner's OK, golden re-recorded):
   the ICM leaf net's `tanh` (theta's own `tanh_det`: plain IEEE arithmetic, error under 2e-7, its bits pinned in a
   test that CI runs on every platform) and `ln` (`libm` crate), the DCFR+ / PDCFR+ discount `pow` (`jmath`), the multiway
   discount (`x * sqrt(x)`), the convergence model's `ln` / `exp` (`jmath`), Play's bet-size distance `ln` (`jmath`)
   and the payout ladder's `pow` / `log10` (`libm`) no longer use the C library, so they give the same bits on every
   OS (the GUI's random stacks already did). Only `nash_leafnet_icm`'s answers changed: 52 numbers, all within 9.1e-8 relative; the same re-recording
   masked 115 machine facts in 16 other cases, no answer there changed
   (`results/xplat_phase1_2026-12-18/logs/goldens_rerecorded_2026-12-18.txt`, key by key). Cost (in-process
   microbenchmark, `results/xplat_phase1_2026-12-18/libm_bench/`, by day under load ~50 with the bench lock, so
   indicative; repeat in the night window): `libm`'s `tanhf` is 3-7x slower than Apple's (10.7 vs 2.7 ns per value), so
   the leaf net uses `tanh_det` instead, 1.0 ns per value over its rows of 16 (2.6x faster than Apple's) and 3x slower
   one at a time (the scalar forward now applies it after the sums, so it vectorises too); `libm::log` 0.9-2.3x Apple's
   `ln` on a handful of calls per leaf; the discount, convergence, Play and ladder calls are a few per iteration, check
   or hand. **Left: DE-ICM's `exp` / `expm1`** (`theta-payout/src/mtt_de.rs`, the hot loop of MTT
   ICM): `libm` was 2.8-4.3x slower there (2026-12-14), so it stays on the C library until a correctly rounded `exp`
   (CORE-MATH's algorithm, the same result everywhere by definition) is measured as fast; a seeded DE-ICM Monte Carlo
   still differs between macOS arm64 and x86_64.
8. **Free disk space on Windows** for the solve cache (`GetDiskFreeSpaceExW`; `statvfs` instead of the `df`
   subprocess on Unix): os.rs, through the unsafe gate. Here + Windows CI.
9. **Windows large pages** (`VirtualAlloc(MEM_LARGE_PAGES)`): needs the "Lock pages in memory" privilege, which a
   normal user does not have; only after 3 shows huge pages pay on Linux. arena.rs (hardware).
10. **theta-website's resident memory on macOS / FreeBSD** through a `ps` subprocess: read it in-process
    (`theta_runtime::os`). Here; cosmetic (the GUI's memory monitor).

Not a problem: `available_parallelism` in Linux containers (std honours the cgroup quota and the affinity mask), temp
folders, config / cache paths per OS, mapped preflop tables, rename-aside updates of running Windows programs.

## Floating point: what can differ between machines

pie-rs claimed bit-identical results on every platform. What holds in theta:

- **No implicit FMA, no reordering.** Rust never contracts `a * b + c` or reassociates float sums (there is no
  fast-math); `mul_add` is always fused, in hardware or in software. So the same code gives the same bits on
  arm64 and x86_64, portable or `target-cpu=native`, as long as the operations are the same.
- **Transcendental functions.** HRC-derived code (theta-preflop `jmath.rs`) uses fdlibm algorithms: `exp` and `pow`
  from the `libm` crate pinned at `=0.2.16`, `ln` ported in place. Those are bit-identical everywhere. But other
  code calls the platform's libm through `f64::exp`, `exp_m1`, `powf`, `ln`, `sin`/`cos`, which can differ in the
  last bit between macOS, glibc, musl, FreeBSD and the MSVC runtime:
  - `theta-payout/src/mtt_de.rs` (DE-ICM: `exp`, `exp_m1`, the default MTT ICM method for large fields). On the one
    fixture compared (120 players at other tables) aarch64 glibc and macOS gave the same 17 digits ("Linux test
    run"), but 9% of `exp` results differ in the last bit between Apple's libm and fdlibm, so this is luck, not a
    guarantee. Seen 2026-12-18: a seeded one-thread Monte Carlo solve under DE-ICM (`scripts/same-bits.sh`'s
    `nash_mtt_de`) gives other frequencies on macOS x86_64 (Rosetta, Apple's x86_64 libm) than on macOS arm64; every
    case without system `exp` agrees to the bit.
  - Pinned since 2026-12-18 (ranked fix 7): the leaf net, the postflop and multiway discounts, the convergence
    model, Play's bet-size distance, the payout ladder; the GUI's random stacks earlier.
  A last-bit difference can flip a tie and send a solve down another path.
- **Thread count and scheduling.** Results that depend on the number of threads, or on timing:
  - `McSolver::run_parallel` (Monte Carlo with `threads > 1`): threads update shared regrets without locks (HRC's
    method), so the result depends on interleaving. `threads: 1` with a `seed` is repeatable.
  - theta-postflop sums the flop's turn-card children with rayon `reduce` (`solver.rs`): the shape of the
    addition tree follows rayon's work splitting, which depends on stealing, so the last bits of a flop solve
    can in principle depend on thread count and timing. Measured: a small Kh7d2c flop solve gave
    byte-identical output with `set_threads` 1, 4, 11 and 11 again (`results/platform_2026-12-14/NOTES.md`).
    `set_threads 1` is repeatable by construction.
- **Hash order.** `HashMap` with the default random hasher is used in theta-preflop (18 places); where its
  iteration order reaches output or float sums, two runs can differ. Not seen in tests.

## Possible improvements (not done tonight)

1. **Same last bits on every OS for DE-ICM and the postflop discount.** Route `mtt_de.rs`'s `exp` / `exp_m1`,
   theta-postflop's `powf` and the GUI's `ln`/`sin`/`cos` through pinned code. Measured on the M3 Pro
   (`results/platform_2026-12-14/NOTES.md`): `libm::exp` + `libm::expm1` are 2.8-4.3x slower than Apple's, and
   9.2% (`exp`) / 2.7% (`expm1`) of DE-ICM arguments differ in the last bit between the two. So pinning DE-ICM
   costs speed in its hot loop. The better fix is a correctly rounded `exp` (CORE-MATH's algorithm, reported close to
   system-libm speed): a correctly rounded result is the same on every machine by definition. The postflop `powf`
   runs once per iteration, so `libm::pow` costs nothing there.
2. ~~Use the P cores and the E cores fully in Monte Carlo~~ (done 2026-12-14: `McSolver::run_parallel` hands out
   1024 deals at a time from an atomic counter; one thread deals exactly what it dealt before. Gain about 3%, not
   30%: macOS already rotates threads over both core kinds. Measurements in `results/perf2_2026-12-14.md`).
3. **x86_64 release builds with FMA.** Decided 2026-12-18: an x86-64-v3 build beside the portable one, started by it
   with `THETA_X86_LEVEL=auto`, the default since phase 2 measured it (2026-12-20): "x86_64: AVX2 and FMA".
4. ~~mimalloc in theta-upi~~ (done: `crates/theta-pio/src/main.rs`).
5. ~~One `THETA_THREADS` / `THETA_MEMORY_MB` setting~~ (done 2026-12-14: `theta_preflop::resources`, table above).
6. **Metal** for the postflop DCFR loops: prototype done (GPU section, 2026-12-14); next: flop trees (reaches per
   depth), a threadgroup-parallel showdown, and an opt-in path in theta-api checked by theta-check.
7. ~~**Linux huge pages for big postflop trees.**~~ Done 2026-12-24: ranked fix 3 of the per-OS audit. macOS has no
   equivalent for normal allocations.

## Issues for other streams

Found by the platform stream; the fixes belong to the streams that own the files.

1. ~~**aarch64 Linux does not build**~~ (fixed by the refactor: theta-pio's `os.rs` declares `c_char`; `cargo check
   --all-targets --target aarch64-unknown-linux-gnu` passes, 2026-12-18). Was (api stream: `crates/theta-pio/src/session.rs`, `c_strerror`):

        error[E0308]: mismatched types
            --> crates/theta-pio/src/session.rs:6695:39
             |
        6695 |     unsafe { std::ffi::CStr::from_ptr(p) }
             |              ------------------------ ^ expected `*const u8`, found `*const i8`

   `c_char` is `u8` on aarch64 Linux (and on aarch64 Windows, Android, ppc, s390x). Fix: declare
   `fn strerror(errnum: i32) -> *const std::ffi::c_char;` (and `name: *const std::ffi::c_char` in the macOS-only
   `sysctlbyname`, for consistency). The Docker run applies this as a patch to its copy (`THETA_PATCH`).
2. ~~**theta-pio tests write to `/tmp`**~~ (fixed by refactor phase 6: every test uses `theta_runtime::tempdir::TempDir`). Was (`session.rs`, the `gen_pf_tables` test: `/tmp/hiros-gen-pf-tables.dat`,
   `/tmp/hiros-gen-pf-missing-dir/out.dat`). On Windows `/tmp` is `C:\tmp`, which usually does not exist, so the
   test fails there. Fix: `std::env::temp_dir().join(...)`; for the missing-directory case,
   `temp_dir().join("theta-missing-dir/out.dat")`. The expected error text then comes from Windows
   (`c_strerror` of `ERROR_PATH_NOT_FOUND` = 3, which `strerror(3)` in the MSVC runtime renders as "No such
   process"): compare with the same `c_strerror(&io)` call, as the test already does.
3. ~~No mimalloc in theta-upi (now theta-pio)~~ (done).
4. **System libm in hot or result-relevant code**: pinned on 2026-12-18 except DE-ICM (`mtt_de.rs`), left on the C
   library for speed (ranked fix 7 of the per-OS audit).
5. **Root files** (main session, done 2026-12-14 04:10): `.cargo/config.toml` with `THETA_COMPAT = "hrc"` was
   missing, so 34 HRC-fixture tests failed on every platform; `docs/operations.md` (1 test) and
   `.githooks/pre-commit` (4 theta-update tests) were missing.
6. **Rename leftover:** theta-update's manual-update text says "close pie-rs, run git pull ..."
   (`updater.rs`), and two tests assert it (`theta-update/tests/update.rs`, `theta-server/tests/update.rs`, api
   stream). Changing it to "close theta" needs all three in one change.
7. **Postflop threads do not pay on small trees** (engine stream): a Kh7d2c flop solve with small ranges
   (`results/platform_2026-12-14/postflop_threads_det.upi.tmpl`, 4 iterations) took 50 s with 1 thread and 50-63 s
   with 4 or 11 (busy machine), most of it in `eval::river_live_order` / `eval::eval` and the sort inside
   (`sample`): per-visit river evaluation that could be precomputed per river card.
8. ~~**Windows could not check the repository out**~~ (fixed 2026-12-18; found by the first public CI run, 50370371363:
   `actions/checkout` failed on both Windows jobs). Six stray files at theta's root (`r:0`, `r:0:c`, `x`, `1`, `-1`,
   `ok!`) held theta-upi's `stdoutredi` / `stdoutredi_append` replies: a UPI session started in theta/ on 2026-12-14
   20:08 (an ad-hoc command sweep, not a test in the tree) passed node ids and reply words as redirect paths, and a
   broad `git add` committed them (93188dd). Colons are invalid in Windows file names. Removed; tests now write only
   under the temporary folder (theta-pio's `output.txt` too: `Session::set_output_dir`; the tracked copy is gone),
   `scripts/same-bits.sh` runs theta-upi in a temporary folder, and CI fails a run whose tests leave a file in the
   checkout.
9. ~~**Windows: the first full test run**~~ (public CI run 50415349495, fixed 2026-12-18): `canonicalize` gives
   verbatim paths (`\\?\C:\...`) that git refuses and that break when joined with `/`: `theta_runtime::tempdir::canonical`
   and `theta_update::canonical` drop the prefix (tests, theta-update's copy lookup, theta-website's workspace);
   clap printed `theta.exe` in help and errors (`bin_name = "theta"`); a test rewrote a file it still mapped (Windows
   refuses, error 1224); a test expected Unix's strerror text; the zip writer marked files "made by DOS" on Windows,
   so `.hrcz` / exports were other bytes there (`.system(Unix)` everywhere); CI's Windows jobs install `sqlite3`
   (theta-history reads VAULT through it). The goldens compare paths with `/` on Windows.
