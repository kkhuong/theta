# GPU memory between solves, and a race whose GPU failed (2026-12-26)

**In short.** On CubeCL (CUDA, Vulkan) a solve's GPU memory stayed taken after the solve, once for every thread that ever solved. Now it goes back when
the solve's buffers are gone. A class whose GPU race failed was said to be "measured fastest" on the CPU; now the answer gives the GPU's error, and an
interrupted calibration that goes on races the class again. Shown on software Vulkan and on an RTX 4090, CUDA and Vulkan
(2026-12-26, commit da5b7b16d; results/gpu_tests_2026-12-26T0551_nvidia_geforce_rtx_4090 on theta-nvidia-run-1225).

## How it was found

`theta tune` on an RTX 4090 (24 GB) gave both big FGS classes to the CPU: "out of device memory allocating 161480704 bytes" (6 players, depth 3) and
"93323264 bytes" (9 players, depth 2). Neither needs a card's memory. The answers then said "CPU: measured fastest on this machine", which was false: there
was no GPU time to compare with. Timed by hand on that card, the GPU takes 3.0 s against 4.5 s, and 6.4 s against 9.2 s. (BB ante of 1 bb, posted first, from the stack.)

## Why

CubeCL 0.11.4 has a store of memory for each stream, and gives each thread a stream (up to 128). A store keeps the pages of buffers that are gone, for its own
stream only, until `memory_cleanup` is called. Theta never called it. Each connection of the website, each job and each group of hands that FGS sends to the GPU is a new thread.

CubeCL's own report of what it took from the device, software Vulkan (Mesa llvmpipe), before the change:

| | after the first solve | after the last | in use after the last | stores |
|---|---|---|---|---|
| FGS, 12 solves of 3 to 5 players, depth 2 | 123 MB | 388 MB | 93 MB | 3, then 25 |
| 2-way postflop, 18 solves, each on a thread of its own | 32 MB | 363 MB | 13 KB | 2, then 19 |
| 2-way postflop, 12 solves on one thread | 11 MB | 73 MB | 7 KB | 1 |

(MB: millions of bytes.) `memory_cleanup` then took FGS from 388 to 96 MB in 88 ms, and the 18 postflop solves from 363 to 63 MB in 5 ms.

CUDA goes through the same per-thread stores and the same call (read in its source), so this is the likely cause on the 4090. With the memory given back, both races ran
through on a 4090 (below); the old code was not run again on that card.

## What changed (`theta_runtime::cubecl_memory`)

- **After a solve** (2-way, 3-way, preflop Monte Carlo, FGS): when more than 256 MB lie free over **all** stores, those of ended threads with them, they
  go back. On a card under 8 GB the limit is a 32nd of its memory. Short solves stay under it and reuse their pages.
- **Before a solve** that needs more than that limit: every free page goes back first. How much the card has left is not asked: CubeCL does not say it on every
  backend. FGS does this before every solve and preflop Monte Carlo whenever it uploads a new tree, as their need is not known yet.
- **Preflop Monte Carlo** gives back at the end of every sampling. Its tables stay on the card with the thread that sampled, as before, until that thread ends or samples another tree.
- **No memory for the set-up**: every free page goes back and it is tried once more; then the CPU solves, with the second error as the reason. For FGS and preflop Monte Carlo
  this holds for every batch, not only the set-up.
- **FGS keeps to one stream**, whichever thread sends a group of hands, so later groups reuse the pages of earlier ones.
- A 3-way set-up on CUDA now reads a word of each big buffer, as the 2-way one does: CUDA tells of a missing buffer only to who reads it.
- Buffers that something holds are never given back: a solve on another thread, or one that is finished and kept.
- **Native Metal** (the Mac's own kernels) does not use these stores and is not changed.

## The false "measured fastest"

- The answer's note: "CPU: the GPU failed when it was measured here: (the GPU's error) (`theta tune` measures it again; (the class))". Files written before this change are read
  the same way for FGS, preflop Monte Carlo and push/fold, whose entries had the error already.
- The class does not count as measured, so a calibration that goes on after an interruption races it again. A whole `theta tune` always did.
- Found by the new test: a run in the middle of a 2-way or 3-way race that fell back to the CPU had its time counted as the GPU's. It now ends the GPU's race.

## Tests

- `cubecl_memory::tests`: 30 threads, the limit, a buffer that is held keeps its words, the second try.
- `gpu_cubecl_solves_on_fresh_threads_give_their_memory_back`: 30 solves on fresh threads, 2-way and 3-way, stay under the limit; then two solves at once, one giving everything back
  after each solve: the same bits as alone. With the giving back switched off it fails after the eighth solve (312 MB).
- `solves_after_solves_take_no_more_memory`: 32 FGS solves; no new streams, the same bits.
- `a_sampling_gives_its_memory_back_before_its_thread_ends`: preflop Monte Carlo, after a good and after a failed sampling.
- `a_failing_device_leaves_the_rest_to_the_cpu`: no memory once is no failure, twice is one.
- `a_failed_race_is_said_as_one`, `a_class_whose_gpu_failed_is_raced_again`, `a_gpu_that_fails_is_no_slower_gpu`.

## Open

- NVIDIA, done: `scripts/gpu-cloud/nvidia_memory_session.sh` passed all its steps on an RTX 4090 beside an EPYC 75F3; `theta tune`'s two FGS races have GPU times
  now and choose the GPU (6 players, depth 3: 2.09 s against 5.50 s on the CPU; 9 players, depth 2: 4.07 s against 9.47 s; BB ante of 1 bb, posted first, from the
  stack), with 277 MB taken from the card after them, 92 MB of it in use.
- Known small losses of `auto` on the 4090, left as they are: a 2-way flop in 16-bit storage (the CPU is taken where the GPU is 1.3 to 1.4 times faster, on solves of 0.6 to 2.2 s) and a
  small nodelocked 3-way river (1.16 times, on 67 ms).
