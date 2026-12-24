# FGS on the GPU (class `preflop.fgs`, 2026-12-24)

FGS's threshold solver runs on the GPU as an option (`device: gpu`); `auto` follows the tuning file and is the CPU without one.
Code: theta-preflop `fgs::gpu`, one CubeCL source (CUDA, Vulkan, DX12) and `fgs.metal`. How it works:
docs/reference/solver.md, "FGS on the GPU". Branch `theta-fgs-gpu`, built on `theta-preflop-mc-gpu-fixes` (e2c9e5b5: the shared
CubeCL device); it merges after that branch.

**Every hand here**: ICM payouts, blinds 1000/2000, a BB ante of 1bb posted first, from the stack, no other ante, push/fold tree.
ft9: 9 players, 9.5-25bb, prizes 50/32/22/16/12.5/10/8/6.5/5. ft6: 6 players, 12.5-25bb, the first six prizes. ft6ko: ft6 with
knockouts of 4. ft8nl: 8 players, the next blind level (1250/2500, ante 2500) from depth 2. `examples/fgs_bench.rs` has them.

## Verdict

On an RTX 4090 against 10 cores of an EPYC 7K62 (whose CPU times are close to the M3 Pro's 11 cores: ft9 depth 2 16.4 s here, 16.75 s
there; ft6 depth 3 9.5 s and 9.84 s, results/speed_fgs_icm_2026-12-16):

- **At the depths automatic depth gives, the CPU is nearly always enough** (3 with 2 to 4 players, 2 with 5 to 7, 1 with more; the owner's
  decision, 2026-12-24): 3 and 4 players take under 0.1 s on a CPU; 6 players 0.2 to 0.5 s, and the GPU gives between nothing and 1.5x; 7
  players gain about 2x, half a second. 8 and 9 players at depth 1 gain nothing: batches of 115 to 417 hands are too small and stay
  on the CPU. A process's first GPU solve also pays 0.4 to 0.8 s, more than any of these gains.
- **Deeper than that, CUDA wins**: 3.0x on ft9 depth 2, 3.7x on ft6 depth 3, 2.9x on 8 players at depth 2 with a next blind level. **Every
  end equity has the CPU's bits.**
- **Vulkan on the same card** is 1.5 to 2.7x faster than the CPU on the three big trees and right to 1e-14 (f64) or 4e-13 (double-float).
- **A Mac has not been timed** (section 6); its values are right.
- **The CPU stays the default**: `auto` takes the GPU only for a class `theta tune` measured faster on that machine.

## Whole trees

`raw/run3`, `fgs_bench`, release, medians in seconds (runs: 3; 5 for ft6 depth 2; 2 for double-float). CUDA with batches from 640 hands on (64 per
thread, as a real solve), Vulkan with every batch on the device. A process's first solve pays about 0.8 s more (the table's upload, the
kernels' compile); it is in the maximum, not the median.

| tree | CPU, 10 cores | CUDA f64 | gain | Vulkan f64 | Vulkan double-float |
|---|---|---|---|---|---|
| ft9 depth 2 | 16.44 | 5.54 | 3.0x | 8.76 | 10.21 (9.03 the faster run) |
| ft6 depth 3 | 9.48 | 2.55 | 3.7x | 3.46 | 4.46 (3.43) |
| ft8nl depth 2 | 6.07 | 2.11 | 2.9x | 4.11 | 5.01 (4.23) |
| ft6 depth 2 | 0.536 | 0.353 | 1.5x | 1.08 | 2.21 (1.20) |
| ft6ko depth 2 | 0.601 | 0.375 | 1.6x | 1.05 | 2.18 (1.16) |
| ft9 depth 1 | 0.434 | 0.436 (all on the CPU) | none | 2.71 | 4.07 (3.13) |

Against 15 cores of a faster CPU (EPYC 75F3, run 1, the first kernel): ft9 depth 2 7.73 to 5.49 s, ft6 depth 3 4.76 to 2.57 s (1.98 warm).

**The depths automatic depth gives**, and the two big trees, on a fast desktop CPU (`raw/run5`: Ryzen 9 7950X, 13 threads; medians of 9 runs up to
6 players, 5 for ft7, 3 for the big trees and Vulkan; batches from 832 hands on). ft3 and ft4: ft6's first stacks; ft7: 9.5-25bb.

| tree | CPU | CUDA f64 | every batch on CUDA | Vulkan f64 |
|---|---|---|---|---|
| ft3 depth 3 | 0.006 | 0.006 (all on the CPU) | 0.067 | 0.016 (all on the CPU) |
| ft4 depth 3 | 0.079 (0.062-0.124) | 0.064 | 0.168 | 0.100 |
| ft6 depth 2 | 0.197 | 0.218 | 0.504 | 0.255 |
| ft7 depth 2 | 1.17 (0.73-1.23) | 0.53 | 1.04 | 0.67 |
| ft9 depth 2 | 6.93 (6.19-7.51) | 3.37 | 3.98 | 4.10 |
| ft6 depth 3 | 4.04 (3.94-6.36) | 1.51 | 1.83 | 1.65 |

A batch limit half as high gives the same times within the noise, no limit is slower everywhere: 64 hands per thread stays.

## 1. Where the CPU's time goes

`raw/cpu_profile.txt` (patch: `raw/cpu_profile.patch`), 4 cores of an Intel Xeon at 2.1 GHz, seconds of CPU time.

| tree | future hands per depth | thresholds | ICM | the rest of the end states | total |
|---|---|---|---|---|---|
| ft6 depth 1 | 115 | 0.34 (90 %) | 0.01 | 0.03 | 0.37 |
| ft9 depth 1 | 417 | 3.80 (83 %) | 0.31 (7 %) | 0.45 | 4.56 |
| ft6 depth 2 | 115, 2,802 | 5.21 (86 %) | 0.17 (3 %) | 0.70 | 6.09 |
| ft9 depth 2 | 417, 24,868 | 139.4 (77 %) | 15.8 (9 %) | 26.8 | 182.3 |
| ft6 depth 3 | 115, 2,802, 53,417 | 95.0 (84 %) | 3.3 (3 %) | 15.0 | 113.7 |

9 players to depth 3 was not run (hours on this machine). ICM is a small part, so E20b's question (is a double-float ICM state faster
than 2.5 us?) no longer decides whether FGS belongs on a GPU; the threshold searches do. Moving only them bounds the gain of a
whole solve at about 4x (ft9 depth 2) to 6x (ft6 depth 3) with the CPU's part unchanged.

## 2. Microbenchmarks

`raw/run1` (RTX 4090, EPYC 75F3), `raw/run3`, `raw/run4` (RTX 4090, EPYC 7K62). One CPU core each.

**ICM** (`theta_payout::equity::icm`'s recursion, 300,000 states of 9 players): 1.75 us per state on a core; CUDA f64 0.060 us in the
kernel, 0.32 us with the transfers and the first launch's compile; double-float 0.069 / 0.17 us. Largest gap 1.7e-12 (prizes of
206). E20b's bar (2.5 us) is passed, but FGS keeps ICM on the CPU: see "Left".

**Threshold step** (50 rounds; 256 different hands with stacks of 6-25bb, repeated to fill the batch; the CPU's time from the first 64; `cores` = how many of that machine's cores the card equals):

| players | hands in the batch | CPU, ms per hand and core | CUDA f64, ms per hand | of it transfers | cores | Vulkan f64: cores |
|---|---|---|---|---|---|---|
| 9 | 128 | 6.97 | 1.09 | 0.05 | 6 | 3 |
| 9 | 512 | 6.18 | 0.53 | 0.10 | 12 | 8 |
| 9 | 2,048 | 6.70 | 0.22 | 0.11 | 30 | 18 |
| 6 | 128 | 2.14 | 0.44 | 0.01 | 5 | 2 |
| 6 | 512 | 2.29 | 0.16 | 0.02 | 14 | 9 |
| 6 | 2,048 | 2.46 | 0.07 | 0.02 | 36 | 25 |
| 6 | 8,192 | 2.21 | 0.04 | 0.02 | 52 | 50 |

The batch decides: a round costs the card about the same for 128 hands as for 1,000. A real solve sends a batch only from 64 hands
per CPU thread on (`MIN_HANDS_PER_THREAD`), by which size CUDA was ahead of that many cores here and Vulkan level with them.

## 3. Precision

| device, format | end equities against the CPU's | whole trees |
|---|---|---|
| CUDA, f64 | **the same bits, every one** | ft6 depths 1-3, ft9 depths 1-2, ft6ko, ft8nl |
| CUDA, double-float | within 4.6e-13 | the same, but ft6ko, ft8nl |
| Vulkan (NVIDIA), f64 | within 1.4e-14 (Vulkan may round a division differently) | all |
| Vulkan (NVIDIA), double-float | within 4.4e-13 | all |
| Mesa lavapipe, f64 | the same bits | small trees (tests) |
| `fgs.metal` compiled as C++ | within 6.2e-13 | small trees (tests) |

Principle 8 asks for FGS results within 4 decimals and the same thresholds: a gap this small means that no threshold differed by the
end of a hand's rounds (one that does shows as 1e-4 or more). Whole Nash solves read only these end equities; `tests/fgs_gpu.rs` checks
that a solve on the device gives the CPU's strategies and EVs to the bit where the device has IEEE f64.

Three things had to be right:
- **The f32 averages.** The thresholds are averaged in f32 and rounded. NVIDIA's Vulkan driver fused one of the products into the sum;
  an average at a half then rounded the other way, and a few end equities were off by up to 4.3e-3, by the same amount in f64 and
  double-float (run 1). Each product and the sum now go through `fixed` (below) in every format; run 3 has no such gap.
- **Double-float on WGSL devices.** `fixed` passes a number through an exclusive-or with a zero that is only known at run time. WGSL has no
  way to forbid algebraic simplification, and drivers turn `(a + b) - a` into `b`; `fma` need not be fused either, so
  products use Dekker's splitting. This makes double-float work on lavapipe and on NVIDIA's Vulkan driver, where theta's postflop
  double-float is refused today ("wgpu loses the low part", gpu_df_cube.rs): the same trick may lift that refusal.
- **No contraction on CUDA**: products are `fma(a, b, 0)`, as in the postflop kernels.

## 4. What was tried

- One launch per round, every search every round (run 1). A CPU count (`raw/study_skips.rs`) of the searches whose thresholds and
  window had not changed since the round before: 20-26 % of the work at 50 rounds, 60-69 % at 200. Skipping them only pays when
  neighbouring threads all have work, hence the compacted lists. Threshold step, 9 players: 128 hands 1.66 to 1.09 ms per hand;
  2,048 hands unchanged at 0.22 (different CPUs behind the same card, and half of that is the transfer).
- Batches of 128 MB to 1 GB of end equities: no difference in the whole solve (ft9 depth 2, 6.2 to 6.3 s; 256 MB kept).
- Double-float instead of f64 on CUDA: a little faster in the kernel, no faster in the whole solve; f64 kept for the CPU's bits.
- Uploads in 16 MB pieces filled block by block (run 4): transfers 0.100 instead of 0.108 ms per hand, ft9 depth 2 5.39 s (5.26-5.69) instead of 5.54 s
  (5.49-5.68). Inside the noise, dropped. The 88 KB per 9-player hand reach the card at under 1 GB/s, in CubeCL's own path.

## 5. Coverage

Checked against the CPU on whole trees (`trees_match_the_cpu`, 2 to 6 players here, up to 9 on the pods): depths 1 to 3; 3-way pots followed one hand or further; blinds that are all-in;
a dead small blind; busted players; knockout and progressive bounties; a next blind level; regular and BB antes; the moving button; a splash
pot. All of them change only the end equities, which the CPU works out. Node locks belong to the solved hand and do not reach the
simulated ones on any device. Refused with the reason in the answer: HRC's mode (it stays on the CPU), `THETA_FGS=classic`, a
build without a kernel, no device, `both`. Failures (an error before or after a batch, results never written, too few results): the CPU
values what is left and `run.fgs.gpu_failure` says so; `gpu_only` makes it an error (`a_failing_device_leaves_the_rest_to_the_cpu`).

## 6. Owed on a Mac

The review changed `fgs.metal` (the averages) and added the check a device passes first; the first command below runs both.

The kernel tests of 9c09b18e pass on Metal (Apple M3 Pro, 2026-12-24; `results/mac_checks_2026-12-23/raw/15b_fgs_harness_fixed.log` on
`theta-mac-checks-1224`): whole trees within 4.1e-13 of the CPU. Owed: the tests again on the reviewed code, and every timing. gpu.yml's
`preflop-mc-metal` job now runs the FGS tests too, on GitHub's macOS runner (not run yet: it needs a public CI run). On the M3 Pro:

    THETA_GPU_TEST=1 cargo test --release -p theta-preflop --features gpu --lib -- fgs::gpu --nocapture --test-threads 1
    cargo build --release -p theta-preflop --features gpu --example fgs_bench
    for s in "ft9 2" "ft6 3" "ft6 2"; do
      target/release/examples/fgs_bench $s 3
      THETA_FGS_DEVICE=gpu FGS_BENCH_MIN_HANDS=704 target/release/examples/fgs_bench $s 3
    done
    cargo build --release -p theta-cli --features gpu && target/release/theta tune --thorough --no-save

`fgs_bench` stops with an error if the device failed, and its checksums must agree to 11 digits. Expect the Mac's GPU to be close to its CPU or slower:
double-float costs 10 to 20 operations each, and the memory is the CPU's own. `auto` then stays on the CPU by itself.

## 7. Tests run

On Linux, fast-test profile, 2026-12-24: theta-preflop, theta-runtime, theta-cli and theta-api suites on a default build; with
`gpu-cubecl` on Mesa lavapipe the FGS, preflop Monte Carlo and postflop CubeCL kernel tests (the shared device now asks for f64
where the adapter has it), `tests/fgs_gpu.rs` and tune's race. On the RTX 4090: the FGS kernel tests on CUDA and Vulkan. Not run: the whole workspace suite
(theta-study, theta-server and others), public CI, anything on a Mac or on DX12, postflop's kernels on a real card with the f64 request,
`theta tune` on a real card.

## 8. Left

- The CPU's end states are now what a deep solve waits for: about half of their time outside ICM is memory allocation
  (callgrind, ft6 depth 1). Less of it would speed up the CPU path too.
- ICM of the end states on the device: 9 % of ft9 depth 2's CPU time, 37 % of the part that stays on the CPU.
- The transfers: half of the device's time with 9 players. Pinned staging memory, or not sending the equities no search reads (seats after
  the last player in the pot: about a quarter), would shorten it.
- `min_hands` is a rule from one kind of card, not a measurement of the machine; `theta tune` measures the class with the rule in place.
- Postflop payoffs, spots and hand reviews that use FGS simulate on the CPU (they have no preflop device argument).

## Independent review

2026-12-24, by a session that did not write the branch; commit reviewed 9c09b18e, then with `theta-preflop-mc-gpu-fixes` c0a206048 merged in, later its reviewed tip e629906e.
Machine: 4 cores of a cloud Linux box, Mesa lavapipe 25.2.8 as the Vulkan device. No CUDA run and no pod: the CubeCL kernels did not change.

**Findings, each fixed in its own commit with a test that failed before** (6 is a hardening, its test is of the new helper):

1. *A driver with other arithmetic gave wrong values in silence.* The exclusive-or keeps a compiler from reordering sums; nothing
   promises that a driver nobody tried rounds and orders as the kernels need, and nothing checked. The shader built by a compiler that
   may reorder (`-ffast-math`) was off by 3.1e-4 of the prizes. Now a device solves 33 hands of 4 players against the CPU before its
   first solve and is refused over 1e-11 of the prizes.
2. *Metal could fuse the threshold averages*, the fault run 1 found on NVIDIA's Vulkan driver and fixed for CubeCL only: Metal may contract
   a product into the sum with fast math off (`gpu_split_sums.metal` switches it off for that reason). Fused, 8 % of the averages move by a last
   bit and about 1 threshold in 15,000 rounds another way in some round. The Mac's log of the unfixed shader shows Metal
   fusing products: its gaps on the seven trees of the tests are those of the C++ build with products fused, digit for digit, not those of the build without.
3. *Batches were 256 MB whatever the device.* Where a buffer may have 128 MB (WebGPU's default, lavapipe) the first full batch of a deep
   solve failed and the CPU did the rest. Now they fit the device's largest buffer.
4. *Tiny prizes were wrong in silence in double-float*: off by 1e-5 of the prizes at a pool of 1e-38, by tenths at 1e-42. Pools outside 1e-25 to 1e30 stay on the
   CPU, with the reason.
5. *`theta nash` could not name the device* (only `THETA_DEVICE` or `theta call`): `--device`.
6. *The shared Vulkan device now asks for f64*: a driver that lists it and refuses it would have cost postflop its GPU too. It then gets the
   plain device it had before.

**What holds.** A reference written from the definition of the game (`fgs/gpu/reference.rs`) gives the CPU solver's values (2 to 6 players, within
1e-10). Made-up hands of 2 to 10 players with arbitrary end equities and forced thresholds, and random tournament trees (2 to 10
players, depths to 6, the three ante types, blinds going up, stacks from under a blind to 400bb, flat, satellite, tiny and huge prizes, bounties):
f64 on lavapipe gives the CPU's bits on every one; double-float and the Metal source are within 2e-13 of the first prize on 136 trees. The dumps in
`raw/run3` and `raw/run5` were compared again: CUDA f64 has the CPU's bits on all of their trees. The Metal host code type-checks for macOS.

**Busts and short blinds** (`busts_and_short_blinds_match_the_cpu`, every future hand compared by itself to depth 2; run once to depth 3 as well): the big blind, the small blind or the
button busts, a dead small blind, 4 players become 3 and 3 become 2, blinds shorter than the blind or than the ante, dead and moving button, regular ante 0.125bb and
both orders of a BB ante of 1bb from the stack. The same bits in f64, double-float and the Metal source within the bar; the test also checks that each case came up.

**`theta-fgs-postflop-seating`** (d291e2a5: blinds swap when two players are left with a moving button; players all-in from a blind or the ante never fold in future hands).
The GPU needs no change for it: both rules are in `ThresholdSolver::new` and in the end states, which the CPU works out for the device too. On a trial merge every
FGS test passes, the device against the CPU included, with forced pushes. The merge conflicts in `docs/reference/solver.md` and the golden `ops_json.txt`.

**A limit, now in the docs.** Where candidates tie but for rounding (end equities of 0, 1 and 2 only), double-float may take another threshold than f64, and other
players' values then differ by tenths of a prize. Seen on made-up hands only; the CPU's own choice there is rounding too.

**Planted bugs**, one at a time, on the review's code: 17 of 19 caught. The CubeCL kernel's half rounding and its least push of one class were caught
by the new tests only. The two not caught change nothing that is read or promised: a forced push for the last seat (nobody reads it), and which of
two exactly equal candidates double-float takes.

**The rest of the brief, by reading and by the tests named.** Workgroups of 64, counts under 65,535 per dimension, 32-bit indices with room (a batch has at
most 64 million words). An error or a panic of the runtime becomes `gpu_failure` and the CPU goes on (`a_failing_device_leaves_the_rest_to_the_cpu`);
losing a real device was not tried. A stop is looked at per hand; up to two batches on the device are waited for. Two solves in one process take turns
on the device, one depth at a time. `auto` without a tuning file is the CPU; tune's race interleaves both, needs the larger of 5 % and twice the noise, and gives ties
to the CPU. The solve cache keys the `device` argument (not `THETA_DEVICE`, as for every operation). Postflop's CubeCL kernels on the device that
asks for f64: the same limits, all their tests pass.

**Merges.** After the ten branches ready on 2026-12-24 and before `theta-fgs-auto-depth` (29279339d): two files conflict. `runpod.sh` (from the Monte
Carlo branch): keep both sides, `PATCH_B64` from the environment, `BUNDLE=""`, and `logs_raw` with the key on stdin. The golden `ops_json.txt`: take either
side and record it again (`GOLDEN_UPDATE=1 cargo test -p theta-cli --test golden_cli`); both descriptions are then in it, and `operations.md` merges by itself.
On that merge the automatic depth is the same on both devices, for 3, 4 and 5 players and both engines, with the same EVs.

**Tests run** (fast-test profile): the whole workspace on the final merge, 1,804 of 1,804 (golden_cli, golden_api with sqlite3); with `gpu-cubecl` on lavapipe the FGS and preflop
Monte Carlo kernels (38), postflop's CubeCL kernels (30), theta-api's `fgs_gpu` and `preflop_mc_gpu`, tune's race; clippy on the changed
crates, check-arch, check-docs, secret-scan, path-scan. The commits after that run touch two test files, the C++ harness (a Mac session's fix: it did not
compile with Apple's headers) and texts; the tests they concern ran again. **Not run**: anything on a Mac, DX12 or a real card since the review's changes (the check at the
start has only run on lavapipe and on the Metal source as C++, with noise a hundred times a device's own error added), public CI, the full suite of the
trial merge.

## Second reading: the reviewer's code

2026-12-24, by the session that wrote the branch. **Who read what**: the kernels, the host and the tests to 9c09b18e were read by the reviewer
(above); the reviewer's own commits after it, to ba55a036c, by this session, without what came in with `theta-preflop-mc-gpu-fixes` (read elsewhere);
this session's fixes below (c2f7a26e) by nobody else yet. Machine: the same kind of cloud box, lavapipe; no pod, no Mac, no card.

**Found and fixed**, each with a test that fails without it:

1. *The start-up check passed a device with fused averages*, the one fault a real driver (NVIDIA's Vulkan) has had here. The Metal source with either product
   fused passed the 33 hands. The check now also runs one round whose weights put an average on a half (36 rounded product by product, 35 with either fused);
   both devices are off by 4.7e-4 of the prizes there and refused.
2. *Any error during the check refused the device until the program ended*, also a passing one (memory another program holds). Only wrong
   arithmetic does now; an error goes to the caller and the next solve tries again.
3. *The f64 fall-back did not reach FGS.* A device made without f64 after the driver refused it still said it had f64, because CubeCL
   reports what the adapter lists: FGS would have taken the f64 kernels and never double-float. `DeviceInfo::f64` now says what was granted.
   Tested on the parts (the request, the choice of the format); no driver here refuses it.
4. *The refusal could say "off by 0.0"* for values that are no numbers or missing. It now says which values and how many.

**Right as it was**: the averages in `fgs.metal`, batches under the device's largest buffer (at least one group of 32 hands is always sent, 4.4 MB for 10 players; the 92 MB
table has to fit too), `theta nash --device` (`both` is not offered: FGS has no such split). The pool range is right for devices that
flush subnormal numbers to zero, which the first test did not do: a gap of 1.3e-12 of the prizes at 1e-25, 1.1e-10 at 1e-27, 9.3e-15 at 1e30 (now a test).
Each of these fixes was taken out once: its test failed.

**Can the check refuse a good device?** Not for rounding: the 33 hands hold with noise of 1e-13 (8 seeds), and the round of the averages uses only f32 products and
one sum, rounded to nearest. **Can it pass a bad one?** One whose fault shows only for other numbers of players, in long solves or in rare values, yes: it is a test of the
arithmetic, not of the card. **Cost**, once per program, at its first FGS solve on the device: 0.35 s with f64 and 2.0 s with double-float on lavapipe
(fast-test build), with the kernels compiled and the table uploaded in that time, which the first solve needs anyway. Not timed on a card or a Mac.

**`theta-fgs-postflop-seating`** (d291e2a5): confirmed, nothing to do on the GPU. By reading, both rules act in `ThresholdSolver::new` and in the settling of a hand,
on the CPU for both devices. On a trial merge with c2f7a26e all 29 FGS tests pass, among them every hand of trees with all-in antes and blinds and with three
players becoming two under a moving button, with the CPU's bits in f64. Conflicts: `docs/reference/solver.md` and the golden `ops_json.txt`.

**Tests run** on the fixed code: FGS kernels (18) and the shared device (3) on lavapipe, in both number formats, and on the Metal source as C++; theta-api's `fgs_gpu` (3)
and `preflop_mc_gpu` (11) on lavapipe; the FGS, device, tune, help and golden tests of theta-api, theta-cli and theta-runtime in the default build; postflop's CubeCL kernels on
the shared device; clippy for Linux and, as a type check, macOS; check_unsafe, check-arch, check-docs, path-scan, secret-scan. Not the whole workspace.

**Owed**: the kernel tests on a Mac (`fgs.metal` is unchanged since ba55a036c, the check around it is not) and on a real card.

## Third reading: the start-up check

2026-12-24, by the independent reviewer: c2f7a26e read whole, 47e53401's texts too. **Who read what** now: everything to 9c09b18e and c2f7a26e by the reviewer, the
reviewer's commits to ba55a036c by the author, the two small commits below by nobody else yet. lavapipe 25.2.8, no pod, no Mac.

**The four fixes hold.** Each was taken out: its test failed. The author planted the fused averages in the Metal source only; planted in the CubeCL kernel (one rounding, through f64) either
product is refused too, off by 4.7e-4, while `cubecl_matches_the_cpu` and `whole_trees_match_the_cpu` pass with it. (`fma` in WGSL is no such plant: lavapipe does not fuse it.)
The f64 a device was granted is tested in its parts, not on a driver that refuses it.

**A card that fails every time** is not hidden: with the check made to fail, every answer says so (`run.fgs.device_note`: "solved on the CPU: out of memory"), and
`gpu_only` is an error with the reason. It costs a check per solve that asks for the GPU.

**Found and fixed**:

1. *The new test of the prize range could not run with clang*: `-mdaz-ftz` is GCC's, and the test fails, not skips, when the harness does not compile, so public CI's
   Intel Mac would have been red. The harness sets the CPU's flags itself now; the same gaps with g++ 13 and clang 18.
2. *A failing card was checked twice per solve* with device warnings on (the default): the decision asked for the device again after it had failed, which cost nothing
   while the first failure was remembered. Now it asks once (`a_decision_looks_for_the_device_once`).

**Tests run**: FGS on lavapipe, in both formats, and on the Metal source as C++ (19), theta-api's `fgs_gpu` (3) and `preflop_mc_gpu` (11) on lavapipe; in the default build the
FGS and device tests of theta-preflop and theta-runtime (34) and theta-api's `fgs_gpu`, `fgs_depth` and `device` (13); a type check for macOS; pre-ci with clippy. Not the whole
workspace again (last on 5cccb7b5). **Owed**: the kernel tests on a Mac and on a real card, where the start-up check has not run.

## Cost and raw data

Three RTX 4090 pods, $0.25, $0.62 and $0.13 (`results/gpu_cloud/ledger.tsv`; 9 of the second one's 42 minutes went to a slow package mirror). `raw/README.md` says
which rows count. To repeat a session: `scripts/gpu-cloud/bench_fgs_gpu.sh` (its header has the commands).
