# GPU memory given back between solves, on an RTX 4090 (2026-12-26)

One rented card beside an EPYC 75F3, $0.119 for 8 minutes: `scripts/gpu-cloud/nvidia_memory_session.sh` on the mirror's commit e7b864c35 (this repository's da5b7b16d). All nine steps ok (`steps.tsv`).

**`theta tune`'s two big FGS races** ran out of the card's memory in the session before (`results/gpu_tests_2026-12-26T0041_nvidia_geforce_rtx_4090`). Now both have GPU times, agree with the CPU to the last bit and choose the GPU. (BB ante of 1 bb, posted first, from the stack.)

| | CPU | GPU | |
|---|---|---|---|
| 6 players, depth 3 | 5.50 s | 2.09 s | GPU 2.6x |
| 9 players, depth 2 | 9.47 s | 4.07 s | GPU 2.3x |

(Medians of three. The tree's building alone, not a whole solve.) After both races the process had 277 MB of the card, 92 MB of it in use.

**The memory tests** passed on CUDA and on the same card's Vulkan: buffers from 30 threads, 30 postflop solves on fresh threads and two at once with the same bits as alone, 32 FGS solves one after another.

**Not shown:** that the old code fails on this very machine; it was not run again. Nothing else was run.
