# Preflop kernels: no launch without a proof that every index is inside its buffer (2026-12-24)

CubeCL's "checked" launch checks nothing on CUDA and on SPIR-V ([measured](../no_wgsl_2026-12-24/README.md)): an index past a buffer would write into its neighbour
without an error. 2-way postflop plans were already proven on the CPU before a launch; the two preflop kernels, Monte Carlo (`preflop.mc`) and
FGS (`preflop.fgs`), were not. **Now both are, before every launch, on every runtime** (CUDA, Vulkan, DX12, CubeCL's Metal, native Metal). A plan or batch that
fails is not launched: the CPU solves, and the answer says why; under `gpu_only` it is an error.

**No wrong index was found**, in either kernel, by the proofs, by a sanitizer or by the guard words. The answers are the same bits as before.

Branch `theta-preflop-kernel-bounds`, on a merge of `theta-gpu-build-goldens-2` e185742cc with `theta-fgs-gpu` 062ec50b.

## How a launch is made now

A backend cannot launch with the plan's own numbers any more. It needs a `Fits`, and only the proof makes one (`mc_gpu/bounds.rs`, `fgs/gpu/bounds.rs`):

1. **What is uploaded**: the tables of a Monte Carlo plan are checked in the call that uploads them, and their sizes stay with the uploaded buffers; an FGS batch is checked in the
   call that uploads it.
2. **What changes per launch**: deals, log capacity, snapshot, rounds. A Monte Carlo plan changed after its upload (its fields are public) is refused; before, only its serial was compared.
3. **The buffers as they were really made**: each one's length against what the kernel reads and writes.

**Second barrier**: 64 marked words behind every buffer a kernel writes, compared after the launch (`theta_runtime::gpu_fault::GUARD`). It is cheap, so it is always on. It catches writes a little past
the end only, never reads.

## Every index, and what bounds it

Read from the kernels themselves; the two sources of each kernel (CubeCL, Metal) form the same ones. The full tables are at the top of the two `bounds.rs`; in short:

| kernel | index | bounded by |
|---|---|---|
| Monte Carlo | nodes, children, end lists, equities, regrets, exploration | `Plan::check`: children after their parent and inside, offsets with their lengths, order lists below the player count |
| | hand combos | drawn below 1326 by construction; cards < 52 and classes < 169 checked |
| | evaluator's hash offsets and table | **new**: `hashoff[k] >> 18 == k` for all 64, so the index has 17 bits for any hand; the flush index by its constants |
| | EVs, log | **new**: `deals * seats` and `capacity * stride` within 32 bits; the kernel tests `deal` and `slot` first |
| | the log's counter | **new**: cannot wrap: deals x the most updates one deal can make, worked out from the tree |
| | per-thread arrays | **new**: the layout is asserted at compile time, and a test holds both sources to it |
| FGS | index table (calls, overcalls, outcome orders, searches) | **new**: every entry checked for the players the loops can reach; no difference goes below 0 |
| | range tables | **new**: thresholds 0 to 168; rows by compile-time asserts |
| | end equities | **new**: the largest number of one, two and three players all-in is `size - 1` |
| | thresholds, averages, answers, list, counters, values | **new**: sizes of the batch, all products within 32 bits, a counter per round and search |
| | threads past the last element | both kernels test the position first; run 64 to 127 threads past the end under the sanitizer |

**Values a kernel computes and then indexes with:**

- **FGS thresholds, proven and clamped.** Nothing is read back between rounds (that would wait for the device 50 to 200 times per batch). Instead: the first thresholds are checked; a
  search only ever answers a threshold it tried, 0 to 168, whatever it compares; and the average that becomes the next threshold is **clamped to 168 in the kernel** (one integer `min`, in both
  sources). The proof also follows the largest possible average through the rounds with every operation rounded up, and shows that the clamp never changes a right answer.
- **FGS's list of hands, proven**: the kernel wrote its own hand numbers there, and reads only as many as it counted.
- **Monte Carlo's log slot and stack frame**: tested in the kernel before use (as before).
- **Everything else it draws** (combos, cards, actions, outcomes): proven from how it is computed.

`icm_probe` (the ICM benchmark kernel, only called by an example) now checks its sizes too.

## Broken plans

One per kind of index, each refused with its reason: 25 Monte Carlo plans, 15 changed launches or stale plans and 12 short buffers; 21 FGS batches, 5 sets of round weights and 9 short buffers. Two checks that this is no
formality:

- **The refused ones really go outside.** The Metal sources, compiled as C++ with the address sanitizer and buffers of exactly the proven length, were run on the broken plans without the
  proof. 14 of the 25 and 7 of the 21 end in a sanitizer error; the others stop at a size, would loop, or land inside by luck.
- **The proof accepts nothing it should not.** For FGS with 2 to 7 players, each word of the index table was replaced by six other values; whenever a separate walk of
  the kernels' loops leaves a buffer, the proof refuses the table.

The unbroken kernels run clean under the same sanitizer: Monte Carlo with 3 to 10 players, 1 and 16 runouts, all three sampling modes; FGS with 2 to 15 players and thresholds at both ends
of their range. A device whose averages are nonsense stays inside thanks to the clamp, and leaves the tables without it.

## Same answers

`theta call nash` built before (the merge) and after, on software Vulkan (Mesa 25.2.8), answers compared byte for byte without timings ([raw](raw/), `same_bits.py`):

| kernel | cases | of them on the GPU kernel | different |
|---|---|---|---|
| Monte Carlo | 40: 2 to 9 players x chip EV, ICM, satellite, knockout, progressive bounties | 40 | 0 |
| FGS, f64 | 66: 2 to 9 players, depths 1 to 7, ICM, satellite, knockout, progressive bounties | 38 | 0 |
| FGS, double-float | 34 of the 66 (depth 2 and more) | 26 | 0 |

- Stacks 9 to 40bb, unequal. Antes in turn: none, 0.125bb from every player, a 1bb BB ante posted before the blind, a 1bb BB ante posted after it. Push/fold trees, and 2bb-open trees with 3 to 5 players
  in chip EV and ICM. Monte Carlo: 1, 8 and 16 runouts, all three sampling modes, 6,000 deals.
- The FGS cases not on the kernel are those with too few future hands for the device (under 64 of one number of players: every depth 1 up to 6 players, 2 players up to depth 5 and one case at depth 7): the CPU solved
  them before and after. 2 players therefore ran on the kernel at depth 7 only; the kernel tests cover 2 to 10 players against the CPU directly.

## Cost

| | time on the CPU | a launch or batch on a card, measured earlier |
|---|---|---|
| Monte Carlo, once per upload | 2 to 90 us (3 to 9 players; `Plan::check` alone was 1 to 24) | |
| Monte Carlo, per launch of 16,384 deals | 1 to 68 us, **all of it the snapshot check that was there before** | about 1 ms (L4, 3 players) |
| FGS, per batch | 2 us (3 players, 64 hands), 27 us (9 players, 512), 158 us (9 players, 3,072) | 270 ms (RTX 4090, 9 players, 512 hands) |

Medians of 101, 4 cloud cores, `fast-test` profile: `cargo test --profile fast-test -p theta-preflop --lib the_proof_costs -- --ignored --nocapture`. Guard words: 256 bytes per written buffer and their
comparison; read together with the results, so Monte Carlo waits for the device twice per launch instead of three times. Not timed on a card.

Whole launches before and after, release builds taking turns on software Vulkan: no difference beyond the noise. FGS, 64 hands, 50 rounds, medians of 6, ms per hand: f64 9 players 8.93 before, 8.89 after;
double-float 9 players 28.14, 28.19; 3 players 0.645, 0.643. Monte Carlo, 100,000 deals, medians of 3 runs of 3: deals per second +2 to +7 % on five spots and
-16 % on one (chip9_push_reg0125, whose runs differ by 19 % among themselves): noise of a shared machine ([raw](raw/)).

## FGS on software Vulkan with SPIR-V

Asked: does the proof rule out our index as the cause of the crash? **Yes.** Tried on a scratch merge with `theta-no-wgsl`, its refusal of the two kernels taken out:

- The crash happens on batches the proof accepts, in the first one already (2 players, 40 hands). The debugger shows the read: `ix` at index -1 (0xffffffff), then a product with 40, the number of
  hands: `ix[i * n + jj]` in `after_push`, one step below the end of its loop.
- With only that index held inside the table (`min(jj - 1, n)`), all 2,588 f64 values of that test are the CPU's bits. A thread at work that had used index -1 would now read something else and be
  wrong. So Mesa reads there in the turn after the last one, when no thread is left in the loop.
- **Those two `min`s are in the kernel now** (also for the loop around it): they change no answer (the comparison above is with them), and FGS's CubeCL kernel then runs on software Vulkan with SPIR-V. So CI
  can test it there after the merge.
- Monte Carlo with SPIR-V: 5 kernel tests and the 7 proof tests pass.
- FGS with SPIR-V: every test passes, but **the whole set in one process can run out of memory mappings**: it crashed in 2 of 10 runs. The core of the second shows the
  driver's own thread copying to address -1 (a failed `mmap`), with 65,532 mappings in the process; Linux allows 65,530 (`vm.max_map_count`). With SPIR-V this driver maps every allocation by
  itself (the same two tests peak at 19,417 mappings, with WGSL at 780), and each valuation's own thread adds a set of buffers. Not an index, and not from this branch (WGSL before: 799).
  The first crash left no core, so that it was the same is likely, not shown. **For CI after the merge**: run `fgs::gpu::reference` and `fgs::gpu::tests` as two commands, or raise the limit with
  `sudo sysctl -w vm.max_map_count=1048576`. Not known: whether a long-lived server on software Vulkan gets there; real drivers were not tried.

## Checks

- The whole CPU workspace suite: 1,834 passed, 0 failed (nextest). After it only tests changed (a comparison and four lint fixes), and those ran again.
- Software Vulkan (WGSL), `THETA_GPU_TEST=1`: both kernels' tests and the proofs' 72 passed; the shared device layer 10; the API's Monte Carlo 11, FGS 3, `golden_api` 8.
- Type-checks: macOS arm64 (Metal and CubeCL's Metal) and Windows (CubeCL), all targets.
- check-docs, check-arch, check_unsafe (196 sites, 0 problems), pre-ci, secret and path scans.

## Not checked

- **No CUDA card**, and no timing on a real one. This branch was written on the CPU and software Vulkan; the Mac's run is below.
- The guard words catch writes just past a buffer, not reads and not far writes. The proof is the barrier; they back it up.
- The proof is about the sources. A compiler or driver that turns a right index into a wrong one is outside it (that is what the guard words and the comparisons with the CPU are for).
- The third preflop kernel, `nash_gpu` (native Metal only, the enumerated engine), has host checks of its own (`bounds_checks_catch_bad_batches`) and was not touched.

## The Mac's run

Reported by the Mac session at ff811767: native Metal 54 passed, the API's tests 15 of 15, CubeCL's Metal runtime 9. Two tests were wrong for macOS and are corrected (a6c6424af, read here): a broken hash offset pointed
4 GB away, where macOS's sanitizer says nothing, and `cubecl_matches_the_cpu` asked for f64, which Apple GPUs do not have (its double-float half passes, largest gap 6.2e-13). `whole_trees_match_the_cpu` had the
same f64 mistake; corrected here, **not run on a Mac since**. No kernel and no Metal code changed after ff811767. To run it all again, in `theta/`:

    THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib -- mc_gpu fgs::gpu --test-threads 1
    THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-api --features gpu --test preflop_mc_gpu --test preflop_gpu

And CubeCL's Metal runtime (`fgs::gpu::cubecl_backend`, the guard test, and `whole_trees` are new to it):

    THETA_GPU_TEST=1 THETA_GPU_KERNEL=cubecl THETA_CUBECL_RUNTIME=metal cargo test --profile fast-test -p theta-preflop --features gpu-cubecl,gpu-cubecl-metal --lib -- cubecl fgs::gpu::reference whole_trees_match --test-threads 1

**Owed on an NVIDIA card** (no machine was rented): the same tests with CUDA, and one timing run to confirm the cost.

    THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=cuda cargo test --profile fast-test -p theta-preflop --features gpu-cubecl-cuda --lib -- mc_gpu fgs::gpu --test-threads 1

## Merging

- With `theta-no-wgsl`: its script `results/no_wgsl_2026-12-24/merge/resolve.mjs` still applies. It puts a refusal of both preflop kernels on Vulkan "until they have their proof" (`unproven_refusal` in
  the two `cubecl_backend.rs`): they have it now, so **take those two refusals out after
  the merge** (and its `.filter(|_| !cfg!(test))`), with the "FGS is refused there" notes in that branch's README and `gpu.yml`. Tried on a scratch merge: it builds and runs as above.
  3-way postflop keeps its refusal until `theta-gpu-speed-1224`'s proof lands.
- `theta-fgs-postflop-seating` and `theta-continuation-seating` do not touch these files; the thresholds they force are 0 or 168, which the proof takes. Not run together.

## Independent review (2026-12-24)

By a session that wrote none of this (session_01NocKKKu1g4mDXJZK7AT3eq), at ff811767: **ready as code**: no wrong bound, no way around the proof, no changed answer found. It took checks out of the two
`bounds.rs` one at a time; five went unnoticed, mostly because buffers are made from the lengths the proof asks for and then compared with them, so a wrong length certified itself. Done about it:

- Its four tests are in: the lengths against numbers written out by hand (both kernels), a row of overcalls to its end, the bound on a deal's log entries against every draw of the walk. Each of the five mistakes, planted again, now
  fails a test.
- A `Fits` has a private field, so that really only the proof can make one.
- FGS's start-up check refuses a device whose guard words were overwritten for good; before, the next solve tried it again.

Run again after it: theta-preflop's unit tests with the CubeCL kernels on software Vulkan 187 passed, theta-runtime 72, the API's Monte Carlo 11 and FGS 3; type-checks of both crates for both Mac targets. The kernels
themselves did not change. The two code changes were read by the same reviewer at 3ebd095f: right, branch ready.

Added after that reading: `every_written_buffer_has_its_guard_compared` (each of FGS's six written buffers, its guard changed, ends the batch with an error naming it) and the macOS corrections: tests only, and one
test helper in theta-runtime (`CubeBuf::spoil_guard`). 77 kernel and proof tests pass on software Vulkan.
