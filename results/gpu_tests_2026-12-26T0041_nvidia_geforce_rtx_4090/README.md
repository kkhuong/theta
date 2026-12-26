# An RTX 4090 on CUDA and Vulkan: suites, 16-bit trees, theta tune, memory (2026-12-25 and 26)

Two rented sessions on one kind of card, beside a Ryzen 9 7950X (32 threads): the first is `results/gpu_tests_2026-12-25T2346_nvidia_geforce_rtx_4090` ($0.401), the second is this folder ($0.875). Run by `scripts/gpu-cloud/nvidia_1225_session.sh` on
the public mirror's commit 25388c2db. Postflop spots have no ante; FGS spots have a BB ante of 1 bb, posted first, from the stack.

**Left out here:** the two folders of raw 16-bit codes (29 MB), which the test of the codes was made right with. What they showed is in `results/sixteen_bit_reduced_2026-12-25/README.md`.

## Suites

| | CUDA | Vulkan |
|---|---|---|
| 3-way nodelocks | 5 of 5 | 3 of 3 |
| Preflop Monte Carlo nodelocks | 8 of 8 | - |
| Nodelocks through the API | 5 of 5 | - |
| Saved files opened and solved on | 20 of 20 | 2 of 2 |
| 2-way kernel | 32 of 33 | - |
| 16-bit codes are the CPU's (second session) | exact | **failed as written then**: the driver divides inexactly |
| Eight random 16-bit turns report their true exploitability | yes, within 2.30e-6 % | yes, within 2.25e-6 % |

The one failure of the first session was the same codes test, before it knew how CUDA fuses its products. For NVIDIA's Vulkan the test has a looser rule since (9fa975367); that rule was checked against the numbers of this session, not run on the card.

A compact flop too big for the kernel was refused with the reason ("the tree is too big for the GPU's 32-bit indices").

The first session made no program: its build step could not start. So everything timed is the second one's.

## Reduced against full 16-bit trees

In `results/sixteen_bit_reduced_2026-12-25/README.md`, section 3. In short: up to 1.31 times faster on CUDA; four cases are 6 to 15 % slower; most flops were **not measured** (out of time).

## What `auto` chose after `theta tune`, against timed solves

`e_choices.txt`. Right: the fastest path, or within a few percent of it ("even").

| Profile | Took | Right | Even | Wrong | Time lost where wrong |
|---|---|---|---|---|---|
| quick | 25 s | 19 | 9 | 13 | 26.7 % of the best time |
| default | 568 s | 27 | 9 | 5 | 18.2 % |

The five after the default profile:

| Solve | `auto` took | Best | |
|---|---|---|---|
| FGS, 6 players, depth 3 | CPU 4,544 ms | GPU 3,012 ms | 1.51x: the GPU's race had failed for want of memory (below) |
| FGS, 9 players, depth 2 | CPU 9,158 ms | GPU 6,424 ms | 1.43x: the same |
| 2-way flop of one suit, 16 bits | CPU 826 ms | GPU 597 ms | 1.38x: known, left |
| 2-way flop, 16 bits | CPU 2,210 ms | GPU 1,694 ms | 1.30x: known, left |
| 3-way river, nodelocked | | | 1.16x, 67 ms: known, left |

"Known, left": no class is raced for them, as the solves are short.

**The FGS races failed**: "out of device memory allocating 161480704 bytes" and "93323264 bytes", on a card with 24 GB. Memory that earlier solves had used was not given back. The answers then said the CPU was "measured fastest", which was false. Both are mended on the branch theta-tune-picks
(`results/gpu_memory_2026-12-26` there), and both races choose the GPU on a 4090 since (`results/gpu_tests_2026-12-26T0551_nvidia_geforce_rtx_4090`).

## Memory of one solve

| Solve | Storage | The estimate's tree, MB | The card's peak, MB | The program's peak in the computer's memory, MB |
|---|---|---|---|---|
| turn | 32 bits | 161 | 463 | 488 |
| turn | 16 bits | 144 | 447 | 584 |
| turn | compact | 132 | 434 | 498 |
| rainbow flop | 32 bits | 2,578 | 4,039 | 3,245 |
| rainbow flop | 16 bits | 1,416 | 2,972 | **7,268** |
| rainbow flop | compact | 536 | 1,271 | 2,813 |
| two-tone flop | 32 bits | 1,610 | 2,609 | 2,192 |
| two-tone flop | 16 bits | 909 | 1,250 | **4,730** |
| two-tone flop | compact | 380 | 765 | 1,983 |

(MB: millions of bytes.) **Open:** a 16-bit flop on the GPU takes 7.3 GB of the computer's memory for a tree of 1.4 GB, more than twice what the 32-bit one takes. Not looked into: it costs memory, not time.

## Not run

Windows; a card other than the 4090; the whole workspace.
