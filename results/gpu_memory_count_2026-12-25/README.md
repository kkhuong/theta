# What a GPU run needs, counted for the kernel that will run it (2026-12-25)

Branch `theta-gpu-memory-count`, on theta-nvidia-1225 (590593b74).

## The fault, on an M3 Pro

`compact` was made for trees that fit nowhere else, and the check refused them on the GPU:

| 2-way flop, `compact` | the check asked | the run's peak |
|---|---|---|
| 40bb KhTh4c, 2 bet sizes, 2 bets a street | 10.0 GB | 1.7 GB (the CPU: 0.85) |
| 100bb Kh7d2c, 2 bet sizes, 2 bets a street | 26.5 GB | 3.9 GB |
| 100bb Kh7d2c, 2 bet sizes, 3 bets a street | 42.4 GB | 5.5 GB |

In 32 bits the check was too high as well: 1.8 GB held where it had counted 2.5, 2.8 where it had counted 4.0.

## What this touches (written before the code)

**Two kernels on a Mac, one elsewhere, and they do not need the same.** The breadth-first kernel keeps the current strategy (4 bytes an entry), a
value row for every node and reaches for most of them. The subtree kernels (native Metal's and CubeCL's) keep a value row for each piece of
the cut only, some thousands, whatever the tree. The check counted the breadth-first rows in every case, although `GpuRun::start` turns to the subtree
kernel by itself where those do not fit: it refused runs for memory that would never have been asked for.

| place | what it did | what could go wrong when it changes |
|---|---|---|
| `gpu_kernel::GpuRun::start` | the faster kernel; the subtree one where the other's rows are over half of the available memory | the estimate must expect the kernel that then runs: one function (`gpu_need::breadth_first_faster`) and one rule (`gpu_need::metal`) for both |
| the fall back from one kernel to the other | no second look at the memory | a kernel that started for another reason could pass the limit: each is held to what is left (`start_within`) |
| the cut (`subtree_plan::tiers`) | chose the fastest cut, so the number of value rows was known only after the plan | no bound before the tree is built: the cut now keeps to twice the rows of the coarsest one, or 4,096 (21 MB at the widest ranges), counted with the tree (`TreeCount::slots`) |
| copies of the rows | none on Metal where the game's allocation can be lent, which shows only once the tree is built; CubeCL always copies | the count is of copies, the kernel's own check at the start of what it really does |
| NVIDIA and Vulkan (CubeCL) | 1.5x the tree, the breadth-first rows in the other storages; the card's own memory is not looked at | unchanged here: several host copies live at once and the allocator's pages are as large as the largest buffer, so its count waits for a measurement on a card |
| exact bunching on a Mac | the breadth-first count, without the matrices' own copies | counted twice more: the list and the buffer made from it |
| the CPU and the GPU together | the full tree and a half | unchanged, and can be too low: they need tables and value rows as the GPU alone does |
| reports with a GPU worker, player models on the GPU | 1.5x the tree, plus the locks | on a Mac at least the number a solve is held to; against a player model the full tree's, since its nodelocks can build a reduced one in full |
| `estimate_only` | the CPU's tree only | an estimate that says it fits, then a refusal: the estimate has the GPU's number too (`estimate.gpu`) |
| classes of `theta tune` | unchanged keys (by the f32 tree's size) | more trees reach the GPU: see the end |

**One choice of the kernel.** The count chooses it, and the run starts on that one or steps down to the smaller, never up.

**Never less than it holds**: `Lens::bound` is held to every length of real plans over spots, storages, suit symmetry and the number of GPU cores
(`a_plan_is_never_larger_than_counted`), and on a Mac to the buffers both kernels make (`the_metal_kernels_hold_no_more_than_counted`).

## What it says now

Two sets of runs on an M3 Pro, 2026-12-25, all on the subtree kernel, in MB; the higher peak of each tree (`the_count_covers_what_a_mac_held` holds the count to
them). (The first set is from a tool that may write MiB as MB; its CPU runs are 9 to 23 over their estimates read as MB, and
5 % over read as MiB. The test takes every peak as MiB, the larger reading: all are covered.)

| 2-way flop | storage | the tree | the check until now | the count now | the run's peak |
|---|---|---|---|---|---|
| 40bb KhTh4c, 2 sizes, cap 2 | compact | 844 | 10,005 | 2,562 | 1,684 |
| 40bb Kh7d2c, 2 sizes, cap 2 | compact | 1,362 | 16,449 | 4,102 | 2,679 |
| 100bb Kh7d2c, 1 size, cap 2 | compact | 444 | 5,006 | 1,438 | 1,243 |
| 100bb Kh7d2c, 1 size, cap 3 | compact | 684 | 8,045 | 2,179 | 1,367 |
| 100bb Kh7d2c, 2 sizes, cap 2 | compact | 2,200 | 26,531 | 6,440 | 3,934 |
| 100bb Kh7d2c, 2 sizes, cap 3 | compact | 3,474 | 42,432 | 10,178 | 5,827 |
| 100bb Kh7d2c, 1 size, cap 2 | 16 bits | 1,324 | | 3,196 | 4,097, before the change |
| 100bb Kh7d2c, 1 size, cap 3 | 16 bits | 2,098 | | 5,004 | 6,448, before the change |
| 40bb KhTh4c, 2 sizes, cap 2 | 16 bits | 2,628 | | 6,125 | 7,901, before the change |
| 100bb Kh7d2c, 1 size, cap 2 | no sums | 1,307 | | 3,177 | 1,698 |
| 100bb Kh7d2c, 1 size, cap 3 | no sums | 2,073 | | 4,973 | 2,684 |
| 40bb KhTh4c, 2 sizes, cap 2 | no sums | 2,597 | | 6,089 | 3,314 |
| 40bb Kh7d2c, 2 sizes, cap 2 | no sums | 4,275 | | 9,962 | 5,129 |
| 100bb Kh7d2c, 1 size, cap 2 | 32 bits | 2,486 | 3,729 | 3,494 | 1,924 |
| 100bb Kh7d2c, 1 size, cap 3 | 32 bits | 3,968 | 5,952 | 5,471 | 2,845 |
| 40bb KhTh4c, 2 sizes, cap 2 | 32 bits | 4,988 | 7,482 | 6,698 | 3,160 |

- **`compact`, no sums and 16 bits: safe, not sharp.** The rows are counted twice, in the tree and as a copy. For `compact` that is still a fourth of the old number.
- **32 bits: the rows lent, and a tenth on top.** The kernel works on the game's own rows. A tree of more than 2^32 entries (regrets and sums of about 17 GB each)
  has them in several blocks, which cannot be lent: it is counted with the copy (`gpu_need::lendable`, which `gpu::shareable` asks too). A row replaced on its own is rare
  and shows only once the tree is built: the start holds the run to the limit as copied, and the CPU solves, with the reason, where that is too much.
- **Footprints are too low in 32 bits**: rows lent to Metal that only the GPU writes are hardly in them (a test of 1 GB: 0.06 GB more footprint, 1.1 GB more memory in
  use). By the whole machine's memory the 100bb flop with 1 size and cap 2 took 3.05 to 3.09 GB in 32 bits, 1.22 to 1.26 `compact`. The count must not go down because
  of a footprint.
- **Exact bunching** (32 bits) is counted with the rows lent as well, and its matrices twice. A turn of 219 MB with ranges of half of all hands: 829 MB, where the tree and a half
  said 329 (the bunching's own tables come on top of both). The difference is the matrices (121), the driver (70), the kernel's value rows and the tables, which it does hold.
- **None of these trees is counted higher than before**, so what ran on the GPU inside a memory limit still does (the same test).
- **16 bits**: these peaks (4.1 to 4.5 GB of the machine's memory for the first) are from before this branch's last change. The kernel gathered all rows in two lists on
  the host, copied them into its buffers and dropped them, and the allocator kept the memory. They are now gathered straight into the buffers.
  CubeCL's kernel does the same through such lists (16 bits here, the 8-bit rows of `compact` in their own way): noted for its own commit.
- **The peak is at the start**, while the buffers are filled: the flattened tree and the tables they are filled from are still there, and are counted.

## What changes for `theta tune`

- On a Mac a 2-way race is held to `estimate.gpu` where it was held to 1.5x the full tree (elsewhere it still is): more of the big flops are raced, the compact ones above all. The CPU and the GPU on one solve keep 1.5x; 3-way races are as they were.
- The class keys do not change, so a file stays valid. A class that was skipped for memory is measured by the next `theta tune` that has it.
- `auto` now reaches the GPU on compact trees where a race said so; until now the check refused them first.

## To measure on a Mac

`node results/gpu_memory_count_2026-12-25/measure.mjs target/release/theta` prints the count and the peak of ten trees in four storages, and of a river and a turn with marginal and exact bunching.
