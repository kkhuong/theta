# Theta Solver roadmap

Planned and possible work, in order where an order is decided. Moved from the README on 2026-12-17 (the README is for poker players).

**Done: the December 2026 refactor** (complete 2026-12-17): all phases 0-6 merged, check-arch strict at 0
violations, final benchmark against the phase 0 baseline in
[results/refactor_final_2026-12-17](../results/refactor_final_2026-12-17/README.md)
([REFACTOR_2026-12.md](REFACTOR_2026-12.md)).

**Done: splash pots in preflop** (2026-12-20; approved; a GTOpen feature): `splash` (chips) is dead money the
house adds before the deal, in every preflop engine (enumerated FP / CFR+, Monte Carlo, ICM, MTT ICM, FGS: this hand
only), raked with the pot and in the flop pot; the API, `theta nash --splash`, saves and the app's spot and cash forms
take it. Default 0 is the old game bit for bit; a splash of S is the BB-ante-of-S game to the bit
(`crates/theta-preflop/tests/splash.rs`; USAGE section 5, "Splash pots").

**Done: raise sizes by raise level in postflop trees** (2026-12-17; approved): per player and street, the first
raise, the re-raise and later raises can have their own sizes (`"raise": "33,55 | a"`, UPI `raise2`...), so GTO
Wizard's library turn trees are built exactly; existing trees unchanged
([results/raise_levels_2026-12-17](../results/raise_levels_2026-12-17/README.md)). The 3-player mode still has one
raise list.

**Done: Fast mode / Default mode and fast packs** (2026-12-17; below, "Study speed";
[results/break_mode_2026-12-17](../results/break_mode_2026-12-17/README.md)). **Next:** the code-quality items and the
order after the refactor.

**Queued: desktop-native saving and opening (decided 2026-12-18), after the engine items.** theta is a desktop app now
(a web app may come later), and sims are expensive, so they are saved once and opened, never solved twice. The shell
(`crates/theta-desktop`) today shows the web page as it is: Open is an in-page folder browser, a saved copy goes to
Downloads, there is no native menu, no file association and no drop. Build: a native File menu (New Sim, Open… ⌘O,
Open Recent, Save ⌘S, Save As… ⇧⌘S, Save Setup Only, Save Report, Export to HRC .hrcz / PioSOLVER .cfr, Show Sims
Folder; Ctrl and an in-window menu on Windows / Linux); the system's Open and Save panels with theta's Format and
Precision (Exact / Small) choices; `.theta` / `.hrcz` / `.cfr` associated with theta (double-click opens, the Theta
Poker icon on the files) and files dropped on the window opened; every finished solve saved on its own into a Sims
folder, listed under Recent on the Sims home; a whole report (flop, then turn and river) saved and opened as one file;
the unsaved-changes dot in the close button (the window title stays "theta"). The web build keeps the in-page dialogs.
Design: the redesign canvas, boards "Desktop app: File menu" and "Desktop app: Save panel".
**Done 2026-12-18** (docs/USAGE.md, "Desktop app"; results/desktop_files_2026-12-18): all of the above; theta's
Format and Precision come in a small sheet before the system's panel (the panels take no extra controls), and on
Windows / Linux a double-clicked file starts a second window (no single-instance hand-off yet).

**Must do, not scheduled: prove that the GPU kernels never read or write outside their memory** (decided 2026-12-24). CubeCL
checks no index on CUDA, so Theta checks each plan on the CPU before the first launch and refuses a bad one
(`subtree_plan::bounds`, 2-way; `gpu_multiway_plan::bounds` and `gpu_multiway_cubecl::bounds`, 3-way; [results/gpu_speed_2026-12-24](../results/gpu_speed_2026-12-24/README.md)).
Those checks were written by reading the kernels: a position they miss, or a kernel changed without them, goes unnoticed. To do:
1. **Every index the kernels compute is known to the check.** A test build of each kernel that tests every index on the device
   against its buffer's length and reports the first bad one, run over the whole GPU suite on CUDA, Vulkan and Metal; or the
   formulas written once and used by both the kernel and the check.
2. **The check itself is proven.** Kani on small plans: any plan it accepts keeps every formula in range (the CPU's sweeps and arenas
   have such proofs, `safety/kani_harnesses.toml`; the GPU side has none).
3. **Attack it.** Random trees, ranges, storages, locks and bunching; every table of a plan damaged in turn; guard areas around the
   device's buffers that must stay untouched.
4. **It cannot be forgotten.** CI fails when a kernel changes and its check was not looked at again.
5. **Every GPU path has it**: 2-way, 3-way (with bunching and tournament payouts once merged), preflop, native Metal; in release builds,
   on every runtime.

Done when all five hold and `safety/unsafe_sites.toml` says so for each GPU entry. This covers memory only: right answers are held by
the comparisons with the CPU. Kani cannot model the driver or the card, so 1 and 3 have to run on real hardware.

**Open: the Mac's GPU commands cut by time** (2027-01-01). macOS ends a GPU command that takes too long, and the spot is then solved again from
the start on the CPU (the answer says so; never a wrong number). A 2-way solve puts at most 50 iterations into one command
(`gpu_need::MOST_IN_A_COMMAND`), whatever the tree's size: about five seconds for a small flop on an M3 Pro, more on a larger one or an older Mac. Better: as many as take about half a
second, by the time of the command before, and a look at cancel and the time limit between commands. To show before it lands: the same bits, and no slower
on a real Mac (A/B). Not looked at yet: how CubeCL's runtime groups a step's launches on Windows and Linux, where a driver has such a limit too.

**Next: cross-platform efficiency (decided 2026-12-18).** theta is cross-platform software: Linux and Windows (x86_64
and aarch64) must run correctly and efficiently, not only compile. Covers the Linux, x86_64 speed, GPU off macOS and Big
Linux servers items below. Found on 2026-12-18: theta's CI has never run (`.github/workflows/ci.yml` triggers only in a
theta mirror, which does not exist), and x86_64 builds use the SSE2 baseline, so the loops LLVM vectorises run at half
the AVX2 width (Apple silicon has no such gap).
1. **On this Mac, beside the engine items:** every target builds and its tests pass (cross-check, the Linux Docker run,
   x86_64 under emulation for correctness), the known platform issues fixed, the x86_64 AVX2 build question settled
   (run-time dispatch or a v3 binary, same bits either way), and a per-OS audit of threads, memory, mapped arenas,
   available memory and files, with a ranked list of fixes. **Done 2026-12-18** (docs/PLATFORMS.md: Status, "x86_64:
   AVX2 and FMA", "Per-OS audit"): every target checks (tests included), x86_64 passes under Rosetta 2 as baseline and
   as x86-64-v3, the x86-64-v3 build beside the portable one was chosen (no `unsafe`; `THETA_X86_LEVEL=auto`, on by
   default since phase 2 measured it on 2026-12-20, results/cpu_x86_2026-12-20; `scripts/x86-ab.sh` is phase 2's A/B), Windows checkouts and the CI lint fixed, CI checks the v3 build on
   Linux and Windows; the ranked list's hardware items are phase 2.
2. **On x86_64 Linux / Windows hardware** (a machine or rented one, and CI): measure and keep only what is faster: AVX2,
   huge pages / large pages, NUMA and Windows processor groups, `theta tune` per machine.
3. **GPU off macOS:** ~~port the subtree-major kernel (item 4, merged 2026-12-19 as the Mac's `device: "gpu"` kernel)
   to NVIDIA / AMD~~ **ported 2026-12-19**
   ([results/gpu_xplat_2026-12-19](results/gpu_xplat_2026-12-19/README.md)): theta-postflop `gpu_wgpu` (feature
   `gpu-wgpu`; retired 2026-12-22 for CubeCL, which does all it did), the Mac's subtree kernel in WGSL through wgpu (Vulkan, DX12; NVIDIA, AMD, Intel) over the shared host
   plan `subtree_plan`; opt-in `device: "gpu"`, tested against the CPU on every CI run (Mesa lavapipe, WARP). wgpu over
   CUDA / HIP (`gpu-rt`, removed 2026-12-22) because only it is testable on GPU-less CI and covers every vendor with one kernel.
   **Next: the speed measurement on a real GPU** (not done; AWS budget $15 in all, cost shown before the
   run, auto-terminating): one `g6.xlarge` (NVIDIA L4, about $0.80/h) for at most an hour, optionally a `g4ad.xlarge`
   (AMD V520, about $0.38/h): the kernel's tests with `THETA_GPU_TEST=1`, then CPU vs wgpu on river_polar, river_srp,
   river_big, river_wide and turn (chip EV, ICM, low_memory), medians of 3, the unchecked-shader and two-sweep-set
   A/Bs, `theta tune` there; the results README's plan has the steps. Then: mirror each support the Metal kernel gains
   (compact 8-bit rows first, then shared / trimmed rivers, locks, 16-bit storage, exact bunching, small ranges)
   through `subtree_plan`, with the same CPU-agreement and bit-identity tests on CI; and a CUDA kernel (now CubeCL's CUDA runtime)
   only if wgpu measures far behind CUDA on NVIDIA. Discrete GPUs have their own fast memory, so chip EV may win there
   even if it does not on the Mac; the unit design keeps a big tree within the card's memory.

Not scheduled yet:

- **Linux.**
  - aarch64 Linux (Graviton, Ampere, Raspberry Pi): fix theta-pio's `c_char` type so it compiles (docs/PLATFORMS.md, Issues 1).
  - Run `scripts/linux-test.sh` on both architectures.
- **x86_64 speed.** One binary that picks AVX2 + FMA at run time. The portable build sends fused multiply-adds to the C
  library, which slows the postflop solver; today the workaround is `scripts/build-native.sh`.
- **GPU off macOS.** The subtree kernel runs on Linux and Windows GPUs through CubeCL (feature `gpu-cubecl`; CUDA,
  else Vulkan through its wgpu runtime; the hand-written WGSL kernel of 2026-12-19 was retired 2026-12-22);
  its speed on real hardware is the open measurement. A Mac has no wgpu route (2026-12-24).
- **GPU everywhere (owner, 2026-12-22): every path gets a GPU option**, preflop included, even where `theta tune` then
  picks the CPU by default; the user can always force the CPU (`THETA_DEVICE=cpu`). Phase 1 (branch
  `theta-gpu-everywhere-1`): one device decision and tuned-file format 3 for every path (`theta_runtime::device`), the
  shared CPU+GPU worker queue, realization rounds and leaf-net labels on Metal or CubeCL where measured faster and
  within the CPU's one-step spread. **Preflop** (plan item 9): the first preflop kernel landed 2026-12-22 (branch
  `theta-preflop-gpu`, class `preflop.nash`): the enumerated engine's three-way updates of each iteration on Metal in
  double-float (theta-preflop `nash_gpu`; results/preflop_gpu_2026-12-22, design note for the rest in
  handoff theta-2026-12-22/preflop-gpu.md); CubeCL for it is open. **Monte Carlo (class `preflop.mc`) landed 2026-12-23**
  (branch `theta-preflop-mc-gpu`, results/preflop_mc_gpu_2026-12-23): one thread per sampled deal deals, evaluates and
  walks the tree against a frozen snapshot of the regrets and logs its updates; the CPU applies the log in a fixed order
  with its own f64 store (no float atomics, same hand for a seed on every device). A safe Rust twin, CubeCL (done and tested
  on lavapipe here; NVIDIA numbers in the results) and Metal (`mc.metal`; checked against the twin as C++ here, **not yet run
  on a Mac**: the owner's M3 Pro runs the command in the results README) share one host plan. Written from the task's
  description of GTOpen's preflop Monte Carlo (its 1.61, 1.63 and 1.64: packed sample tables, equal ranges built once, big
  games in parts, one piece or parts chosen by the game's size): the clone was not in the cloud checkout, so no code was
  read or copied. An independent review's findings are fixed (section 7 of the results: the hand is checked before every sampling,
  live sessions, `add_branch` and `target_ci` deal on the device, a launch counts only once proved). Nodelocks and
  frequency locks run there since 2026-12-25 (results/nodelock_gpu_2026-12-25). Left: the tuned picks on the Mac and the NVIDIA box, postflop trees and subtree calculations on
  the GPU, and the apply step on the device. **FGS (class `preflop.fgs`) landed 2026-12-24** (branch `theta-fgs-gpu`,
  results/fgs_gpu_2026-12-24): the threshold searches of each depth's future hands on CUDA (f64, the CPU's bits), Vulkan and
  Metal (double-float); the end states stay on the CPU, which is now what bounds a deep simulation. Right on an M3 Pro, not timed there yet.
  Left: ICM of the end states on the GPU (37 % of what the CPU still does with 9 players), the CPU solving small batches while the device works, FGS in the postflop
  payoffs and hand reviews.
- **Big Linux servers.** Measure transparent huge pages for the solver arenas, and NUMA-aware threads on multi-socket
  machines.
- **Study speed: Fast mode and Default mode (decided 2026-12-17).** On a tournament break a player needs answers in seconds; at
  home exact ones are worth the wait.
  1. **Done (2026-12-17): Fast mode / Default mode** in the app, CLI and API (`mode`; docs/USAGE.md §15): Fast stops at
     1.5 % of the pot or 60 s, simplifies the tree when theta's estimate says the full one would not make it, runs
     150 preflop iterations (Monte Carlo 250,000 deals), always shows the accuracy reached, and Exact continues the
     Fast solve to the Default answer (bit-identical) or re-solves; Default = today's exact solves, unchanged. Remembered
     per device (app setting). Open: warm start (no warm-start source exists yet).
  2. **Done (2026-12-17), first version: fast packs** (`fast_pack`, `theta fast-pack`, Postflop → Packs…):
     spots solved overnight in Default mode into the solve cache, pinned, kept with 16-bit strategies; a Fast question
     about a pack spot gets the exact answer at once. Built-in `mtt-40bb` (GTOW 40bb ranges, SRP and 3-bet pot on 12
     flops each, 8-max push/fold). Next: packs generated from a tournament's structure, payouts and stack ranges
     (push/fold, reshoves, ICM), and answers for suit-equivalent boards (a pack answers only the exact board text).
  3. Later layers make both modes faster: warm-start nets, then value nets as an instant mode.
  4. **Direction (decided 2026-12-17): Fast mode becomes inexact solving.** Today's Fast mode stays (off by default)
     but is only modestly faster (1.4–2x where Default is already quick) and gets big speedups only by cutting bet
     sizes, which changes the strategy. Its future: fast answers from nets (value / warm-start), learned or cached
     subgames and other approximations, on the tree the user built; accuracy still matters and is always measured
     and shown, but exactness is not required. Never quietly simplify the user's tree.
- **After the refactor.**
  - **CI clippy is red on main (found 2026-12-17):** `-D correctness` fails on theta-pio's `eq_op` lint in
    `walk/v4_large.rs`, `walk/v4_small.rs` and `street0.rs` (a value compared with itself). Fix first, with the
    clippy gate below.
  - **Code quality (decided 2026-12-16):** `cargo clippy` as a merge gate (`-D warnings` in `scripts/integrate.sh`);
    named settings structs for the 36 functions with too many arguments; one coverage measurement (`cargo llvm-cov`)
    and tests where engine code is uncovered; `// @ts-check` type checks in the app's JavaScript.
  - **Split theta-pio's big files later:** `session.rs` (21k lines) and `street0.rs` into modules by command group.
    Not in the refactor (decided 2026-12-16): compatibility code that rarely changes, with a documented size exception
    in `scripts/check-arch.sh` until then.
  - **EQ / EQR later (decided 2026-12-17):** preflop EQ against three or more opponents, and EQ / EQR for multiway
    postflop solves (`postflop_solve_multiway`) and hands opened in the preflop viewer.
  - **UI review pass:** every page against what GTO Wizard users expect, after EV / EQ / EQR and the light-only,
    no-scroll range changes.
  - **Order after the refactor (decided 2026-12-17):**
    1. **Safety layer and tooling, first:** debug assertions on in tests; an AddressSanitizer run of the suite;
       differential tests of every fast kernel against a safe reference (random boards, ranges, trees); index types
       that can only hold valid card / combo / class indices; compile-time-checked layouts where possible; Kani
       (model checking of `unsafe` blocks) and clippy's unsafe lints (`undocumented_unsafe_blocks`,
       `multiple_unsafe_ops_per_block`) evaluated; a `checked-kernels` build switch. Applied to every existing
       `unsafe` module.
       **Unsafe gate (decided 2026-12-17):** every `unsafe` site is listed in `safety/unsafe_sites.toml` with its
       `SAFETY:` notes, safe variant (`checked-kernels`), random-input differential test, Kani proof or Miri test,
       and AddressSanitizer coverage (memory-mapped files: validation at load); an impossible check needs a written
       reason. A static check on every commit / push, the heavy checks in `integrate.sh` when a merge touches an
       unsafe module, AI review of changed `SAFETY:` claims. New or changed unsafe code must pass at once.
       **Burn-down list — must reach 0, do not forget:** the ~85 older unsafe blocks (arena, simd, gpu, gpu_rt (removed 2026-12-22),
       mapped) that predate the gate sit in `safety/burndown.txt`; the gate allows them but the list may only
       shrink. Bringing it to 0 (and deleting the file) is part of this step, before the micro-optimisation pass.
       **Done 2026-12-17** ([results/unsafe_gate_2026-12-17](results/unsafe_gate_2026-12-17/README.md)): the gate
       (`safety/unsafe_sites.toml`, `scripts/check_unsafe.py` in check-arch group 8 and theta's pre-commit,
       `scripts/unsafe-checks.sh` in integrate.sh), clippy's two unsafe lints denied in every unsafe module,
       `checked-kernels`, Miri, Kani 0.68 evaluated (works for small proofs; the sweep and arena harnesses run out of memory or time on this Mac), an AddressSanitizer run of the
       suite; burn-down 74 -> 0 (simd's 12 removed, 5 offsets and byte views made safe, the rest proven) and
       `burndown.txt` deleted. Still open from this item: index types that can only hold valid card / combo / class
       indices and compile-time-checked layouts (not part of the gate's work).
    2. **Micro-optimisation of the engines, profile-driven,** each change A/B-measured and behind the safety layer:
       the range-table layout below; the 3-way showdown kernels (256-entry tables / index masks, then explicit SIMD as
       an experiment); unchecked reads only where the A/B shows ~2 %+; then the rest of the hot paths by profile.
       **Down to the micro level, over the whole merged codebase (decided 2026-12-17):** profile every benchmark
       (preflop Nash, FGS / ICM, MC, postflop river / turn / flop, 3-way, Pio import); read each hot function down to
       its assembly (bounds checks left in, loops that do not vectorise, divisions, branches, f64 where f32 is
       enough); sweep the rest for cheap wins (allocations and clones in loops, hashing, `Vec<Vec<_>>` → flat arrays,
       struct layout, inlining across crates); and try build-level gains that change no code: PGO
       (profile-guided optimisation) and `target-cpu` builds for this Mac.
       PGO is measured and dropped: 2026-12-17 on the Mac (results/speed_pass_2026-12-17), 2026-12-24 on x86 for the postflop
       kernels (results/cpu_micro_2026-12-23: its gain was scalar loops, since fixed in the source).
       **Speed pass, night of 2026-12-17** ([results/speed_pass_2026-12-17](results/speed_pass_2026-12-17/README.md)):
       postflop `storage: "compact"` (8-bit river regrets, no sums: the GTO Wizard-exact Ks7d2c flop tree 80.1 GB ->
       14.0 GB estimated); GTOpen sampling gate 0 failed (2 runouts take 0.92 of 8's time: stopped). Saves are written and
       installed a batch of chunks at a time. Smaller node metadata for compact trees: done 2026-12-18 (item 3 below).
       **Spike guard** (decided 2026-12-18; done 2026-12-18, [results/spike_guard_2026-12-18](results/spike_guard_2026-12-18/README.md)):
       the last-iterate modes (low_memory, compact) classify every exploitability check (robust: Theil–Sen trend, MAD,
       modified z-score, relative and absolute rises); a limit that arrives in a spike gets a grace (+25 %, checks
       twice as close) and an answer still spiking is flagged (`accuracy_warning`, the app's Unstable badge).
       **Settled-root check** (decided 2026-12-18; done 2026-12-18,
       [results/settled_root_2026-12-18](results/settled_root_2026-12-18/README.md)): a solve with `settle` stops at its
       target only once the root's and IP's after-check range-weighted frequencies moved under 5 points over the last
       half of the solve (100 iterations at least; smoothed in the last-iterate modes; spikes left out), else at its
       cap with `settle_warning` (the app's Unsettled badge). On in `postflop_report` and Play (reviews against an
       unsettled solve are not graded), off by default in `postflop_solve`. Reports solve each flop until it settles
       (safety cap 6000 iterations / 3600 s) and give IP a 55 % raise against a lead where the tree had only all-in.
       **Settled stop for Sims solves** (done 2026-12-20,
       [results/sims_settled_2026-12-20](results/sims_settled_2026-12-20/README.md)): `settle: "early"`, sent by the
       app's postflop solves: stop at the target or earlier once the street's first decisions (root, IP after a check,
       the answers to the first bets) moved under 2 points over the last half of the solve with exploitability at most
       a 0.5 % floor; the app labels each solve Settled or Target (amber while still moving). Saves time only below
       the 0.5 % default (20-47 % at 0.05-0.1 % on turns / a 3-bet flop); at 0.2-0.5 % the target always comes first. Preflop not changed (enumerated: a fixed 150 / 300
       iterations in seconds; Monte Carlo: its own CI target).
       **Storage auto** (done 2026-12-18): `postflop_solve`'s default `storage: "auto"` solves in f32 when it fits
       the memory limit (the same answer as before), else 16-bit, else compact (`run.estimate.storage` /
       `storage_reason`). **Compact accuracy sweep** (done 2026-12-18,
       [results/compact_accuracy_2026-12-18](results/compact_accuracy_2026-12-18/README.md)): six spots (monotone flop;
       paired, two-tone low, wet broadway and 100bb turns; a polarised river) at 0.3 % and 0.1 %: range EVs within
       0.055 % of the pot of f32, compact within 0.009 % of low_memory; the 8-bit river moves root frequencies by
       under 2 points (0.5 at 0.1 %); the last iterate (low_memory and compact alike) drops the average's sub-1 %
       mixes. Open: the full GTOW-exact Ks7d2c flop run in compact (11.3 GB estimated since the arena item, 13.9 GB before; the
       machine never had that free on 2026-12-18; scripts ready there).
       **Experiment: GTOpen 1.45.0's sample share, mapped onto Monte Carlo runouts** (2026-12-17). Showdowns are valued
       on fewer of the 8 runouts while the convergence indicator is high, and on all of them once it is low, following
       each check both ways. Off must give the same bits. Gate 0 first: `mc6` with 2 vs 8 runouts must differ by more
       than 20 %. The prediction is that it will not pay
       ([docs/research/gtopen_sampling_2026-12-17.md](research/gtopen_sampling_2026-12-17.md)).
       **Next three, queued 2026-12-18, in this order, after the spike guard merges** (all three touch
       theta-postflop's storage and solve loop; each A/B-measured in the night window, answers certified by the
       exploitability check as always):
       1. ~~**GPU for `low_memory` and `storage: "compact"`.**~~ Done 2026-12-18
          ([results/gpu_compact_2026-12-18](results/gpu_compact_2026-12-18/README.md)): DCFR+ without sums on the
          GPU, the river's 8-bit rows decoded and encoded in place (shared arenas; the encoder the CPU's bit for bit),
          differential tests against the CPU at its own rounding noise. Faster only with exact bunching (4.7-7.6x per
          iteration), so `auto` takes it there; chip EV and ICM stay on the CPU (0.5-0.97x). Open: a subtree-major
          GPU kernel (a river subtree per threadgroup, rows on chip), which would beat the CPU on chip EV and bound
          the GPU's memory by a batch (today its working rows make compact save nothing there). **Queued
          2026-12-18 as item 4, after item 3** (its depth-first rows are the layout it reads): build and evaluate it,
          river first (stop there if it does not beat the CPU on chip EV), and keep and merge it only if it measures
          faster; otherwise record the measurements and leave it out.
       4. ~~**Subtree-major GPU kernel.**~~ Built and measured 2026-12-18: **stopped at gate 1, not merged**
          ([results/gpu_subtree_2026-12-18](results/gpu_subtree_2026-12-18/README.md); the code is a patch there and
          branch `theta-gpu-subtree`). A depth-first walk per threadgroup over units of about equal work, the
          terminal sweep fused in (the opponent's row in threadgroup memory, 21.6 KB at 1326 hands), a hand's rows in
          its thread's registers; CPU agreement at f32 noise, bit-identical across cuts and repeats. Night medians:
          theta-check's river_srp a tie with the CPU (0.0614 vs 0.0615 ms), river_polar a loss (1.2 us on the CPU),
          bigger rivers 1.9x faster, the turn 0.77x; 1.3-3.2x faster than today's breadth-first GPU path and 16x less
          GPU working memory on the turn. **Merged 2026-12-19 as the `device: "gpu"` kernel** (the owner's OK;
          `theta_postflop::gpu_kernel`, results/gpu_subtree_2026-12-18/merge): the breadth-first kernel remains the
          fallback for exact bunching, compact storage and ranges under 64 hands; `run.gpu_kernel` names the kernel;
          `auto` unchanged on this Mac. Next (decided 2026-12-19: build the missing supports, one branch each, so the
          fallback can go): ~~compact 8-bit rows and trimmed rows~~ (done 2026-12-19, results/gpu_subtree_compact_2026-12-19:
          compact rivers / turns 1.4-2.5x the CPU; flop trees measured slower on the subtree kernel, so they route to
          breadth-first until its top walk is parallel; since 2026-12-20 the breadth-first kernel's terminals are
          O(m_o + m_p), `term_ps`, 1.4-2.3x on rivers and 1.9x on turns and flops, and it measured faster than the
          subtree kernel on river_srp and turn_srp at 16x the memory: re-measure the routing, results/
          gtopen_port_2026-12-20), shared rivers natively, locks, 16-bit storage, exact
          bunching (kept on whichever kernel is faster), small ranges; then a measurement on a discrete GPU
          (slot b's CUDA / HIP port, branch theta-gpu-xplat). **CPU and GPU together** (device `both`, decided
          2026-12-19): engine `theta_postflop::gpu_split` (the subtree kernel's units split between the GPU and the CPU
          each pass, the top tree on the CPU; results/gpu_both_2026-12-19): low_memory 1.10-1.26x over the CPU on this
          Mac, f32 a tie; the `device` value, tune's three-way choice and batch-level both are slot c's
          (theta-device-both). Compact runs in the split too (1.13-1.34x over the CPU on this Mac).
       5. **Device both: the CPU and the GPU together** (decided 2026-12-19: use both the GPU and the CPU; auto picks CPU
          only, GPU only or both by what is most efficient; theta must never be slower). Slot c (theta-device-both):
          `device` cpu | gpu | both | auto on postflop_solve, postflop_report (and so report_queue, the Sims screen and
          the report cache), the CLI's `postflop solve --device`; refusals fall back with the reason; tuning file
          format 2 (cpu / gpu / `{"both": share}` per class, the devices measured listed; format 1 is measured again);
          `batch.device`: a GPU worker taking whole flops beside the CPU worker, measured by theta tune on a 4-flop
          report ([results/device_both_2026-12-19](results/device_both_2026-12-19/README.md)). Done 2026-12-19 (slot c):
          postflop_solve both runs on slot a's split engine (`Engine::both_start`, theta-postflop `gpu_split`); theta
          tune races cpu / gpu / both 0.3 / 0.5 to an exploitability target with a noise margin, a holdout (regret max
          4.8 %, mean 2.0 % on this Mac) and a quiet check
          ([results/tune_any_machine_2026-12-19](results/tune_any_machine_2026-12-19/README.md)); never silent about
          the GPU (hardware found without a GPU API, loud fallbacks, `gpu_only`, background calibration, learning from
          real solves). Measured: the report's GPU worker 11 % slower (auto keeps the CPU worker); both never cleared
          the noise margin on this Mac (its turn runs swing ±24-90 %). Open: one candidate per wgpu adapter and the
          breadth-first kernel as its own candidate; a tune run on the RTX 4090 with the probe fix.
       2. ~~**Warm start from a coarse solve.**~~ Done 2026-12-18: **goal not met, total time not lower; not a solve
          option** ([results/warm_start_2026-12-18](results/warm_start_2026-12-18/README.md)). A coarse tree (one size
          per menu, all-ins kept) solved to 2 % of the pot, its regrets mapped onto the full tree (nearest size on a log
          scale, weight 0.3), the full tree solved to its own target: through `postflop_solve` 0.72-1.26x the cold wall
          time on six GTO Wizard spots (median 1.03x; a 16-bit flop 0.88x, a compact flop 1.23x, turns 0.72-1.26x),
          peak memory up to +42 %. A mapped start is 25-30 % of the pot exploitable (each new size's subtree is another
          size's), which DCFR fixes about as fast from scratch; strategy-based warm starting (Brown & Sandholm) was
          worse. The mapping stays in the engine (theta-postflop `warm`, every storage, CPU and GPU, tested; nothing
          calls it); the measured `postflop_solve` argument is a patch in the results folder.
       3. ~~**Arena storage plus smaller node metadata.**~~ Done 2026-12-18
          ([results/arena_storage_2026-12-18](results/arena_storage_2026-12-18/README.md)). The arena itself was
          already there (rows: stream W31, 2026-12-15, the plan's -416 MB / -13 % on K72r; node metadata: W33; rows
          are unique handles split by `par_iter_mut`, so no new parallel-write `unsafe` was needed). New: rows and
          lists 16 bytes instead of 24 (block, 32-bit offset and length; arenas past 2^32 entries take further
          blocks), one shared action list per distinct menu, the solve's scratch pools by size class and one rayon
          pool per solve call, and an estimate by part (rows, metadata, showdown tables, scratch, process), measured
          within 2 % of peak RSS on turns and flops; macOS `available_memory` honest (free + purgeable + file cache
          above the kernel's floor). The GTO Wizard-exact Ks7d2c flop in compact: 13.88 -> 11.33 GB estimated (rows
          9.73, metadata 1.51 measured by building it: 1.52 GB RSS); answers identical bit for bit (CPU every storage,
          GPU, UPI goldens). Still over this Mac's 8-9 GB: the next levers are the river rows themselves (the README's
          list: hands a turn or river card blocks, one river subtree shape per runout, fewer bits). The first two
          done 2026-12-19 ([results/compact_river_2026-12-19](results/compact_river_2026-12-19/README.md)): 11.33 ->
          9.17 GB estimated; still over 8 GB, so the full run waits for the third (6-bit river codes: an accuracy
          question for the owner). Since 2026-12-19 (later) the two levers apply only when the compact tree does not fit
          the memory limit without them (they cost 3-10 % per flop iteration in a quiet A/B; a tree that fits runs the
          base speed path: `compact_levers` in the estimate, same README "Levers on demand").
    3. Multiway leaf net, then warm-start nets (below).
  - **First in the speed queue (decided 2026-12-16): range-table layout for FGS and enumerated preflop.** Their time
    goes into scattered reads of the range tables; lay the tables out in the order the solvers read them, keeping the
    same additions in the same order (bit-identical answers), measured with `scripts/bench.sh ab`. Free summation
    order (the same goal by reordering sums) gave only 3-8 % and moved fictitious-play results past the
    iterative-solver bar, so it stays dropped unless SIMD on top of the new layout makes it worth 20 %+
    ([results/speed_fgs_icm_2026-12-16/README.md](results/speed_fgs_icm_2026-12-16/README.md)).
  - **GTO Wizard-style ICM setup (decided 2026-12-17), queued after today's jobs, beside the speed pass (~2 days):**
    1. ~~A quick tournament form: payouts, players left, total entrants, average stack and the table's stacks, then
       one Solve (MTT ICM over the generated field, preflop and postflop).~~ **Done 2026-12-17:** Preflop's
       **Quick MTT** (players left / places paid up front, the field by average or listed, the table by position in
       chips or bb, BB ante / every player / none, one push/fold Solve: MTT ICM over the field or ICM at a final
       table; Open spot file… takes the GTOW ICM spots exactly; Full form… for raise trees). USAGE §14.
    2. ~~Payout presets for common site structures and pasting a lobby payout table.~~ **Done 2026-12-17:**
       `payout_ladder` (theta-payout `ladder`): a standard ladder (12.5 % paid, WSOP 15 %; a Day 1 flight is its own
       tournament) and pasted lobby tables in any common format; a real ladder always wins. USAGE §4.
    3. theta vs GTO Wizard on 5–10 identical ICM spots (same payouts and field, preflop and postflop), every gap
       explained, in `results/`. Later the same form describes the spots for final-table net training data
       (we prefer FT solves as net training data over a big FT presolve library).
  - **Edit the tree after a solve, GTO Wizard style (decided 2026-12-17), queued:** pick any postflop decision of a
    solved tree, add or remove a bet / raise size or a whole action there, and solve again, the rest of the tree
    warm-starting from the old solve. Today sizes are set before solving (`bets`, per-level raises, `allin_commit`,
    live caps; Pio's `add_line` / `remove_line` in theta-pio), and solved preflop / MTT trees can only prune. Node
    locking already works (`postflop_lock`, USAGE). The redesign puts both behind a "⋯" menu on each action and
    line step (add size, remove action, lock, solve again). The mapping exists (theta-postflop `warm::transfer`,
    2026-12-18), but expect little: a turn solved to 0.3 % with one size added starts at 3.3 % of the pot and needs
    200 of a cold solve's 240 iterations (results/warm_start_2026-12-18).
  - **Next (approved 2026-12-16), after the range-table layout:**
    1. **Multiway leaf net:** EQR for pots that see a flop three-way (open + flat + BB, called squeezes). Today those
       ends use averages ("kind means"); train on exact 3-way flop solves from theta-postflop's 3-player mode (now
       2-4.5x faster), check against held-out exact solves and the 3-way benchmark spots.
    2. **Warm-start nets:** predict a flop's starting strategy from texture and ranges, then let CFR finish (Brown &
       Sandholm's strategy-based warm start), so answers stay exact and only iterations are saved; measured on the
       flop report and K72r.
  - A batch runner for many solves.
  - LBR (local best response) strength tests of Play vs Theta Solver and the preflop solvers.
  - Multiway abstraction.
  - A value net for ICM spots: a first ICM leaf net exists (`postflop: leafnet` with `icm: true`, experimental, 100
    training spots; error vs exact ICM flop solves 5.9 % of the pot's prize swing against 16.6 % for the chip net).
    Next: a full data run (about 80 spots an hour on the whole Mac: 1,000 spots ~12 h, 5,000 ~2.6 days; training
    ~15 min) and a preflop check against reference charts. Skipped for now (decided 2026-12-16); details in
    [results/gtopen2_2026-12-16/README.md](results/gtopen2_2026-12-16/README.md).
  - **GPU parity (decided 2026-12-20); targets native Metal on the Mac + CubeCL elsewhere.** The
    hand-written wgpu/WGSL kernel got no new features and was retired 2026-12-22 (the owner's call: Metal and CubeCL
    only, once both did all it did, each tested against the CPU). A GPU
    path ships only where measured faster than the CPU (`auto` / `theta tune` per tree class).
    1. **Done** (2026-12-21): node locks on the GPU (postflop_lock, ladders, as_model); flop reports against a model
       share their flops between the CPU and the GPU (2026-12-24).
    2. Compact storage and exact bunching on CubeCL (Metal has them). Branch theta-gpu-cubecl-storage.
    3. 16-bit storage on the GPU, native Metal first, then CubeCL: the default storage, so today default solves never
       reach the GPU. The CPU's format and stochastic rounding, bit for bit where the runtime allows. Same branch.
    4. 3-player postflop on the GPU: the most expensive solves, and 3-way leaf-net data costs ~10 CPU-minutes a spot
       (results/leafnet3_2026-12-20), so a GPU version speeds that data run most. After 1-3.
    Stays on the CPU by design: tiny spots (auto measures them faster on the CPU), Pio / HRC compatibility modes (exact
    bits), non-DCFR algorithms, and preflop (Future work, below). Native CUDA: only if CubeCL is more than ~1.3x
    slower than GTOpen's CUDA on the same spot (Runpod check after 2026-12-21's merge).
    **Faster leaf-net data (decided 2026-12-21; target Tue 2026-12-22 EOD):**
    1. 3-way postflop on the GPU, Metal (branch theta-gpu-3way) and CubeCL (theta-gpu-3way-cubecl) in parallel,
       tuned until it beats the tuned 3-way CPU engine on the classes it routes.
    2. Batched GPU solves for small heads-up label spots (step 0: time split and process scaling; no
       less-frequent accuracy checks).
    3. Several training samples per solve (turn subgames, kept only at the label bar, parent and children kept
       together in train/validation splits).
    4. Warm starts to the same accuracy target (branch theta-leafnet-fast).
    5. 3-way CPU engine tuning, bit-identical (branch theta-3way-speed).

    **Speed-path risk to ~0 (decided 2026-12-21; after GPU parity):** random-input differential tests against each
    fast path's reference, an off switch per fast path, forced-fallback tests (tiny GPU memory, refused features), a
    nightly GPU-vs-CPU run on the Mac when idle (`crate::gpu_check` logs to `$THETA_GPU_GAP_LOG`), type-level guards
    where free (e.g. Monte Carlo's single-owner path).
  - **Leaf-net training tree (decided 2026-12-20), before the next big leaf-net data run:** the data so far uses
    realization's default postflop tree (flop b33 / turn b75 / river check or all-in, raises all-in only, 2 bets or
    raises per street; 2 % of the pot or 60 iterations), so the net matches what it replaces but likely undervalues
    thin value and pot control at deep SPR (40bb+). First test whether a richer tree (two flop sizes, a river b75)
    moves preflop answers on 2-3 deep spots; it costs about 2-4x per training spot. If it matters, regenerate with
    that tree or make the menu a net input (one net for several menus). Tonight's run (2026-12-20) keeps the
    default tree so it stays comparable with earlier data.
  - Safe re-solving on the turn in Play vs Theta Solver.
  - Raise `min_n` for VAULT player models if small cells prove noisy.
  - More hand data: bought tournament hand histories (leaning Poker Pro Hands) and the free PHH dataset, for player
    models, Play's opponents and real folding ranges in bunching
    ([docs/research/hand_history_sources_2026-12-16.md](docs/research/hand_history_sources_2026-12-16.md)).
- **Research ideas.** Details, sources and experiment designs:
  [docs/research/methods_2026-12-15.md](docs/research/methods_2026-12-15.md). Top 5 by value for effort:
  1. HS-DCFR schedules: α, β, γ that change during the run (E10, about half a day).
  2. Warm starts across related solves: size sweeps, stack variants, report flops (E11). The coarse-to-full part
     was measured on 2026-12-18 and does not pay (median 1.03x the time; results/warm_start_2026-12-18).
  3. LBR plus AIVAT and anytime-valid stopping for Play vs Theta Solver (E6, extended).
  4. 3-way flops in 18 GB: stochastic rounding plus 16-bit last-iterate storage (E13).
  5. River-card (public chance) sampling in the postflop kernel (E12).

  Closed: VAD-CFR (volatility-adaptive discounts, arXiv 2602.16928), tested 2026-12-21: no gain on rivers, turns and leaf-net
  spots; flops pending. Code archived on branch `theta-vad-cfr` (`c38d9b5`), not merged
  ([results/vad_cfr_2026-12-21](results/vad_cfr_2026-12-21/README.md)).

  New ideas (no published version found):
  - **N1** Warm starts across boards through rank-preserving card maps.
  - **N2** River-card clustering, with the cost of the abstraction reported as exact exploitability.
  - **N3** Bet-size gradient from one converged solve (envelope theorem) instead of sweeps. It would also help Play vs
    Theta Solver size its bets.
  - **N4** An ICM correction learned at 3–4 players and used at 5–9.
  - **N5** Instant local re-solves for study edits, then a warm full re-solve.
  - **N6** Player models as confidence intervals from hand counts, solved with constrained CFR.
  - **N7** Report flop subsets chosen by weighted quadrature, with the subset's error measured.
  - **N8** Judge preflop's postflop models by exploitability in an exact-flop game.
  - **N9** Monte Carlo preflop control variates with a closed-form realization baseline.
- **Ideas, round 2:** practitioners, products and a brainstorm of 34 ideas.
  [docs/research/ideas_round2_2026-12-15.md](docs/research/ideas_round2_2026-12-15.md). Top 10:
  1. I1: simplify with a price tag. One size, pure or thresholded strategies, each with its exact EV loss.
  2. I20: break-time ICM table packs, solved locally.
  3. I8: range-painting trainer, graded by best response.
  4. I9: spaced repetition of your own mistakes.
  5. I13: empirical-Bayes shrinkage for VAULT models, replacing the hard `min_n`.
  6. I15: ICM-vs-ChipEV twin view, with risk premiums.
  7. I16: hand history to tournament spot, with payouts and field rebuilt.
  8. I17: stack-off threshold cards.
  9. I19: deal calculator (ICM, FGS, continuation).
  10. I27: an explain-node operation for agents.

  Others:
  - Study tools:
    - I2 rule extraction with its EV cost;
    - I3 personal strategy book;
    - I4 tree doctor;
    - I5 turn and river aggregate reports;
    - I6 multiway heuristics;
    - I7 diff of two solves.
  - Training:
    - I10 study priority by EV at stake;
    - I11 novelty spots;
    - I12 puzzles.
  - Player models: I14 confidence-gated exploits.
  - ICM and MTT:
    - I18 ICM model sensitivity band;
    - I21 personal risk preference;
    - I22 pool bots in Play;
    - I23 3-handed ICM Play;
    - I24 mystery-bounty tracker.
  - Solver:
    - I25 rare-line refinement;
    - I26 PHH import and export.
  - Agents and GUI:
    - I28 trust panel;
    - I29 mistake model;
    - I30 overnight study agent.
  - Bold, from other fields:
    - I31 final-table endgame tablebases;
    - I32 ensemble opponent forecast;
    - I33 win-probability-added for tournaments;
    - I34 exploit Sharpe ratio.

  Also:
  - An MTT opening book: pre-solved common spots, checked before solving.
  - Push/fold tablebases under about 15bb.
  - A blunder check ranked by EV lost.
  - Satellite and bubble strategies that maximise EV with a floor on reaching the next pay jump.
  - A combined stake across simultaneous tournaments.
  - Opponent scouting reports from VAULT models.
- **Neural methods (later).**
  - Warm-start nets that predict starting strategies, so CFR stays exact.
  - Fast FGS / ICM nets with exact fallback.
  - Value nets for depth-limited and multiway solving, checked with LBR.
  - Learned hand clustering for abstraction.
  - Opponent nets built on the VAULT player models.

## Future work (backburner)

- **Preflop on the GPU (decided 2026-12-21: backburner; reversed 2026-12-22 by "GPU everywhere": the enumerated
  engine's three-way updates run on Metal since then, above).** The 2026-12-21 assessment, kept for the other engines
  (results/preflop_speed_2026-12-20/README.md):
  - (FGS done 2026-12-24, above: consumer f64 at 1/64 rate was enough.) FGS / ICM and enumerated FP / CFR+ need f64 to meet ARCHITECTURE principle 8's bars. Apple GPUs have no f64
    (paired-f32 emulation costs ~10-20x per operation); consumer NVIDIA cards run f64 at 1/64 rate; only data-centre
    cards (A100 / H100) are fast at it.
  - Monte Carlo sampled CFR uses f64 atomic adds (none in Metal) and a walk that branches differently per deal: a GPU
    version is a new algorithm, a research item. (Done 2026-12-23 as the batched variant: the deals of a batch walk a
    frozen snapshot, the updates are applied by the CPU in a fixed order; results/preflop_mc_gpu_2026-12-23.)
  - Preflop solves already take seconds (9-handed FGS 11.6 s, enumerated nash6 1.5 s after the 2026-12-20 speed work).
  - Effort if revisited: enumerated on A100/H100 via CubeCL ~2-3 days; FGS ~3-5 days; Mac paired-f32 versions +2-3
    days each with unknown gain; Monte Carlo 1-2 weeks; plus tests and upkeep for every later preflop feature.
  - Cheapest first step: a half-day probe (one enumerated kernel on an A100 and one paired-f32 kernel on Metal, timed
    against the CPU on the 9-handed case, ~$2 of Runpod).
  - Meanwhile, large preflop batches run on rented many-core CPU pods: the same code, no port.
  - Reusable piece to take now if postflop needs it: paired-f32 sums on Metal, if the GPU's showdown or
    exploitability sums lose precision against the CPU's f64.
