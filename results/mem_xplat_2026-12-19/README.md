# Memory on every OS: Linux cgroup fixes, estimate vs real peak, available vs the OS (2026-12-19, slot d)

Branch theta-mem-xplat. Kevin's rule: theta must be optimal and correct on every machine. Until today only the
parsers of `theta_runtime::sysinfo` were tested off macOS, and nobody had compared the solver's memory estimate with
the real peak memory anywhere but this Mac (results/compact_river_2026-12-19: e.g. flop_light compact 1390 MB
estimated, 1404 MB peak).

**Ante structure and spots**: `spots.json` (copied from results/compact_river_2026-12-19): GTO Wizard MTTGeneral
40.125 library, 8-max, BTN opens 2.3bb, BB calls; ante 0.125bb from every player, taken from the stack (already in
the pot); 1bb = 100 chips. `river` (Ks7d2c4h9s, 45 nodes), `turn` (Ks7d2c4h, 39,525 nodes), `flop_small` (Ks7d2c,
one size per street, 485,464 nodes), `flop_light` (compare_gtow.js --light menus, 2,071,796 nodes). Fixed iterations
(accuracy 0.01 %, so every one runs): river 100, turn 20, flop_small 4, flop_light 3 (the peak is reached in the first
iteration: the rows are touched then). Every core (`threads` 0) and a second pass on one thread; THETA_CACHE=off,
THETA_TUNE=off; `memory_mb` = the machine's total (the limit decides nothing; the compact levers stay off).

## 1. Linux cgroup fixes (`crates/theta-runtime/src/sysinfo.rs` `cgroup_memory`, `os.rs` `platform::cgroup`)

- **Page cache is not "used"**: cgroup v2 `memory.current` and v1 `memory.usage_in_bytes` count the group's page
  cache, so `limit - used` was too low in containers (a 2 GB container that had read a 1.5 GB file had 308 MB of
  "room"; now 1.8 GB). theta now subtracts the reclaimable cache: v2 `memory.stat` `inactive_file`, v1
  `total_inactive_file` (`inactive_file` without children). **The rule** is the kubelet's working set (usage -
  inactive file pages: what Kubernetes evicts a pod on), also cAdvisor's and `docker stats`'s: inactive file pages
  are clean cache the kernel drops first when the group nears its limit. `active_file` is not counted as free: those
  pages were used lately (often the program's own code and mapped files), the kernel reclaims them only after demoting
  them, and the kubelet would evict at a working set that counted them as free. `/proc/meminfo` `MemAvailable` (the
  kernel's heuristic counts all file pages less a low-watermark floor) still decides outside a cgroup limit; inside
  one theta stays on the side the container's manager enforces.
- **A parent's limit counts**: v2 walks from the process's group up to the mount and takes the tightest limit and the
  least room (`limit - (current - inactive_file)`) of every level (a systemd slice's `MemoryMax`, a container's outer
  group; the leaf's `memory.max` = `max` returned no limit before). Each level's limit is `min(memory.max,
  memory.high)` (above `memory.high` the kernel throttles the group and reclaims hard). Levels without `memory.max` (the
  root) are skipped; when `/proc/self/cgroup` names a path the mount does not have (a namespaced container), only the
  mount's own files are read; a hybrid system's empty unified line no longer hides the v1 memory controller. v1 lowers
  `memory.limit_in_bytes` to `memory.stat`'s `hierarchical_memory_limit` (the kernel's own tightest limit of the
  hierarchy; v1 gives no ancestor's usage, so the room is the group's).
- `total_memory()` uses the tightest limit too; `available_memory()` the least room.
- Dependency-free (file reads through a reader closure); unit tests with fixture texts on every OS
  (`sysinfo::tests::cgroup_v2_leaf_limit_without_page_cache`, `cgroup_v2_parent_limit`,
  `cgroup_v2_namespace_falls_back_to_the_mount`, `cgroup_v1_limits_and_cache`, `memory_stat_fields`).
- GitHub's Linux runners run the job in `0::/system.slice/hosted-compute-agent.service` with no memory limit on the
  path, so there the reading is `MemAvailable` and matches `free -b` (below); the container cases are covered by the
  fixtures only.

## 2. The measurement

- `theta_runtime::os::child_peak_memory(&Child)` (new): a waited child's peak memory, Unix `getrusage(RUSAGE_CHILDREN)`
  `ru_maxrss` (the figure GNU `time -v` / BSD `time -l` print), Windows `K32GetProcessMemoryInfo` on the child's handle
  (`PeakWorkingSetSize`). `peak_rss_bytes()` now answers on Windows too (`PeakWorkingSetSize` of the process; it was
  None). The Windows counters call is shared (`platform::process_counters`); `safety/unsafe_sites.toml` updated (same
  16 sites in the entry; `a_child_s_peak_memory` runs a child that touches 96 MB).
- `crates/theta-runtime/examples/mem_probe.rs`: `avail` prints `total_memory` / `available_memory`; `run OUT -- CMD`
  runs CMD and writes its peak, wall time, exit code and, on Linux, the largest `RssAnon` / `RssFile` of
  `/proc/PID/status` sampled every 10 ms. An external probe rather than a peak field in the `postflop_solve` answer: a
  process's peak covers every solve before it in a long-running server (MCP, HTTP), so as an answer field it would
  mislead; and it measures the CLI exactly as users run it.
- `measure.sn` (any OS; `python3` / `python` in CI, `snake` here): per spot and storage the OS's available figure,
  theta's reading, the OS's figure again, an `estimate_only` call (also under the probe: the process alone), and the
  solve under the probe; runs whose estimate is above 0.8 x theta's available reading are skipped. Writes `runs.tsv`.
- `check.sn RUNS.tsv...`: fails when a peak is above its estimate by more than 5 % + 16 MB; `--table` prints the
  markdown table.
- CI job `mem-xplat` (`.github/workflows/ci.yml`): one job per OS (ubuntu-24.04 x86_64, ubuntu-24.04-arm,
  macos-15 arm64, macos-15-intel, windows-2025), only on `workflow_dispatch` and on `ci/mem*` branches (and the per-push
  jobs skip `ci/mem*`), so merge trains and main's pushes pay nothing. Run it with
  `scripts/ci-branch.sh BRANCH --name mem-NAME`. Artifact `mem-xplat-<os>`: `mem-out/runs.tsv`, `machine.txt`, the
  answers, `mem-out-t1/runs.tsv` (one thread).

Runs (`raw/`): run 1 [50538753906](https://github.com/kkhuong/theta/actions/runs/50538753906) (first measurement),
run 2 [50539981284](https://github.com/kkhuong/theta/actions/runs/50539981284) (+ the process alone, + a Linux pass with
`MALLOC_ARENA_MAX=1`: `runs_arena1.tsv`), run 3 [50543798960](https://github.com/kkhuong/theta/actions/runs/50543798960)
(+ RssAnon / RssFile, + one thread; the model before the Linux overhead), run 4
[50545311259](https://github.com/kkhuong/theta/actions/runs/50545311259) (with the Linux overhead: every check passes,
68 runs). `raw/macos-arm64-m3pro/`: the same driver on this M3 Pro (11 threads).

## 3. Results

### Available memory: theta's reading against the OS's own figure (every reading of runs 1-4)

| machine | readings | theta available MB (range) | OS figure MB (range) | theta / OS | OS figure |
|---|---|---|---|---|---|
| linux-x86_64 | 50 | 15085-15831 | 15085-15831 | 1.0000-1.0003 | free -b available |
| linux-aarch64 | 50 | 14821-15788 | 14821-15788 | 1.0000-1.0003 | free -b available |
| macos-arm64 | 44 | 3255-4192 | 3963-5685 | 0.7257-0.8442 | vm_stat free+speculative+purgeable+inactive |
| macos-x86_64 | 44 | 9085-9714 | 9225-9280 | 0.9805-1.0525 | vm_stat free+speculative+purgeable+inactive |
| windows-msvc | 36 | 13830-14669 | 13787-14617 | 1.0018-1.0043 | Win32_OperatingSystem FreePhysicalMemory |

(theta / OS against the mean of the OS figure read just before and after theta's.) Linux: the same `MemAvailable`
(no cgroup limit on the runners). Windows: `ullAvailPhys` is 0.2-0.4 % above `FreePhysicalMemory` (WMI's figure lags and
rounds to KiB; both count the standby list). macOS has no OS "available" figure; vm_stat's free + speculative +
purgeable + inactive is an upper bound (all inactive pages counted as free): `mac_available` counts the inactive
anonymous pages at what compressing them frees (ratio at most 2), so on the 7 GB arm64 runner, whose inactive pages are
mostly anonymous, it is 16-27 % under, and on the 15 GB Intel runner, mostly file cache, within -2..+5 %. macOS
`mac_available` was calibrated against real allocations on this Mac (results/arena_storage_2026-12-18) and is unchanged.

### Estimate against peak memory, per OS

Run 3 is the model as it was (calibrated on macOS); run 4 has the Linux overhead (section 4). "process alone" is the
`estimate_only` call's peak (program, runtime and tree count, no tree). macOS and Windows estimates are the same in
both runs (the overhead is 0 there).

### linux-x86_64 (Linux-7.0.0-1020-azure-x86_64-with-glibc2.39, 4 CPUs, 16.8 GB)

| spot | storage | threads | model MB (run 3) | peak MB (run 3) | estimate MB (run 4) | peak MB (run 4) | peak / estimate | process alone MB | RssAnon / RssFile MB |
|---|---|---|---|---|---|---|---|---|---|
| river | compact | 4 | 14.3 | 33.0 | 36.3 | 32.7 | 0.9019 | 24.6 | 15.8 / 17.1 |
| river | f32 | 4 | 14.5 | 34.5 | 36.5 | 34.7 | 0.9518 | 24.2 | 17.8 / 16.6 |
| turn | compact | 4 | 56.9 | 86.3 | 99.9 | 88.3 | 0.884 | 24.1 | 71.5 / 17.2 |
| turn | f32 | 4 | 210.3 | 243.3 | 253.3 | 244.7 | 0.966 | 24.1 | 227.3 / 17.5 |
| flop_small | compact | 4 | 426.7 | 461.1 | 469.7 | 466.7 | 0.9936 | 26.2 | 449.7 / 17.2 |
| flop_small | f32 | 4 | 2581.6 | 2615.4 | 2624.6 | 2615.3 | 0.9965 | 26.3 | 2598.2 / 17.4 |
| flop_light | compact | 4 | 1693.4 | 1718.1 | 1736.4 | 1728.6 | 0.9955 | 24.3 | 1711.5 / 17.4 |
| flop_light | f32 | 4 | 11402.6 | 11088.4 | 11445.6 | 11088.0 | 0.9688 | 24.6 | 11070.8 / 17.5 |
| river | compact | 1 | 13.8 | 32.9 | 35.9 | 33.1 | 0.922 | 24.2 | 15.7 / 17.4 |
| river | f32 | 1 | 14.0 | 34.5 | 36.0 | 34.5 | 0.9589 | 24.2 | 15.7 / 16.5 |
| turn | compact | 1 | 53.1 | 66.6 | 80.4 | 67.2 | 0.8366 | 24.5 | 50.2 / 17.3 |
| turn | f32 | 1 | 206.5 | 221.4 | 233.8 | 221.2 | 0.9465 | 24.3 | 204.2 / 17.2 |
| flop_small | compact | 1 | 421.7 | 444.2 | 449.0 | 443.8 | 0.9885 | 26.1 | 427.1 / 17.2 |
| flop_small | f32 | 1 | 2576.6 | 2600.5 | 2603.8 | 2599.0 | 0.9981 | 26.1 | 2581.9 / 17.3 |

### linux-aarch64 (Linux-7.0.0-1020-azure-aarch64-with-glibc2.39, 4 CPUs, 16.7 GB)

| spot | storage | threads | model MB (run 3) | peak MB (run 3) | estimate MB (run 4) | peak MB (run 4) | peak / estimate | process alone MB | RssAnon / RssFile MB |
|---|---|---|---|---|---|---|---|---|---|
| river | compact | 4 | 14.3 | 31.0 | 36.3 | 30.5 | 0.8393 | 21.9 | 15.8 / 14.6 |
| river | f32 | 4 | 14.5 | 33.0 | 36.5 | 32.5 | 0.8916 | 21.8 | 13.6 / 13.6 |
| turn | compact | 4 | 56.9 | 88.7 | 99.9 | 83.6 | 0.8365 | 21.9 | 69.3 / 14.8 |
| turn | f32 | 4 | 210.3 | 234.4 | 253.3 | 233.4 | 0.9213 | 21.9 | 218.9 / 14.8 |
| flop_small | compact | 4 | 426.7 | 465.6 | 469.7 | 467.3 | 0.9949 | 24.0 | 452.6 / 14.8 |
| flop_small | f32 | 4 | 2581.6 | 2615.5 | 2624.6 | 2612.8 | 0.9955 | 24.0 | 2598.4 / 14.8 |
| flop_light | compact | 4 | 1693.4 | 1717.5 | 1736.4 | 1719.9 | 0.9905 | 21.9 | 1705.4 / 14.8 |
| flop_light | f32 | 4 | 11402.6 | 11086.6 | 11445.6 | 11090.2 | 0.969 | 21.9 | 11075.7 / 14.8 |
| river | compact | 1 | 13.8 | 31.0 | 35.9 | 30.3 | 0.846 | 21.9 | 15.7 / 14.8 |
| river | f32 | 1 | 14.0 | 32.8 | 36.0 | 32.5 | 0.9032 | 21.9 | 13.5 / 13.6 |
| turn | compact | 1 | 53.1 | 63.4 | 80.4 | 62.2 | 0.7741 | 21.9 | 47.6 / 14.8 |
| turn | f32 | 1 | 206.5 | 217.5 | 233.8 | 216.7 | 0.9271 | 21.9 | 202.1 / 14.8 |
| flop_small | compact | 1 | 421.7 | 444.5 | 449.0 | 443.9 | 0.9887 | 24.0 | 429.3 / 14.8 |
| flop_small | f32 | 1 | 2576.6 | 2599.2 | 2603.8 | 2598.6 | 0.998 | 24.0 | 2584.0 / 14.8 |

### macos-arm64 (macOS-15.8.3-arm64-arm-64bit-Mach-O, 3 CPUs, 7.5 GB)

| spot | storage | threads | model MB (run 3) | peak MB (run 3) | estimate MB (run 4) | peak MB (run 4) | peak / estimate | process alone MB |
|---|---|---|---|---|---|---|---|---|
| river | compact | 3 | 14.1 | 12.0 | 14.1 | 12.0 | 0.8484 | 7.9 |
| river | f32 | 3 | 14.3 | 11.8 | 14.3 | 11.6 | 0.8069 | 7.9 |
| turn | compact | 3 | 55.7 | 45.2 | 55.7 | 46.9 | 0.8431 | 8.0 |
| turn | f32 | 3 | 209.1 | 198.7 | 209.1 | 198.8 | 0.9511 | 8.0 |
| flop_small | compact | 3 | 425.1 | 420.5 | 425.1 | 420.9 | 0.9901 | 7.9 |
| flop_small | f32 | 3 | 2579.9 | 2573.9 | 2579.9 | 2573.2 | 0.9974 | 7.9 |
| flop_light | compact | 3 | 1691.7 | 1687.3 | 1691.7 | 1686.6 | 0.997 | 8.0 |
| flop_light | f32 | 3 | 11400.9 |  | 11400.9 |  | skipped (over 0.8 x available) | 8.0 |
| river | compact | 1 | 13.8 | 11.6 | 13.8 | 11.5 | 0.8303 | 7.9 |
| river | f32 | 1 | 14.0 | 11.6 | 14.0 | 11.6 | 0.8314 | 7.9 |
| turn | compact | 1 | 53.1 | 42.3 | 53.1 | 42.4 | 0.7988 | 8.0 |
| turn | f32 | 1 | 206.5 | 195.6 | 206.5 | 195.5 | 0.9469 | 8.0 |
| flop_small | compact | 1 | 421.7 | 417.4 | 421.7 | 417.1 | 0.9891 | 7.9 |
| flop_small | f32 | 1 | 2576.6 | 2570.3 | 2576.6 | 2571.8 | 0.9981 | 7.9 |

### macos-x86_64 (macOS-15.8.3-x86_64-i386-64bit-Mach-O, 4 CPUs, 15.0 GB)

| spot | storage | threads | model MB (run 3) | peak MB (run 3) | estimate MB (run 4) | peak MB (run 4) | peak / estimate | process alone MB |
|---|---|---|---|---|---|---|---|---|
| river | compact | 4 | 14.3 | 9.6 | 14.3 | 9.7 | 0.6782 | 5.6 |
| river | f32 | 4 | 14.5 | 8.9 | 14.5 | 9.1 | 0.6317 | 5.6 |
| turn | compact | 4 | 56.9 | 45.2 | 56.9 | 43.2 | 0.7585 | 5.6 |
| turn | f32 | 4 | 210.3 | 198.8 | 210.3 | 197.3 | 0.9381 | 5.6 |
| flop_small | compact | 4 | 426.7 | 418.3 | 426.7 | 418.9 | 0.9816 | 5.6 |
| flop_small | f32 | 4 | 2581.6 | 2573.1 | 2581.6 | 2573.2 | 0.9968 | 5.6 |
| flop_light | compact | 4 | 1693.4 | 1687.2 | 1693.4 | 1687.3 | 0.9964 | 5.6 |
| flop_light | f32 | 4 | 11402.6 |  | 11402.6 |  | skipped (over 0.8 x available) | 5.6 |
| river | compact | 1 | 13.8 | 8.8 | 13.8 | 8.9 | 0.6411 | 5.5 |
| river | f32 | 1 | 14.0 | 8.9 | 14.0 | 8.8 | 0.6271 | 5.5 |
| turn | compact | 1 | 53.1 | 40.9 | 53.1 | 40.8 | 0.7681 | 5.5 |
| turn | f32 | 1 | 206.5 | 193.7 | 206.5 | 194.0 | 0.9395 | 5.6 |
| flop_small | compact | 1 | 421.7 | 414.0 | 421.7 | 415.9 | 0.9862 | 5.5 |
| flop_small | f32 | 1 | 2576.6 | 2569.5 | 2576.6 | 2569.5 | 0.9973 | 5.5 |

### windows-msvc (Windows-2025Server-10.0.26100-SP0, 4 CPUs, 17.2 GB)

| spot | storage | threads | model MB (run 3) | peak MB (run 3) | estimate MB (run 4) | peak MB (run 4) | peak / estimate | process alone MB |
|---|---|---|---|---|---|---|---|---|
| river | compact | 4 | 14.3 | 13.4 | 14.3 | 13.2 | 0.9256 | 10.0 |
| river | f32 | 4 | 14.5 | 12.9 | 14.5 | 12.9 | 0.8933 | 9.5 |
| turn | compact | 4 | 56.9 | 47.7 | 56.9 | 46.8 | 0.8214 | 9.5 |
| turn | f32 | 4 | 210.3 | 200.6 | 210.3 | 200.1 | 0.9513 | 9.5 |
| flop_small | compact | 4 | 426.7 | 419.7 | 426.7 | 419.9 | 0.984 | 9.4 |
| flop_small | f32 | 4 | 2581.6 | 2574.2 | 2581.6 | 2575.8 | 0.9978 | 9.4 |
| flop_light | compact | 4 | 1693.4 | 1685.7 | 1693.4 | 1685.3 | 0.9953 | 9.5 |
| flop_light | f32 | 4 | 11402.6 | 11390.0 | 11402.6 | 11388.8 | 0.9988 | 9.5 |
| river | compact | 1 | 13.8 | 12.8 | 13.8 | 12.8 | 0.9256 | 9.5 |
| river | f32 | 1 | 14.0 | 12.8 | 14.0 | 12.8 | 0.9136 | 9.4 |
| turn | compact | 1 | 53.1 | 45.0 | 53.1 | 44.9 | 0.8463 | 9.5 |
| turn | f32 | 1 | 206.5 | 197.8 | 206.5 | 198.1 | 0.9594 | 9.5 |
| flop_small | compact | 1 | 421.7 | 416.8 | 421.7 | 417.1 | 0.989 | 9.4 |
| flop_small | f32 | 1 | 2576.6 | 2572.3 | 2576.6 | 2573.1 | 0.9986 | 9.3 |

### This Mac (M3 Pro, 11 threads; `raw/macos-arm64-m3pro`, model = estimate)

| spot | storage | estimate MB | peak MB | peak / estimate |
|---|---|---|---|---|
| river | compact | 15.4 | 13.8 | 0.899 |
| river | f32 | 15.5 | 12.3 | 0.789 |
| turn | compact | 65.9 | 65.9 | 1.000 |
| turn | f32 | 219.3 | 216.5 | 0.987 |
| flop_small | compact | 438.4 | 443.8 | 1.012 |
| flop_small | f32 | 2593.3 | 2594.6 | 1.001 |
| flop_light | compact | 1705.1 | 1711.8 | 1.004 |
| flop_light | f32 | 11414.3 | skipped (over 0.8 x available) | |

## 4. Analysis and the overhead added

- **macOS arm64, macOS x86_64, Windows: under the estimate on every run** (1-14 MB under; 0.97-0.999 of it on the
  flops; the turn ~10 MB under). Nothing changes there: the estimate stays the model, no golden moves. The Windows
  heap (the default process heap, Rust's `System` allocator) and macOS's libmalloc add nothing the model misses; the
  process alone is 9.5 MB (Windows) and 6-8 MB (macOS) against the model's 13 MB base.
- **Linux (x86_64 and arm64 alike): 17-40 MB over the model** in run 3 (at most 2.4x on the 14 MB river, 1.5x on the
  turn's 57 MB, 1.08x on flop_small compact, 1.02x on flop_light compact). Where it comes from:
  - The process alone is 22-27 MB (macOS 6-8): `RssFile` is 15-17.5 MB in every run, the program's own code and
    read-only data (the kernel maps file pages around each fault; it counts in RSS but is clean and droppable), so the
    anonymous part of the process is about the same as macOS.
  - On trees that deal cards the anonymous memory grows by about 5 MB more per solving thread than the model's scratch
    (`RssAnon` - model: one thread turn -3..-5, flop_small +5..+7; four threads turn +12..+17, flop_small +17..+24): glibc's
    malloc keeps freed scratch blocks resident where macOS's returns them. `MALLOC_ARENA_MAX=1` (run 2,
    `runs_arena1.tsv`) changed peaks by under 4 MB, so it is not the per-thread arenas.
  - flop_light f32 peaks 314 MB under its estimate on Linux (11.09 of 11.40 GB) and 13 MB under on Windows: in 3
    iterations Linux never touches some zero pages of the mapped f32 rows that Windows commits; not a risk (under).
- **Overhead added (Linux only)**: theta-postflop `estimate::os_overhead`: `LINUX_BYTES_BASE` 21 MB on every tree,
  plus `LINUX_BYTES_PER_THREAD` 5 MB per solving thread on trees that deal cards, inside `Memory::base` (so
  `run.estimate.memory_bytes`, `memory_parts.base`, the fit check, storage auto and the compact-lever choice all see
  it). Calibrated on the worst Linux runs: river 20.5 MB over (one thread), turn 33.0 (four), flop_small 38.9 (four),
  23.9 (one); covered by 21, 41, 41 and 26 MB. Run 4: every Linux run at 0.77-0.998 of its estimate, 1.5-18 MB under (flop_light f32 358 MB under; flop_small f32
  0.996, flop_light compact 0.996). Calibrated at 1 and 4 threads (the runners' cores); at 11 or more threads the per-
  thread term is an extrapolation of the same glibc behaviour (an over-estimate costs at most a few tens of MB).
  Test: `estimate::tests::linux_overhead_is_calibrated`.
- **Goldens unchanged**: tests and goldens pin `THETA_MEMORY_OVERHEAD=none` (`.cargo/config.toml`, `golden_api`,
  `golden_cli`), so recorded estimates are the model's on every OS; no golden file was re-recorded. macOS arm64
  estimates are unchanged (the overhead is 0 off Linux).

## 5. CI minutes

Four runs of the five `mem-xplat` jobs, 135.7 job-minutes in all (per run 30-40: Linux 4-7 min, macOS arm64 4-7, Intel
macOS 7-12, Windows 8-11, builds from the rust-cache after the first); no other job ran on the `ci/mem*` branches. A
later re-check is one run, about 40 job-minutes (`scripts/ci-branch.sh BRANCH --name mem-NAME`, or workflow_dispatch,
which also runs everything else).

## Files

- Code: `crates/theta-runtime/src/sysinfo.rs` (`CgroupMemory`, `cgroup_memory`, `cgroup_reclaimable`,
  `parse_memory_stat`, tests), `os.rs` (`platform::cgroup`, `child_peak_memory`, `peak_rss_bytes` on Windows,
  `platform::process_counters`), `examples/mem_probe.rs`; `crates/theta-postflop/src/estimate.rs` (`Platform`,
  `os_overhead`, `memory_on`); `.cargo/config.toml`, golden harnesses (`THETA_MEMORY_OVERHEAD=none`);
  `safety/unsafe_sites.toml`; `.github/workflows/ci.yml` (`mem-xplat`).
- Here: `spots.json`, `measure.sn`, `check.sn`, `raw/run1..run4_<run id>/<os>/` (`runs.tsv`, `runs_t1.tsv`,
  `runs_arena1.tsv`, `machine.txt`), `raw/macos-arm64-m3pro/`.
- Docs: `docs/PLATFORMS.md` (memory table, "Checked on every OS"), `docs/USAGE.md` ("Estimates per OS"), sysinfo.rs's
  table.
