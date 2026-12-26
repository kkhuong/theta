# CPU or GPU: the reasons, every combination, and how to decide

The tables a person reads first are in the [README](../README.md#cpu-or-gpu-what-runs-where-and-which-is-faster). They and the grid below are written
from [devices.json](devices.json) and `theta_runtime::tuning_plan` by `THETA_UPDATE_DEVICES=1 cargo test -p theta-runtime --test device_table`; the same
test, without the variable, fails when a table is out of date, a class `auto` can meet has no row, or a number has no source. The measurements
are in [results/device_choice_2026-12-25](../results/device_choice_2026-12-25/README.md).

## On purpose not on a GPU

- **`separable` bunching** (2-way): `marginal` is close to it and 4 times faster, and runs on every GPU; `exact` does too.
- **Pio's algorithms and `theta-upi`**: they reproduce Pio's own numbers, step by step.
- **HRC mode, preflop**: it reproduces HRC's numbers to the last bit; a GPU's sums end in other last bits.
- **Nodelocks in 16-bit storage, and on `compact` rivers**: a locked decision's rows must stay exact, and 16-bit and 8-bit rows are rounded again at
  every update. The same on the CPU.
- **A hand that blocks nearly all of the other range** (under 0.1 % left at the root): the GPU keeps showdown sums in 32 bits and can lose what is left. The
  spot is refused before it starts.
- **FGS at depth 1, and small batches at any depth**: a launch costs a GPU the same for a few hands as for hundreds.
- **Fictitious play on raise trees** (the enumerated engine's default): the GPU runs it when asked by name, `auto` never does. Its last bits can break
  a near tie the other way, and then the strategy differs.
- **Final readouts** (EV, EQ, EQR, WHY, the reported accuracy): the CPU's 64-bit walk over the solved strategy, whichever device solved.
- **Software GPUs** (Mesa's, WARP, a virtual machine's): never timed, never chosen. They run on the same CPU.

Everything else a table marks "not built yet" is open, not decided against.

## Rules of `auto`

1. A refusal by the kernel comes first, with its reason.
2. Then this machine's measurement of the solve's **class**: path, players, street, size of the tree, payoff, bunching, storage, nodelocks.
   The GPU's win on a smaller tree of the same class carries to a bigger one on NVIDIA and Vulkan, as a GPU gains with the size; the CPU's only where no default says GPU.
   On a Mac no postflop win of the GPU, alone or shared with the CPU, carries up: an M3 Pro's GPU falls behind as trees grow (1.3x the CPU's time on small flops, 2.1 to 2.2x at 100bb).
   There the bigger tree is the CPU's unless it was timed itself. Exact bunching is the exception: its win still carries. So do preflop's.
   The size is the tree's own: the same on every system and with any number of threads.
3. Not timed here: the CPU, and the note says so in a sentence, with what times it and the class. Three stated defaults: nodelocks go by the same tree without them; so does
   `marginal` bunching; on NVIDIA (CUDA) a 3-way solve goes to the GPU from 3,000 decisions, and from 600 after the first 3-way solve of a run
   (the first GPU solve also builds the kernels). The background measurement then runs, if the default profile has the class.
4. A GPU that failed in its race (no memory, a lost device) is not a slower GPU: the CPU solves, the note gives the error, and `theta tune` races the class again.
5. A race at the size of the solve itself always goes before one on a smaller tree, the open tree's before a nodelocked smaller one's too.

### Fixed rules that stay

| Rule | Why it is not measured |
|---|---|
| What a kernel cannot do, or must not (above), runs on the CPU | nothing to race |
| Not timed: 3-way on NVIDIA by decisions (600 and 3,000) | a default until `theta tune` has run, from two cards; the machine's own race goes before it |
| `THETA_TUNE=off`: the CPU, but the GPU for exact bunching without nodelocks on a Mac | the measurements are switched off; the race it stands on is 2.2 to 2.4x |
| The GPU must win by 5 %, or twice the noise | under that a race can fall either way the next day |
| 3-way sizes at 600 and 3,000 decisions, 2-way ones at 64 MB and 1 GB | where one size ends and the next begins; each has its own race |
| Which Metal kernel runs (`gpu_kernel::MIN_BREADTH_FIRST_RIVER_NODES`), the hands an FGS batch needs (64 a CPU thread), how dense a preflop flush must be (`nash_gpu::GPU_MIN_WORK`), the two threads of a report's GPU worker, the four threads and two flops a shared report needs | inside the GPU's path: the race times the path with them in |
| Not timed: 3-way on Metal and Vulkan is the CPU's | whole 3-way solves were timed on NVIDIA only when the default was set |
| Not timed: a report uses CPU workers only | sharing it with a GPU worker is a race of its own (`theta tune`) |
| The CPU and the GPU together on turns: raced by `--thorough` only | the times vary by a third and more from run to run |
| Classes no profile times (the grid below says which, and why) | a race would cost more than it tells |

## A new feature: CPU or GPU?

1. **Does the kernel run it?** If not, it refuses with the reason; never a silent CPU solve, never an answer without the feature.
2. **Both kernels?** Metal and CubeCL, or a written reason why one is left out.
3. **Do the answers agree** with the CPU, alone and together with two other features (docs of the agreement bars: `theta-api/tests/gpu.rs`, `gpu_multiway_check`)?
4. **Its class**: a new value in `tuning_plan::AXES`, then a race in the tuner (`theta-api/src/tune/`) or a line in `UNTIMED` / `REFUSED` with the reason.
   Raise `tuning_plan::VERSION` for a new race. Never a rule beside `device::decide`: a test looks for one.
5. **Time it** with `scripts/device-times.mjs`: whole solves to the same accuracy, a river, a turn past 64 MB and a flop, at least three runs a side in turn on a quiet
   machine, on a Mac and on an NVIDIA card. Every run from nothing: a new handle, no head start,
   and the same iterations on both sides. Count the set-up; leave the first run out and say so.
6. **The bar**: `auto` takes the GPU only for a win of 5 % or twice the noise, whichever is more (speed settings other than the device: 3 %).
7. **Memory**: `estimate.gpu` says what a GPU run needs: on a Mac counted for its kernel, elsewhere about 1.5x the tree in 32-bit storage; what does not fit is refused before the solve.
8. **Its row** in `devices.json`, and the measurement under `results/`.

## Rules of thumb, from the measurements

- **Small work belongs to the CPU.** Rivers take milliseconds; a GPU's set-up alone costs as much.
- **The more arithmetic per hand, the better for the GPU.** Exact bunching (every pair of hands) wins 2 to 9x where plain chip EV loses.
- **NVIDIA wins 2-way turns and flops by 1.6 to 2.8x and 3-way turns by 2.7 to 5x** against 6 to 8 CPU threads. The M3 Pro's GPU loses them by 1.3 to 1.5x, 100bb flops of gigabytes by 2x.
- **Nodelocks and player models do not change the picture.**
- **ICM costs the GPU more than the CPU on a Mac's 3-way rivers** (5.4x against 2.1x); on NVIDIA turns and flops it changes little.
- **Smaller storage**: 16 bits favour an NVIDIA card (their rounding costs a CPU more) and not a Mac's GPU, least of all on a board with suit symmetry.
- **Monte Carlo stays on the CPU**: dealing and updating by hand class is what a CPU is good at.
- **These are guesses for another machine.** That is why `theta tune` exists.

## Every combination

"timed by": the shortest profile that races it, on a tree of that size or a smaller one.

<!-- device grid: written by crates/theta-runtime/tests/device_table.rs from docs/devices.json -->
| Solve | Street | Payoffs | Bunching | Storage | And | `auto` goes by |
|---|---|---|---|---|---|---|
| 2-way | flop | chip EV | none | f32 |  | small: not timed: a flop tree under 64 MB: a solve too short to matter; medium, large: timed by `theta tune` |
| 2-way | flop | chip EV | none | f32 | nodelocks | small: not timed: a flop tree under 64 MB: a solve too short to matter; medium, large: timed by `theta tune --thorough` |
| 2-way | flop | chip EV | none | 16bit |  | not timed: a flop takes minutes to time: 16-bit and compact storage are timed on rivers and turns |
| 2-way | flop | chip EV | none | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | chip EV | none | lowmem |  | small: not timed: a flop tree under 64 MB: a solve too short to matter; medium, large: timed by `theta tune --thorough` |
| 2-way | flop | chip EV | none | lowmem | nodelocks | not timed: a flop takes minutes to time: nodelocks in these storages are timed on rivers and turns, or not at all |
| 2-way | flop | chip EV | none | compact |  | not timed: a flop takes minutes to time: 16-bit and compact storage are timed on rivers and turns |
| 2-way | flop | chip EV | none | compact | nodelocks | not timed: a flop takes minutes to time: nodelocks in these storages are timed on rivers and turns, or not at all |
| 2-way | flop | chip EV | marginal | f32 |  | small: not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in; medium, large: timed by `theta tune --thorough` |
| 2-way | flop | chip EV | marginal | f32 | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | flop | chip EV | marginal | 16bit |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | flop | chip EV | marginal | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | chip EV | marginal | lowmem |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | flop | chip EV | marginal | lowmem | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | flop | chip EV | marginal | compact |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | flop | chip EV | marginal | compact | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | flop | chip EV | exact | f32 |  | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | chip EV | exact | f32 | nodelocks | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | chip EV | exact | 16bit |  | the CPU: the GPU kernels take exact bunching in the other storages only |
| 2-way | flop | chip EV | exact | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | chip EV | exact | lowmem |  | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | chip EV | exact | lowmem | nodelocks | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | chip EV | exact | compact |  | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | chip EV | exact | compact | nodelocks | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | chip EV | separable | f32 |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | chip EV | separable | f32 | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | chip EV | separable | 16bit |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | chip EV | separable | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | chip EV | separable | lowmem |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | chip EV | separable | lowmem | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | chip EV | separable | compact |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | chip EV | separable | compact | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | ICM, bounties, FGS | none | f32 |  | small: not timed: a flop tree under 64 MB: a solve too short to matter; medium, large: timed by `theta tune --thorough` |
| 2-way | flop | ICM, bounties, FGS | none | f32 | nodelocks | small: not timed: a flop tree under 64 MB: a solve too short to matter; medium, large: not timed: a flop takes minutes to time: nodelocked ones are timed in chip EV |
| 2-way | flop | ICM, bounties, FGS | none | 16bit |  | not timed: a flop takes minutes to time: 16-bit and compact storage are timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | none | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | ICM, bounties, FGS | none | lowmem |  | small: not timed: a flop tree under 64 MB: a solve too short to matter; medium, large: not timed: a flop takes minutes to time: low memory is timed in chip EV |
| 2-way | flop | ICM, bounties, FGS | none | lowmem | nodelocks | not timed: a flop takes minutes to time: nodelocks in these storages are timed on rivers and turns, or not at all |
| 2-way | flop | ICM, bounties, FGS | none | compact |  | not timed: a flop takes minutes to time: 16-bit and compact storage are timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | none | compact | nodelocks | not timed: a flop takes minutes to time: nodelocks in these storages are timed on rivers and turns, or not at all |
| 2-way | flop | ICM, bounties, FGS | marginal | f32 |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | flop | ICM, bounties, FGS | marginal | f32 | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | flop | ICM, bounties, FGS | marginal | 16bit |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | flop | ICM, bounties, FGS | marginal | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | ICM, bounties, FGS | marginal | lowmem |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | flop | ICM, bounties, FGS | marginal | lowmem | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | flop | ICM, bounties, FGS | marginal | compact |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | flop | ICM, bounties, FGS | marginal | compact | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | flop | ICM, bounties, FGS | exact | f32 |  | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | exact | f32 | nodelocks | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | exact | 16bit |  | the CPU: the GPU kernels take exact bunching in the other storages only |
| 2-way | flop | ICM, bounties, FGS | exact | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | ICM, bounties, FGS | exact | lowmem |  | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | exact | lowmem | nodelocks | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | exact | compact |  | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | exact | compact | nodelocks | not timed: a flop takes minutes to time: exact bunching is timed on rivers and turns |
| 2-way | flop | ICM, bounties, FGS | separable | f32 |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | ICM, bounties, FGS | separable | f32 | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | ICM, bounties, FGS | separable | 16bit |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | ICM, bounties, FGS | separable | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | flop | ICM, bounties, FGS | separable | lowmem |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | ICM, bounties, FGS | separable | lowmem | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | ICM, bounties, FGS | separable | compact |  | the CPU: separable bunching has no GPU kernel |
| 2-way | flop | ICM, bounties, FGS | separable | compact | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | chip EV | none | f32 |  | timed by `theta tune` |
| 2-way | turn | chip EV | none | f32 | nodelocks | timed by `theta tune --quick` |
| 2-way | turn | chip EV | none | 16bit |  | timed by `theta tune` |
| 2-way | turn | chip EV | none | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | chip EV | none | lowmem |  | timed by `theta tune` |
| 2-way | turn | chip EV | none | lowmem | nodelocks | timed by `theta tune --thorough` |
| 2-way | turn | chip EV | none | compact |  | timed by `theta tune` |
| 2-way | turn | chip EV | none | compact | nodelocks | not timed: compact storage takes nodelocks before the river only |
| 2-way | turn | chip EV | marginal | f32 |  | timed by `theta tune --quick` |
| 2-way | turn | chip EV | marginal | f32 | nodelocks | timed by `theta tune` |
| 2-way | turn | chip EV | marginal | 16bit |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | turn | chip EV | marginal | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | chip EV | marginal | lowmem |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | turn | chip EV | marginal | lowmem | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | turn | chip EV | marginal | compact |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | turn | chip EV | marginal | compact | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | turn | chip EV | exact | f32 |  | timed by `theta tune --quick` |
| 2-way | turn | chip EV | exact | f32 | nodelocks | timed by `theta tune --thorough` |
| 2-way | turn | chip EV | exact | 16bit |  | the CPU: the GPU kernels take exact bunching in the other storages only |
| 2-way | turn | chip EV | exact | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | chip EV | exact | lowmem |  | timed by `theta tune` |
| 2-way | turn | chip EV | exact | lowmem | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | turn | chip EV | exact | compact |  | timed by `theta tune` |
| 2-way | turn | chip EV | exact | compact | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | turn | chip EV | separable | f32 |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | chip EV | separable | f32 | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | chip EV | separable | 16bit |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | chip EV | separable | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | chip EV | separable | lowmem |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | chip EV | separable | lowmem | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | chip EV | separable | compact |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | chip EV | separable | compact | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | ICM, bounties, FGS | none | f32 |  | timed by `theta tune` |
| 2-way | turn | ICM, bounties, FGS | none | f32 | nodelocks | timed by `theta tune` |
| 2-way | turn | ICM, bounties, FGS | none | 16bit |  | timed by `theta tune` |
| 2-way | turn | ICM, bounties, FGS | none | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | ICM, bounties, FGS | none | lowmem |  | timed by `theta tune --thorough` |
| 2-way | turn | ICM, bounties, FGS | none | lowmem | nodelocks | not timed: nodelocks in low memory are timed in chip EV |
| 2-way | turn | ICM, bounties, FGS | none | compact |  | timed by `theta tune --thorough` |
| 2-way | turn | ICM, bounties, FGS | none | compact | nodelocks | not timed: compact storage takes nodelocks before the river only |
| 2-way | turn | ICM, bounties, FGS | marginal | f32 |  | timed by `theta tune` |
| 2-way | turn | ICM, bounties, FGS | marginal | f32 | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | turn | ICM, bounties, FGS | marginal | 16bit |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | turn | ICM, bounties, FGS | marginal | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | ICM, bounties, FGS | marginal | lowmem |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | turn | ICM, bounties, FGS | marginal | lowmem | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | turn | ICM, bounties, FGS | marginal | compact |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | turn | ICM, bounties, FGS | marginal | compact | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | turn | ICM, bounties, FGS | exact | f32 |  | timed by `theta tune --quick` |
| 2-way | turn | ICM, bounties, FGS | exact | f32 | nodelocks | timed by `theta tune --thorough` |
| 2-way | turn | ICM, bounties, FGS | exact | 16bit |  | the CPU: the GPU kernels take exact bunching in the other storages only |
| 2-way | turn | ICM, bounties, FGS | exact | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | ICM, bounties, FGS | exact | lowmem |  | timed by `theta tune` |
| 2-way | turn | ICM, bounties, FGS | exact | lowmem | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | turn | ICM, bounties, FGS | exact | compact |  | timed by `theta tune` |
| 2-way | turn | ICM, bounties, FGS | exact | compact | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | turn | ICM, bounties, FGS | separable | f32 |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | ICM, bounties, FGS | separable | f32 | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | ICM, bounties, FGS | separable | 16bit |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | ICM, bounties, FGS | separable | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | turn | ICM, bounties, FGS | separable | lowmem |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | ICM, bounties, FGS | separable | lowmem | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | ICM, bounties, FGS | separable | compact |  | the CPU: separable bunching has no GPU kernel |
| 2-way | turn | ICM, bounties, FGS | separable | compact | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | river | chip EV | none | f32 |  | timed by `theta tune --quick` |
| 2-way | river | chip EV | none | f32 | nodelocks | timed by `theta tune --quick` |
| 2-way | river | chip EV | none | 16bit |  | timed by `theta tune` |
| 2-way | river | chip EV | none | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | chip EV | none | lowmem |  | timed by `theta tune` |
| 2-way | river | chip EV | none | lowmem | nodelocks | timed by `theta tune --thorough` |
| 2-way | river | chip EV | none | compact |  | timed by `theta tune` |
| 2-way | river | chip EV | none | compact | nodelocks | not timed: compact storage takes nodelocks before the river only |
| 2-way | river | chip EV | marginal | f32 |  | timed by `theta tune --quick` |
| 2-way | river | chip EV | marginal | f32 | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | river | chip EV | marginal | 16bit |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | river | chip EV | marginal | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | chip EV | marginal | lowmem |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | river | chip EV | marginal | lowmem | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | river | chip EV | marginal | compact |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | river | chip EV | marginal | compact | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | river | chip EV | exact | f32 |  | timed by `theta tune --quick` |
| 2-way | river | chip EV | exact | f32 | nodelocks | timed by `theta tune --thorough` |
| 2-way | river | chip EV | exact | 16bit |  | the CPU: the GPU kernels take exact bunching in the other storages only |
| 2-way | river | chip EV | exact | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | chip EV | exact | lowmem |  | timed by `theta tune` |
| 2-way | river | chip EV | exact | lowmem | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | river | chip EV | exact | compact |  | timed by `theta tune` |
| 2-way | river | chip EV | exact | compact | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | river | chip EV | separable | f32 |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | chip EV | separable | f32 | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | river | chip EV | separable | 16bit |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | chip EV | separable | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | chip EV | separable | lowmem |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | chip EV | separable | lowmem | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | river | chip EV | separable | compact |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | chip EV | separable | compact | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | river | ICM, bounties, FGS | none | f32 |  | timed by `theta tune --quick` |
| 2-way | river | ICM, bounties, FGS | none | f32 | nodelocks | timed by `theta tune` |
| 2-way | river | ICM, bounties, FGS | none | 16bit |  | timed by `theta tune` |
| 2-way | river | ICM, bounties, FGS | none | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | ICM, bounties, FGS | none | lowmem |  | timed by `theta tune --thorough` |
| 2-way | river | ICM, bounties, FGS | none | lowmem | nodelocks | not timed: nodelocks in low memory are timed in chip EV |
| 2-way | river | ICM, bounties, FGS | none | compact |  | timed by `theta tune --thorough` |
| 2-way | river | ICM, bounties, FGS | none | compact | nodelocks | not timed: compact storage takes nodelocks before the river only |
| 2-way | river | ICM, bounties, FGS | marginal | f32 |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | river | ICM, bounties, FGS | marginal | f32 | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | river | ICM, bounties, FGS | marginal | 16bit |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | river | ICM, bounties, FGS | marginal | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | ICM, bounties, FGS | marginal | lowmem |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | river | ICM, bounties, FGS | marginal | lowmem | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | river | ICM, bounties, FGS | marginal | compact |  | not timed: marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in |
| 2-way | river | ICM, bounties, FGS | marginal | compact | nodelocks | not timed: nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in |
| 2-way | river | ICM, bounties, FGS | exact | f32 |  | timed by `theta tune --quick` |
| 2-way | river | ICM, bounties, FGS | exact | f32 | nodelocks | timed by `theta tune --thorough` |
| 2-way | river | ICM, bounties, FGS | exact | 16bit |  | the CPU: the GPU kernels take exact bunching in the other storages only |
| 2-way | river | ICM, bounties, FGS | exact | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | ICM, bounties, FGS | exact | lowmem |  | timed by `theta tune` |
| 2-way | river | ICM, bounties, FGS | exact | lowmem | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | river | ICM, bounties, FGS | exact | compact |  | timed by `theta tune` |
| 2-way | river | ICM, bounties, FGS | exact | compact | nodelocks | not timed: nodelocks with exact bunching are timed in f32 storage |
| 2-way | river | ICM, bounties, FGS | separable | f32 |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | ICM, bounties, FGS | separable | f32 | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | river | ICM, bounties, FGS | separable | 16bit |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | ICM, bounties, FGS | separable | 16bit | nodelocks | the CPU: 16-bit storage takes no nodelocks on any device |
| 2-way | river | ICM, bounties, FGS | separable | lowmem |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | ICM, bounties, FGS | separable | lowmem | nodelocks | the CPU: separable bunching has no GPU kernel |
| 2-way | river | ICM, bounties, FGS | separable | compact |  | the CPU: separable bunching has no GPU kernel |
| 2-way | river | ICM, bounties, FGS | separable | compact | nodelocks | the CPU: separable bunching has no GPU kernel |
| 3-way | flop | chip EV | none | f32 |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | flop | chip EV | none | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | chip EV | none | 16bit |  | small, medium: not timed: a 3-way flop has more decisions than this; large: timed by `theta tune --thorough` |
| 3-way | flop | chip EV | none | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | chip EV | none | lowmem |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | flop | chip EV | none | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | chip EV | marginal | f32 |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | flop | chip EV | marginal | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | chip EV | marginal | 16bit |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | flop | chip EV | marginal | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | chip EV | marginal | lowmem |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | flop | chip EV | marginal | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | ICM, bounties, FGS | none | f32 |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | flop | ICM, bounties, FGS | none | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | ICM, bounties, FGS | none | 16bit |  | small, medium: not timed: a 3-way flop has more decisions than this; large: timed by `theta tune --thorough` |
| 3-way | flop | ICM, bounties, FGS | none | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | ICM, bounties, FGS | none | lowmem |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | flop | ICM, bounties, FGS | none | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | ICM, bounties, FGS | marginal | f32 |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | flop | ICM, bounties, FGS | marginal | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | ICM, bounties, FGS | marginal | 16bit |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | flop | ICM, bounties, FGS | marginal | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | flop | ICM, bounties, FGS | marginal | lowmem |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | flop | ICM, bounties, FGS | marginal | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | chip EV | none | f32 |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | turn | chip EV | none | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | chip EV | none | 16bit |  | small: timed by `theta tune --thorough`; medium, large: timed by `theta tune` |
| 3-way | turn | chip EV | none | 16bit | nodelocks | small, medium: not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in; large: timed by `theta tune` |
| 3-way | turn | chip EV | none | lowmem |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | turn | chip EV | none | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | chip EV | marginal | f32 |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | turn | chip EV | marginal | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | chip EV | marginal | 16bit |  | small, medium: not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in; large: timed by `theta tune` |
| 3-way | turn | chip EV | marginal | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | chip EV | marginal | lowmem |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | turn | chip EV | marginal | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | ICM, bounties, FGS | none | f32 |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | turn | ICM, bounties, FGS | none | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | ICM, bounties, FGS | none | 16bit |  | small: timed by `theta tune --thorough`; medium, large: timed by `theta tune` |
| 3-way | turn | ICM, bounties, FGS | none | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | ICM, bounties, FGS | none | lowmem |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | turn | ICM, bounties, FGS | none | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | ICM, bounties, FGS | marginal | f32 |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | turn | ICM, bounties, FGS | marginal | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | ICM, bounties, FGS | marginal | 16bit |  | small, medium: not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in; large: timed by `theta tune --thorough` |
| 3-way | turn | ICM, bounties, FGS | marginal | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | turn | ICM, bounties, FGS | marginal | lowmem |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | turn | ICM, bounties, FGS | marginal | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | chip EV | none | f32 |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | river | chip EV | none | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | chip EV | none | 16bit |  | timed by `theta tune` |
| 3-way | river | chip EV | none | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | chip EV | none | lowmem |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | river | chip EV | none | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | chip EV | marginal | f32 |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | river | chip EV | marginal | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | chip EV | marginal | 16bit |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | river | chip EV | marginal | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | chip EV | marginal | lowmem |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | river | chip EV | marginal | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | ICM, bounties, FGS | none | f32 |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | river | ICM, bounties, FGS | none | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | ICM, bounties, FGS | none | 16bit |  | timed by `theta tune` |
| 3-way | river | ICM, bounties, FGS | none | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | ICM, bounties, FGS | none | lowmem |  | not timed: 3-way solves are timed in 16-bit storage, the default one |
| 3-way | river | ICM, bounties, FGS | none | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | ICM, bounties, FGS | marginal | f32 |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | river | ICM, bounties, FGS | marginal | f32 | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | ICM, bounties, FGS | marginal | 16bit |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | river | ICM, bounties, FGS | marginal | 16bit | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 3-way | river | ICM, bounties, FGS | marginal | lowmem |  | not timed: 3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in |
| 3-way | river | ICM, bounties, FGS | marginal | lowmem | nodelocks | not timed: 3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in |
| 4-way | flop | chip EV | none | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | none | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | none | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | none | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | none | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | none | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | marginal | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | marginal | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | marginal | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | marginal | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | marginal | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | chip EV | marginal | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | none | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | none | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | none | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | none | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | none | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | none | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | marginal | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | marginal | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | marginal | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | marginal | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | marginal | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | flop | ICM, bounties, FGS | marginal | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | none | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | none | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | none | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | none | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | none | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | none | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | marginal | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | marginal | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | marginal | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | marginal | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | marginal | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | chip EV | marginal | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | none | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | none | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | none | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | none | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | none | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | none | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | marginal | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | marginal | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | marginal | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | marginal | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | marginal | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | turn | ICM, bounties, FGS | marginal | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | none | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | none | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | none | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | none | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | none | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | none | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | marginal | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | marginal | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | marginal | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | marginal | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | marginal | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | river | chip EV | marginal | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | none | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | none | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | none | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | none | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | none | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | none | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | marginal | f32 |  | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | marginal | f32 | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | marginal | 16bit |  | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | marginal | 16bit | nodelocks | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | marginal | lowmem |  | the CPU: no GPU kernel solves four players |
| 4-way | river | ICM, bounties, FGS | marginal | lowmem | nodelocks | the CPU: no GPU kernel solves four players |
| report | flop | chip EV | none | f32 |  | timed by `theta tune` |
| report | flop | chip EV | none | f32 | nodelocks | timed by `theta tune --thorough` |
| report | flop | ICM, bounties, FGS | none | f32 |  | timed by `theta tune` |
| report | flop | ICM, bounties, FGS | none | f32 | nodelocks | timed by `theta tune --thorough` |
| realize | flop | chip EV | none | f32 | target=0.05 | not timed: timed at the rounds' 2 % of the pot only: flops solved further take minutes each |
| realize | flop | chip EV | none | f32 | target=2 | small: not timed: the timed flops are trees of 64 MB and more; medium, large: timed by `theta tune` |
| realize | flop | ICM, bounties, FGS | none | f32 | target=0.05 | not timed: timed at the rounds' 2 % of the pot only: flops solved further take minutes each |
| realize | flop | ICM, bounties, FGS | none | f32 | target=2 | small: not timed: the timed flops are trees of 64 MB and more; medium, large: timed by `theta tune --thorough` |
| label | flop | chip EV | none | f32 | target=0.05 | not timed: timed at the rounds' 2 % of the pot only: flops solved further take minutes each |
| label | flop | chip EV | none | f32 | target=2 | small: not timed: the timed flops are trees of 64 MB and more; medium, large: timed by `theta tune --thorough` |
| label | flop | ICM, bounties, FGS | none | f32 | target=0.05 | not timed: timed at the rounds' 2 % of the pot only: flops solved further take minutes each |
| label | flop | ICM, bounties, FGS | none | f32 | target=2 | small: not timed: the timed flops are trees of 64 MB and more; medium, large: timed by `theta tune` |
| preflop.mc | preflop | chip EV | none | f32 | tree=pushfold | 2 players, 3 players, 4 players, 5 players, 7 players, 8 players, 9 players, 10 players: not timed: Monte Carlo is timed for 6 players push/fold, 3 on a raise tree and 9 under ICM; 6 players: timed by `theta tune` |
| preflop.mc | preflop | chip EV | none | f32 | tree=raise | 2 players, 4 players, 5 players, 6 players, 7 players, 8 players, 9 players, 10 players: not timed: Monte Carlo is timed for 6 players push/fold, 3 on a raise tree and 9 under ICM; 3 players: timed by `theta tune --thorough` |
| preflop.mc | preflop | chip EV | none | f32 | nodelocks, tree=pushfold | not timed: Monte Carlo is timed without nodelocks: the hand without them stands in |
| preflop.mc | preflop | chip EV | none | f32 | nodelocks, tree=raise | not timed: Monte Carlo is timed without nodelocks: the hand without them stands in |
| preflop.mc | preflop | ICM, bounties, FGS | none | f32 | tree=pushfold | 2 players, 3 players, 4 players, 5 players, 7 players, 8 players, 10 players: not timed: Monte Carlo is timed for 6 players push/fold, 3 on a raise tree and 9 under ICM; 6 players: timed by `theta tune`; 9 players: timed by `theta tune --thorough` |
| preflop.mc | preflop | ICM, bounties, FGS | none | f32 | tree=raise | not timed: Monte Carlo is timed for 6 players push/fold, 3 on a raise tree and 9 under ICM |
| preflop.mc | preflop | ICM, bounties, FGS | none | f32 | nodelocks, tree=pushfold | not timed: Monte Carlo is timed without nodelocks: the hand without them stands in |
| preflop.mc | preflop | ICM, bounties, FGS | none | f32 | nodelocks, tree=raise | not timed: Monte Carlo is timed without nodelocks: the hand without them stands in |
| preflop.nash | preflop | chip EV | none | f32 | alg=cfrplus, tree=pushfold | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | chip EV | none | f32 | alg=cfrplus, tree=raise | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | chip EV | none | f32 | alg=fp, tree=pushfold | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | chip EV | none | f32 | alg=fp, tree=raise | the CPU: fictitious play on a raise tree: the GPU's rounding can break a near tie the other way, so auto keeps the CPU |
| preflop.nash | preflop | chip EV | folded | f32 | alg=cfrplus, tree=pushfold | 2 players, 3 players, 4 players, 5 players, 7 players, 8 players, 9 players, 10 players: not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching; 6 players: timed by `theta tune --thorough` |
| preflop.nash | preflop | chip EV | folded | f32 | alg=cfrplus, tree=raise | 2 players, 3 players, 4 players, 5 players, 7 players, 8 players, 9 players, 10 players: not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching; 6 players: timed by `theta tune` |
| preflop.nash | preflop | chip EV | folded | f32 | alg=fp, tree=pushfold | 2 players, 4 players, 5 players, 7 players, 8 players, 9 players, 10 players: not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching; 3 players: timed by `theta tune --thorough`; 6 players: timed by `theta tune` |
| preflop.nash | preflop | chip EV | folded | f32 | alg=fp, tree=raise | the CPU: fictitious play on a raise tree: the GPU's rounding can break a near tie the other way, so auto keeps the CPU |
| preflop.nash | preflop | ICM, bounties, FGS | none | f32 | alg=cfrplus, tree=pushfold | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | ICM, bounties, FGS | none | f32 | alg=cfrplus, tree=raise | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | ICM, bounties, FGS | none | f32 | alg=fp, tree=pushfold | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | ICM, bounties, FGS | none | f32 | alg=fp, tree=raise | the CPU: fictitious play on a raise tree: the GPU's rounding can break a near tie the other way, so auto keeps the CPU |
| preflop.nash | preflop | ICM, bounties, FGS | folded | f32 | alg=cfrplus, tree=pushfold | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | ICM, bounties, FGS | folded | f32 | alg=cfrplus, tree=raise | not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching |
| preflop.nash | preflop | ICM, bounties, FGS | folded | f32 | alg=fp, tree=pushfold | 2 players, 3 players, 4 players, 5 players, 7 players, 8 players, 10 players: not timed: the enumerated engine is timed for 3, 6 and 9 players with the default bunching; 6 players: timed by `theta tune`; 9 players: timed by `theta tune --thorough` |
| preflop.nash | preflop | ICM, bounties, FGS | folded | f32 | alg=fp, tree=raise | the CPU: fictitious play on a raise tree: the GPU's rounding can break a near tie the other way, so auto keeps the CPU |
| preflop.fgs | preflop | ICM, bounties, FGS | none | f32 | depth=1 | not timed: depth 1 has batches too small for a GPU |
| preflop.fgs | preflop | ICM, bounties, FGS | none | f32 | depth=2 | 2 players, 3 players, 4 players, 8 players, 10 players: not timed: FGS is timed at the automatic depths and for 6 players at depth 3; 5 players, 7 players: timed by `theta tune --thorough`; 6 players, 9 players: timed by `theta tune` |
| preflop.fgs | preflop | ICM, bounties, FGS | none | f32 | depth=3 | 2 players, 3 players, 5 players, 7 players, 8 players, 9 players, 10 players: not timed: FGS is timed at the automatic depths and for 6 players at depth 3; 4 players, 6 players: timed by `theta tune` |

- **Chip EV with rake** (flop, preflop): A flop with rake inside a preflop solve (realization) is solved on the CPU only.
- **Nodelocks, frequency targets** (preflop): Monte Carlo and the enumerated engine, one decision or many; not after the flop. The enumerated engine's have no class of their own: a lock changes strategies, which stay on the CPU, so the measurement without it holds.
- **Other CFR variants, pruning** (every street): Preflop: CFR+ runs on Metal where no bunched three-way pot is in the tree, fictitious play on raise trees only when asked for by name (its rounding can break a tie the other way).

Features without a class of their own: `auto` goes by another's.

- **Chip EV with rake**: chip EV's: rake is three numbers more at a terminal, and the kernel is the same
- **FGS depth 6**: depth 3's, as every deeper one
- **FGS, automatic depth (3 with 2 to 4 players, 2 with 5 to 7, 1 with more)**: that of the depth it takes
- **FGS with bounties**: FGS's own: the simulated hands are the same
- **Suit symmetry, rainbow board**: the full tree's kind, by the size of the reduced tree
- **Suit symmetry, two-tone board**: the full tree's kind, by the size of the reduced tree
- **Suit symmetry, monotone board**: the full tree's kind, by the size of the reduced tree, in every storage
- **Suit symmetry, paired board**: the full tree's kind, by the size of the reduced tree
- **Suit symmetry**: the full tree's kind, by the size of the reduced tree
- **Dead-card rivers (cards no range holds)**: the same tree's without them, by the size of the merged tree
- **Averaging t^4 (instead of t^2)**: the same storage's: one factor a pass is another number
<!-- end of device grid -->
