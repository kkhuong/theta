# Environment variables

<!-- Made from crates/theta-runtime/src/environment.rs: cargo run -p theta-runtime --example environment > docs/reference/environment.md -->

Every `THETA_` variable the programs read. A variable that is not set, is empty or says `auto` leaves the choice to Theta. A program refuses at
its start a value it cannot read, and tells of a `THETA_` name that is not listed here. A call's own argument (`threads`, `device`, ...) comes
before the variable. *Read*: once (the first use decides for the process), or each time it is asked for.

## For users

| Variable | Values | Without it | What it does | Read |
|---|---|---|---|---|
| `THETA_THREADS` | a whole number | every core | threads of a call that names none; 0: every core | each time |
| `THETA_THREADS_MC` | a whole number | `THETA_THREADS` | threads of Monte Carlo before the flop | once |
| `THETA_THREADS_NASH` | a whole number | `THETA_THREADS` | threads of the enumerated solver before the flop | once |
| `THETA_THREADS_FGS` | a whole number | `THETA_THREADS` | threads of Future Game Simulation | once |
| `THETA_THREADS_ICM` | a whole number | `THETA_THREADS` | threads of the ICM of large fields (DE-ICM) | once |
| `THETA_THREADS_POSTFLOP` | a whole number | `THETA_THREADS` | threads of the 2-way solver after the flop | once |
| `THETA_THREADS_PIO` | a whole number | `THETA_THREADS` | threads of solves with Pio's algorithms | once |
| `THETA_THREADS_MULTIWAY` | a whole number | `THETA_THREADS` | threads of the multiway solver after the flop | once |
| `THETA_THREADS_REALIZE` | a whole number | `THETA_THREADS` | threads of the flop solves of equity realization | once |
| `THETA_BATCH_GPU_THREADS` | a whole number | 2 | CPU threads kept for a report's GPU worker | each time |
| `THETA_MEMORY_MB` | a number | what is available | the most memory of a solve, in MB; 0: as if not set | each time |
| `THETA_BUNCHING_EXACT_MB` | a whole number | 2048 | the most memory of exact bunching weights, in MB | each time |
| `THETA_TUNE` | `on`, `off` (`1`, `0`) | on | `off`: no tuning file is read and the machine is never measured | each time |
| `THETA_TUNING_FILE` | a path | `tuning.json` in the user's settings folder | the file of this machine's measured settings | each time |
| `THETA_TUNE_THREADS` | a whole number | every core | the most threads a calibration uses | each time |
| `THETA_TUNE_BACKGROUND_WAIT` | a whole number | 600 | seconds a calibration in the background waits for a quiet machine | each time |
| `THETA_COMPAT` | `fixed`, `hrc` | `fixed` | `hrc`: HRC's bugs are reproduced, to compare with it; the first use decides for the process | each time |
| `THETA_DEVICE` | `cpu`, `gpu`, `gpu_only`, `both` | `auto`: as measured on this machine | the device of a solve that names none | once |
| `THETA_BATCH_DEVICE` | `cpu`, `both` | as measured on this machine | the device of a report's flops: `both`, a GPU worker beside the CPU's | once |
| `THETA_DEVICE_WARNINGS` | `on`, `off` (`1`, `0`) | on | `off`: nothing is said where a GPU is there and the CPU solved | each time |
| `THETA_GPU_KERNEL` | `metal`, `metal-bf`, `metal-subtree`, `cubecl`, `wgsl` | metal on a Mac, else cubecl | the GPU kernels used (`wgsl` was retired and is refused) | each time |
| `THETA_CUBECL_RUNTIME` | `cuda`, `metal`, `wgpu` | the first that starts | the runtime of the CubeCL kernels (`wgpu`: Vulkan) | each time |
| `THETA_GPU_ADAPTER` | text | the best card | a part of the name of the graphics card to use, on Vulkan | each time |
| `THETA_X86_LEVEL` | `baseline` | the faster build where it runs | `baseline`: the build for every x86-64 processor runs | each time |
| `THETA_X86_UNCHECKED` | `on`, `off` (`1`, `0`) | off | the x86-64-v3 build runs although the processor (an emulator) does not list what it needs | each time |
| `THETA_DATA_DIR` | a path | what is built in | a folder of data files looked in first | each time |
| `THETA_CACHE` | `on`, `off` (`1`, `0`) | on | `off`: answers are neither kept nor given again | each time |
| `THETA_CACHE_DIR` | a path | the system's cache folder | the folder of everything Theta keeps to be faster | each time |
| `THETA_CACHE_MB` | a whole number | 2048 | the most disk the kept answers take, in MB | each time |
| `THETA_TABLE_CACHE` | `on`, `off` (`1`, `0`) | on | `off`: the tables of the solver before the flop are not kept on disk | each time |
| `THETA_TABLE_CACHE_DIR` | a path | `tables` in the cache folder | the folder of those tables | each time |
| `THETA_MODELS_DIR` | a path | `models` in the user's settings folder | the folder of the player models | each time |
| `THETA_PLAY_DIR` | a path | `play` in the cache folder | the folder of Play's sessions and blueprints | each time |
| `THETA_SIMS_DIR` | a path | the folder chosen in the app | the desktop app's folder of solves | each time |
| `THETA_WORK_DIR` | a path | `theta-work` in the temporary folder | where the website keeps open hands when it has no folder of its own | each time |
| `THETA_REPORT_QUEUE` | `off`, or a path | `report_queue.json` in the cache folder | the file of the queue of reports; `off`: it is not kept | each time |
| `THETA_OPEN_SOLVES_MB` | a whole number | a quarter of the memory, at least 1024 | memory of the open spots, in MB | each time |
| `THETA_REPORT_CACHE` | a whole number | 64 | finished reports kept in memory | each time |
| `THETA_REPORT_CACHE_MB` | a whole number | 256 | memory of the finished reports, in MB | each time |
| `THETA_PLAY_BLUEPRINTS` | a whole number | 8 | strategies before the flop Play keeps in memory | each time |
| `THETA_PLAY_LOCK_IDLE_S` | a whole number | 600 | seconds after which Play forgets the lock of a session nobody uses | each time |
| `THETA_JOBS_KEEP_S` | a whole number | 3600 | seconds a finished job is kept for whoever asks | each time |
| `THETA_LIVE_SESSIONS` | a whole number | 8 | live sessions open at once | each time |
| `THETA_LIVE_IDLE_SECONDS` | a whole number | 3600 | seconds after which a live session nobody asks is closed | each time |
| `THETA_LIVE_MAX_BYTES` | a whole number | `THETA_LIVE_MEMORY_PERCENT` | memory of the live sessions together, in bytes; 0: no limit | each time |
| `THETA_LIVE_MEMORY_PERCENT` | a whole number | 50 | the same as a share of the machine's memory, for the website | each time |
| `THETA_LIVE_AUTOSAVE_SECONDS` | a whole number | 300 | seconds between two saves of a live session; 0: none | each time |
| `THETA_NO_UPDATE_CHECK` | `on`, `off` (`1`, `0`) | off | Theta does not look for a newer version | each time |
| `THETA_UPDATE_MANUAL` | `on`, `off` (`1`, `0`) | off | this copy is updated by hand | each time |
| `THETA_DESKTOP_WORKSPACE` | a path | the user's Theta folder | the desktop app's folder of files | each time |

## For measurements

| Variable | Values | Without it | What it does | Read |
|---|---|---|---|---|
| `THETA_MC_DEAL_BATCH` | a whole number | 1024 | deals a Monte Carlo thread takes at a time | once |
| `THETA_FGS_CHUNK` | a whole number | 64 | the most FGS hands a thread takes at a time | once |
| `THETA_ICM_LANES` | a whole number | 8 | ICM states valued side by side: 4, 8 or 16 | once |
| `THETA_DEICM_LANES` | a whole number | 4 | DE-ICM tables worked on side by side: 2, 4 or 8 | once |
| `THETA_POSTFLOP_SPLIT` | a whole number | 5 | decisions are split over the threads while the board has fewer cards: 4, 5 or 6 | once |
| `THETA_CHECK_TIMING` | `fixed`, `predict` | `predict` | when a solve looks how exact it is: `fixed`, at even distances; `predict`, fewer times where the target is far | each time |
| `THETA_HEAD_START` | `on`, `off` (`1`, `0`) | on | `off`: a changed spot starts from nothing, not from the old solve | each time |
| `THETA_RIVER_PHASES` | `on`, `off` (`1`, `0`) | on | rivers are walked in phases on the CPU (the same bits) | once |
| `THETA_ICM` | `classic`, `batched` | `batched` | `classic`: the ICM as first written (the same numbers, slower) | once |
| `THETA_ENDS` | `classic`, `batched` | `batched` | `classic`: every end of a hand valued by itself (the same numbers, slower) | once |
| `THETA_FGS` | `classic`, `batched` | `batched` | `classic`: Future Game Simulation as first written (the same numbers, slower) | each time |
| `THETA_DEICM_WINDOW` | `paper`, `cut` | `cut` | `paper`: DE-ICM integrates over the paper's whole window | once |
| `THETA_STOCHASTIC_ROUNDING` | `nearest`, `strategy`, `all` | `strategy` | what rounds by chance in a 2-way solve at 16 bits: nothing, the strategy sums, or everything | once |
| `THETA_MULTIWAY_STOCHASTIC` | `on`, `off` (`1`, `0`) | on | `off`: a multiway solve at 16 bits rounds to the nearest | once |
| `THETA_EXACT_DITHER` | `on`, `off` (`1`, `0`), `exact`: on | off | rounding by chance at 16 bits uses every bit of the chance | once |
| `THETA_COMPACT_LEVERS` | `off`, `trim`, `share`, `on` | what the memory needs | what a compact solve does to be smaller | each time |
| `THETA_DEAD_RIVERS` | `on`, `off` (`1`, `0`) | by the device | rivers that differ in a dead card only are solved once | each time |
| `THETA_GPU_SUMS` | `f32`, `split` | `split` where the device can | the GPU's sums at the end of a hand: `split` is required, or `f32` | each time |
| `THETA_GPU_TIERS` | two whole numbers, `T,F` | by the device | the most ends of a GPU unit and the most cost of an upper walk | each time |
| `THETA_METAL_TIERS` | a whole number | the GPU's cores | the workgroups side by side a Metal plan is cut for; 0: cut in one | each time |
| `THETA_GPU_SUBTREE_UNITS` | a whole number | by the device | the number of units a GPU solve is cut into | each time |
| `THETA_GPU_SUBTREE_NB` | a whole number | 2 where they fit | 1: one set of rows in a CubeCL workgroup | each time |
| `THETA_GPU3_DF` | `on`, `off` (`1`, `0`) | on | `off`: the multiway kernel sums in compensated f32, not in double-float | each time |
| `THETA_GPU3_FUSE` | `on`, `off` (`1`, `0`) | on | `off`: the multiway kernel launches each depth by itself | each time |
| `THETA_CUBECL_TG` | a whole number | by the device | threads of a CubeCL workgroup | each time |
| `THETA_CUBECL_PLANE` | `on`, `off` (`1`, `0`) | off | the CubeCL kernel uses subgroup operations where they are 32 wide | each time |
| `THETA_CUBECL_CACHE` | `on`, `off` (`1`, `0`) | off | the CubeCL kernel keeps nodes in workgroup memory | each time |
| `THETA_CUBECL_FLAT` | `on`, `off` (`1`, `0`) | by the tree's size | the CubeCL kernel's flat form of the ends | each time |
| `THETA_CUBECL_UNCHECKED` | `on`, `off` (`1`, `0`) | off | the CubeCL kernel runs without bounds checks, where that is offered | each time |
| `THETA_MC_GPU_BATCH` | a whole number | the kernel's | deals of a Monte Carlo launch on the GPU, 64 or more | each time |
| `THETA_FGS_PRECISION` | `f64`, `df` | `f64` where the device has it | the arithmetic of FGS on CubeCL | each time |
| `THETA_LEAFNET` | a path | the one built in | the net of chip values at the flop | once |
| `THETA_LEAFNET_ICM` | a path | the one built in | the ICM net | once |
| `THETA_LEAFNET_TOUR` | a path | the one built in | the tournament net | once |
| `THETA_LEAFNET3` | a path | the one built in | the three-player net | once |
| `THETA_DATAGEN_LISTS` | a path | none | the folder of the lists of spots a recipe draws from | each time |
| `THETA_DATAGEN_MIXES` | a path | those built in | a file of more recipes | once |
| `THETA_DATAGEN_USD_PER_HOUR` | a number from 0 to 100 | not told | what the machine costs an hour, for the worker's reports | each time |
| `THETA_FLOP_REPS` | a whole number | 3 | the flop paths' measurement: runs of each | each time |
| `THETA_FLOP_TARGET` | a number | the solver's | the same: % of the pot to stop at | each time |
| `THETA_FLOP_MAX_IT` | a whole number | the solver's | the same: the most iterations | each time |
| `THETA_FLOP_PATHS` | text | `cpu,workers,gpu` | the same: which paths | each time |
| `THETA_FLOP_CLASSES` | text | every one | the same: which classes | each time |

## For tests, and set by Theta itself

| Variable | Values | Without it | What it does | Read |
|---|---|---|---|---|
| `THETA_MEMORY_OVERHEAD` | `none` | the system's, as measured | `none`: memory estimates are the model's alone, the same on every system | each time |
| `THETA_TUNE_BUSY` | `on`, `off` (`1`, `0`) | as measured | says that other programs keep the machine busy, or don't, instead of looking | each time |
| `THETA_TUNE_BACKGROUND` | `quick`, `default`, `thorough` | not set | set by Theta for the calibration it starts in the background: its profile | each time |
| `THETA_GPU_FALLBACK` | `on`, `off` (`1`, `0`) | off | a software Vulkan device may be used | each time |
| `THETA_CUBECL_BITS` | `on`, `off` (`1`, `0`) | by the device | CubeCL's kernel must give native Metal's bits in the tests | each time |
| `THETA_WEB_DIR` | a path | the pages built in | the pages are read from this folder at each request | each time |
| `THETA_UPDATE_ROOT` | a path | the folder the program is in | the copy an update changes | each time |
| `THETA_VERSION_URL` | text | release.json's | the address of the version file | each time |
| `THETA_RELEASE_DIR` | a path | `~/.theta-release` | where a release is put together | each time |
| `THETA_RESTARTED` | set to anything: on | not set | set by Theta for the program it starts after an update | each time |
| `THETA_DEBUG` | set to anything: on | not set | an internal error is told with its place in the program, and the way of every error (its contexts, places and cause) is printed | each time |
| `THETA_DESKTOP_ADDR` | text | a free port | set by the desktop app for its restart: the address it had | each time |
| `THETA_DESKTOP_CONFIG` | a path | `desktop.json` in the app's settings folder | the desktop app's settings | each time |
| `THETA_DESKTOP_LOG` | set to anything: on | not set | the desktop app prints its requests | each time |
| `THETA_DESKTOP_SCRIPT` | a path | none | JavaScript the desktop app's page runs once | each time |
| `THETA_DESKTOP_PANEL_ANSWERS` | a path | the system's panels | answers given in place of the file panels | each time |
| `THETA_GPU_TEST` | `on`, `off` (`1`, `0`) | off | a GPU test fails where it finds no GPU, instead of passing over | each time |
| `THETA_GPU_TEST_DEVICE` | text | any | words the name of the tests' GPU must have | each time |
| `THETA_GPU_TEST_SPOTS` | `small`, `medium`, `all` | `all` | the spots of the GPU tests | each time |
| `THETA_GPU_GAP_LOG` | a path | none | a file the GPU tests add their distances from the CPU to | each time |
| `THETA_MC_GPU_SPOTS` | `small`, `medium`, `all` | `small` | `all`: every spot of the Monte Carlo kernel's tests | each time |
| `THETA_MC_GPU_DEALS` | a whole number | 393216 | deals of the test of the GPU's estimates | each time |
| `THETA_CODES_DUMP` | a path | none | a folder for the sums of a failed bunching test | each time |
| `THETA_TWIN_DUMP` | a path | none | a file for the multiway kernel's test spots | each time |
| `THETA_CXX` | text | `c++` | the compiler that reads the kernels' C++ in the tests | each time |
| `THETA_EVERY_COMBINATION` | `on`, `off` (`1`, `0`) | off | the test of what works together tries every combination | each time |
| `THETA_FUZZ_SEEDS` | a whole number | the test's | how many random trees | each time |
| `THETA_FUZZ_FROM` | a whole number | 0 | the first of them | each time |
| `THETA_LIVE_MC_SEED` | a whole number | the test's | the seed of the live sessions' random test | each time |
| `THETA_BUILD_REQUEST` | a path | none | a call whose build is timed | each time |
| `THETA_TEST_ALLOC_MB` | a whole number | none | set by a test for its child: memory to take | each time |
| `THETA_TEST_STICKY` | a path | none | set by a test for its child: another user's file | each time |
| `THETA_CHECK_COMPRESS` | `on`, `off` (`1`, `0`) | off | theta-check: both solvers at 16 bits | each time |
| `THETA_CHECK_FULL` | `on`, `off` (`1`, `0`) | off | theta-check: the tree with every suit written out | each time |
| `THETA_CHECK_GPU` | `on`, `off` (`1`, `0`) | off | theta-check: Theta solves on the GPU | each time |
| `THETA_CHECK_VARIANT` | text | the default | theta-check: the variant of CFR | each time |
| `THETA_CHECK_PRUNE` | `on`, `off` (`1`, `0`) | off | theta-check: with pruning | each time |
| `THETA_CHECK_LAST_ITERATE` | `on`, `off` (`1`, `0`) | off | theta-check: the last iterate, no average | each time |
| `THETA_BUNCHING_CHECKDOWN` | `on`, `off` (`1`, `0`) | off | bunching_check: no bets | each time |
| `THETA_MEM_GB` | a number | 10 | the referee's memory, in GB | each time |
| `THETA_COMPRESS` | `on`, `off` (`1`, `0`) | where the memory needs it | the referee solves at 16 bits | each time |
