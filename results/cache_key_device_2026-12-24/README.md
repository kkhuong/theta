# The solve cache and `THETA_DEVICE` (2026-12-24)

Branch `theta-cache-key-device`. `THETA_DEVICE=gpu_only` promises the GPU or an error. A solve the CPU had done before answered it from the cache.
e6e9c7834 put the variable into the cache's key.

## Review (2026-12-24, of e6e9c7834)

By a separate session that did not write it (session_01NocKKMhQE4YpMa8DuawhYj coordinates; the author is session_01NocKKMAZbRQMLyJVLE3QXm). The new key does what it says
for enumerated and Monte Carlo `nash` and for `postflop_solve`. Three other ways to an answer of the wrong device were open, and one kind of call lost cache hits for nothing.
Each of the three was seen in a failing test first.

| finding | now | test (`theta-api/tests/cache_device_env.rs`) |
|---|---|---|
| A `nash` hand with realization and a named `device`: its flops read `THETA_DEVICE` alone, but a named device took the variable out of the key. `gpu_only` got the CPU's flops from the cache | the variable counts beside the argument there | `realized_flops_are_of_the_same_device_setting` |
| The files of the realization rounds: their key was the CPU's under `gpu_only` without a GPU, and with one the key of `gpu` and `auto`, where CPU workers take flops too. Flops found there were used before the device was looked at | `gpu_only` has files of its own | the same test |
| Flop reports kept in memory: the device was not in their key, so a report asked for on the GPU was the CPU's from before in the same process, and was then stored on disk as the GPU's | the device asked for is in it (`auto` is the same as none) | `a_report_in_memory_is_of_the_same_device` |
| `postflop_solve_multiway` reads its `device` argument only, yet missed the cache whenever the variable was set | the variable is not in its key | `a_multiway_solve_does_not_depend_on_the_variable` (it fails if that operation starts to refuse on the variable: the key must then change) |

**Read and right**: fast packs, `mode` fast, `has` and pins use the same key; `postflop_load` and saved hands open a file and solve nothing; ladders write to a new folder every
time; the report queue keeps questions, not answers; play's preflop files are solved on the CPU only; `auto` keeps its keys, with and without the variable.

**What the key still costs**: `THETA_DEVICE=cpu` and `"device": "cpu"` are two questions, so the first call after switching between them solves again. That is one solve per setting and
safe. A tuning file measured later does not make an `auto` answer from before a miss.

**Unchanged, worth knowing**: with `"device": "cpu"` and `THETA_DEVICE=gpu_only` a realized hand still sends its flops to the GPU: the argument is about the preflop part.

**The review's fixes are its own commits after e6e9c7834. Nobody else has read them.**

**Checks**: the cache's own tests, `cache_rounding`, `realize_cache`, `repeat_files` and theta-api's library tests on this branch. Merged with `theta-preflop-mc-gpu-fixes` onto main
5b176dfe8 (no conflicts), the whole CPU workspace suite passes (220 test programs, `golden_api` included), and again with `theta-mc-seed-count` in the merge (221 programs, 1,797 tests passed, none failed). On software Vulkan (lavapipe) with CubeCL
`cache_device_env`, `realize_cache` and `device_env_strict` pass; the realized flop then runs on the GPU instead of being refused (the test takes either, never a CPU solve). All targets of theta-api and theta-study
type-check for macOS (`gpu,gpu-cubecl`) and Windows (`gpu-cubecl`), the only warnings main's. Clippy has nothing on the changed lines, check-docs and both scans are clean. **Not run**: `check-arch.sh`, public CI, a real GPU.
