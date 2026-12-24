# Rented-GPU benchmark sessions (Runpod)

The real-GPU measurement of the portable wgpu kernel (results/gpu_xplat_2026-12-19/README.md, "The plan for the
real-GPU measurement"; docs/PLATFORMS.md, "Portable GPU kernel") on a rented NVIDIA or AMD GPU.

- `bench_gpu.sh` runs **inside the pod**: builds the checkout with `--release --features gpu-wgpu`, runs the kernel's
  tests (`THETA_GPU_TEST=1`), times CPU vs wgpu (`wgpu_bench`: river_polar, river, river_big, river_wide, turn; chip
  EV, ICM, low_memory; medians of 3; the one-set-of-sweep-rows A/B; one-thread CPU baseline), then theta's end-to-end
  solve with `device: "gpu"` vs `"cpu"` and `theta tune` (not saved) if 20 minutes are left. Results:
  `results/gpu_cloud_<date>_<gpu>/` (README with the settings and the ante structure, machine.txt with the commit,
  driver, CPU, Vulkan ICD; raw/ with nvidia-smi, vulkaninfo, every run). Needs no key and no SSH.
- `nvidia_vulkan.sh` (called by bench_gpu.sh first): Runpod's runtime mounts only the compute and utility parts of
  the NVIDIA driver (phase 0, results/gpu_cloud_2026-12-19_nvidia_l4_phase0: no `libGLX_nvidia.so.0`, wgpu found no
  adapter, even with `NVIDIA_DRIVER_CAPABILITIES=all`). It records what the container has, adds the host driver
  version's user-space graphics libraries from NVIDIA's installer (`.run`, extracted only: no kernel module, nothing
  mounted replaced), writes the ICD file, and requires `vulkaninfo` to show the NVIDIA GPU. If not, bench_gpu.sh
  stops before the build (a few minutes) and prints the diagnosis. `THETA_BENCH_VULKAN_ONLY=1`: only this probe.
  It is one self-contained call in bench_gpu.sh so that `scripts/setup.sh --yes` (slot a's one-command setup: Rust,
  Vulkan loader, Mesa, the matching NVIDIA user-space libraries, the ICD, adapter check; in progress 2026-12-19) can
  replace it once merged.
- `runpod.sh` runs **on the Mac**: prices, balance, budget guard, launch (GPU or CPU pods; `--ssh`: a pod to work in
  over ssh, "CPU pods over ssh" below), logs, fetch, terminate, cleanup, the ledger.
  `--script scripts/gpu-cloud/NAME.sh` runs another in-pod script instead of bench_gpu.sh (same stops, results
  block and ledger).
- `gpu3_icm_tests.sh` runs **inside the pod** (`--script`, with the CUDA image): 3-way solves under ICM, bounties and FGS:
  the CubeCL tests on CUDA and Vulkan, the operation's, the bench against the CPU, and chip EV against the engine before
  (results/3way_icm_gpu_2026-12-24).
- `setup_check.sh` runs **inside the pod** (`--script scripts/gpu-cloud/setup_check.sh`): the one-command setup checked
  on the bare `ubuntu:24.04` image, as a user runs it: `scripts/setup.sh --yes` (Rust, the Vulkan loader, the NVIDIA
  user-space libraries / ICD, the gpu-wgpu feature, the portable and tuned builds, the adapter check), then
  `theta tune --quick` and a tiny `postflop_solve` with `device: "gpu_only"` (and the same on the CPU). Records the
  apt packages setup added, each step's start and duration (`step_times.txt`, from setup.sh's own lines stamped with
  the seconds since it started), setup's summary, and the solves, in `results/gpu_cloud_<date>_setup_check/`. Fails
  fast: when setup.sh fails nothing else runs and the results print at once (2 idle minutes). gpu.yml's
  `setup-check-script` job runs it on lavapipe (`THETA_SETUP_ARGS="--yes --gpu --portable"`) on pushes to `gpu/**`.
- `bench_cubecl.sh` runs **inside the pod** with `--script scripts/gpu-cloud/bench_cubecl.sh`: the CubeCL prototype
  (results/gpu_cubecl_2026-12-20) against the hand-written WGSL kernel, CubeCL on Vulkan and on CUDA (use
  `THETA_POD_IMAGE=nvidia/cuda:12.8.1-base-ubuntu24.04`: on two community 4090 hosts with `ubuntu:24.04` `cuInit`
  failed with 999). `THETA_BENCH_DEV=1` (wait for `/root/dev-go`, for patching through the exec API) and
  `THETA_BENCH_SKIP_MAIN=1` (only the variants' A/B) are passed to the pod.

It also runs the bounds-checked shader A/B (`THETA_WGPU_CHECKED=1` against the unchecked default, which
`create_shader_module_trusted` gives since 2026-12-20) and the small flop on the GPU with its sums-sync time and peak
RSS (results/gpu_wgpu_fixes_2026-12-20).

## Budget and stops (our rule)

- $30 in all for these sessions (the owner raised it from $15 to $25, then $30, on 2026-12-20; `THETA_GPU_BUDGET` overrides).
- The guard measures spending **on the account**: spent = `THETA_GPU_DEPOSITED` (everything ever deposited on the
  Runpod account, default 30) minus the current balance (GraphQL `clientBalance`, the same read as `balance`), never
  less than the ledger's total. Raise `THETA_GPU_DEPOSITED` with every top-up, or the guard undercounts by the
  difference (while it is set higher than the real deposits, it overcounts: the safe side). `launch` prints GPU,
  $/h, planned minutes, the worst-case cost (minutes + 30), the balance, the spent figure (plus the rest of the worst
  case of pods still running, from their launch records), refuses when spent + this launch's worst case would pass
  the budget, refuses when the balance cannot be read, and launches only with `--yes`. Until 2026-12-20 the guard
  summed this checkout's ledger, which missed rows still on unmerged branches ($1.84 shown when the account had
  spent ~$8.95).
- The ledger stays the per-run log: every session's actual cost goes into `results/gpu_cloud/ledger.tsv`
  (committed; `terminate` and `run` append it, `ledger-add` for a console session). `balance` shows both figures.
- A pod launched by `runpod.sh` has three independent stops: (1) its command runs under `timeout` (minutes + 30), and
  the pod is created with `restarts: {policy: NEVER, terminateOnExit: true}`, so when the container exits (results
  printed, 10 idle minutes for the log to be read, or the timeout) Runpod **terminates** the pod; (2) `stopAt` at
  minutes + 30 (Runpod stops it; no volume is mounted, so a stopped pod costs nothing); (3) a local watchdog
  (`nohup`, terminates through the API at minutes + 30; needs the Mac awake). `run` terminates in an EXIT trap
  whatever happens, then reports the cost. `cleanup` terminates every pod named `theta-bench-*`.
- Inside the pod, `bench_gpu.sh` holds the work to `THETA_BENCH_MINUTES` (default 60) with `timeout`, packs whatever
  finished, prints it, waits `THETA_IDLE_MINUTES` (10), exits.

## Commands (on the Mac)

    scripts/gpu-cloud/runpod.sh price [--gpu "NVIDIA L4"] [--cloud secure]   # $/h and stock; --all lists every GPU
    scripts/gpu-cloud/runpod.sh balance
    scripts/gpu-cloud/runpod.sh launch --gpu "NVIDIA L4" --minutes 60 --dry-run   # the guard and the request body, key redacted
    scripts/gpu-cloud/runpod.sh run --gpu "NVIDIA L4" --minutes 60 --yes          # the whole session, always terminated
    scripts/gpu-cloud/runpod.sh run --gpu "NVIDIA GeForce RTX 4090" --cloud community --minutes 30 \
        --script scripts/gpu-cloud/setup_check.sh --commit SHA --yes                # the one-command setup on a real GPU
    scripts/gpu-cloud/runpod.sh status | logs POD [--follow] | fetch POD | terminate POD | cleanup
    scripts/gpu-cloud/runpod.sh fetch-from-text LOGFILE                           # decode a saved console log
    scripts/gpu-cloud/runpod.sh ledger-add --gpu "NVIDIA L4" --cloud secure --minutes 70 --cost 0.81 --note console

GPUs: `"NVIDIA L4"` (secure only, $0.69/h on 2026-12-19), `"NVIDIA GeForce RTX 4090"` (community $0.34, secure
$0.89), `"AMD Instinct MI300X OAM"` (secure $2.39, out of stock on 2026-12-19; Vulkan through Mesa RADV, untested), or
any id from `price --all`. `--commit` defaults to the public mirror's main; `--quick` is a short smoke run.

API: REST v2 (`https://api.runpod.io/v2`: create with `stopAt` and `restarts`, the SSE log stream, exec, terminate,
billing) with the REST v1 delete as terminate's fallback; GraphQL (read only) for balance and prices. The key is read
from `~/.runpod/key` into a variable and given to curl on a file descriptor: never printed, in argv, in a URL, in
the ledger or in the pod.

## One launcher, thin jobs (2026-12-21)

`runpod.sh` is the one tool for pods. It handles the health check, the code, the network test, the budget guard, the
watchdog and the ledger. A job is only its in-pod script. The rule is to share code wherever it costs no speed, so
do not copy a `pod.sh` per project. Point the per-job scripts here instead.

    scripts/gpu-cloud/runpod.sh launch --gpu "NVIDIA GeForce RTX 4090" --ssh --code --minutes 60 --yes
    scripts/gpu-cloud/runpod.sh run --script scripts/gpu-cloud/bench_gpu.sh --minutes 60 --yes

**Code by a one-commit download.** The pod runs `git fetch --depth 1` of one commit of the public mirror into
`/opt/theta`. A full clone ran at ~8 MB/min on one host and never finished. One commit is about 320 MB and took
14 s at 23 MB/s.

- `--commit SHA`: that public commit (main, or a branch that `scripts/ci-branch.sh` pushed).
- `--code`: this checkout's HEAD, committed work only. The launcher picks the newest commit of `origin/main` under HEAD
  (`THETA_CODE_BASE` for another base) whose `theta/` tree is on the mirror's main. It sends the rest as a patch.
  `scripts/secret-scan.sh BASE..HEAD` must pass first, or nothing is sent.
  A patch over 256 KB (base64) goes over ssh once an ssh box is ready. A script pod refuses it: push the branch with
  ci-branch.sh and pass `--commit`. `results/gpu_cloud/` is left out of the patch.
- Without either: a script pod takes the mirror's main; an ssh box gets no code.

Private data still goes only by an explicit copy over ssh. Runpod's key is never in argv, URLs or the pod.

**Network test.** The one-commit fetch is timed. Under `THETA_MIN_MBPS` (default 5) MB/s the pod prints
`THETA-NET SLOW` and exits. The launcher then treats it like an unhealthy GPU: it terminates the pod, books the cost,
records the host in `.bad_hosts.tsv` as "slow network", and retries elsewhere. A pod with code is ready at
`THETA-POD-READY`, after the GPU check, the fetch and the patch.

## Results are never lost (2026-12-21)

Cloud results cost money, so they are kept and committed: raw logs, timings, failed runs and machine info included.

- **Write everything under `/root/out`** in an ssh box, or name another folder with `--results DIR` at launch. Anything
  outside that folder is not copied.
- **The machine is recorded first**, in `pod_machine.txt` in that folder: CPU model, threads and the container's CPU
  quota, memory, GPU and driver, commit, the hash of a small `--code` patch, the Mac commit it was launched from. The
  compiler is added at the first copy after its install. A script pod prints it in its log. A folder that holds only this
  file counts as empty.
- **During the run** the launcher copies that folder to `results/gpu_cloud/pods/POD/` every 2 minutes
  (`THETA_SYNC_SECS`). For a script pod it saves the pod's log.
- **Before terminating**, `terminate`, `run` and `cleanup` copy it once more and compare every file with the pod's
  sha256 list. They write `SHA256SUMS` and `POD.txt` (machine, commit) next to the files. A script pod's results block is
  checked the same way.
- **If that copy fails, or the folder is empty, the pod is not terminated.** Fix it and run `terminate` again
  (`runpod.sh fetch POD` copies without terminating). `--discard-results` terminates without a copy.
- **The cost cap still wins.** The watchdog tries the copy for 3 minutes, then terminates the pod whatever happens.
  Runpod's own stop time does not wait. A refused pod costs money until one of them ends it.
- A file the job overwrites keeps its older copy as `NAME.N.old`, and a file deleted in the pod stays on the Mac.
- `--private` at launch keeps the copies in the git-ignored `results/gpu_cloud/.private/`, for jobs on library data.
- Not covered: a pod that never ran a job (unhealthy host, failed patch), and the last minutes before a hard stop if the
  copy fails.

Then commit the folder. Test, without a pod or a key: `scripts/gpu-cloud/test_results.sh`.

## GPU health check and bad hosts (2026-12-21)

Every GPU pod checks its GPU before anything else: `nvidia-smi -L`, that `/dev/nvidia-uvm` opens, and `gpu_probe.c`
(built in the pod from libcuda alone: `cuInit`, a context, a 1 MiB allocation). It prints `THETA-GPU-OK` or
`THETA-GPU-UNHEALTHY` and exits on a failure, which terminates the pod. `launch` (and `run`) waits for the result
(up to 15 minutes). On a failure it terminates the pod, which books the minutes in the ledger with the reason
"unhealthy GPU host". It then records the host (Runpod's machine id, else the ssh host) in
`results/gpu_cloud/.bad_hosts.tsv` (local, not committed) and launches again, `--retries N` times (default 2).
After a community host fails, the retry moves to secure cloud. A pod that lands on a host already in that list is
refused without waiting. This was found on 2026-12-21: two community RTX 4090 pods landed on one host whose
`/dev/nvidia-uvm` answered EIO. nvidia-smi passed there, cuInit failed with error 999, and every CUDA and Vulkan run
failed. `THETA_GPU_HEALTH=0` turns the check off.

## How results come back

`bench_gpu.sh` prints a summary table and the results folder as a base64 tarball between
`=====THETA-RESULTS-BEGIN <name>.tgz sha256=<hex>=====` and `=====THETA-RESULTS-END=====` (lines of 1000
characters, about 100-300 lines). `run` follows the pod's log stream (v2 `GET /pods/{id}/logs`) into
`results/gpu_cloud/.log-POD.txt` and decodes it; `fetch POD` reads the log (or, failing that, the tarball through
`POST /pods/{id}/exec`). From the web console: copy or download the pod's logs into a file, then `fetch-from-text`
(timestamps or other prefixes before each line are fine; the checksum must match). A restarted container prints
the same block again instead of rerunning.

## CPU pods over ssh (x86 CPU work, 2026-12-20)

For CPU measurements (results/cpu_x86_2026-12-20) a pod is a plain x86 machine reached over ssh, with the work copied
in by rsync (a branch not yet on the public mirror included):

    scripts/gpu-cloud/runpod.sh price --cpu all                                   # CPU flavours, $/vCPU/h
    scripts/gpu-cloud/runpod.sh launch --cpu cpu3c --vcpu 8 --ssh --minutes 50 --yes
    scripts/gpu-cloud/runpod.sh ssh POD                                           # the ssh command (direct, 22/tcp)
    rsync -az -e "ssh -p PORT" --exclude results/ --exclude 'target*/' theta/ root@HOST:/root/theta/
    scripts/gpu-cloud/runpod.sh terminate POD                                     # when done (or let it end)

- `--cpu FLAVOR --vcpu N`: a CPU pod (secure cloud; 2026-12-20: cpu3c $0.03 and cpu5c $0.035 per vCPU-hour, 2 GB RAM
  per vCPU; cpu3c was an AMD EPYC 9654, cpu5c an EPYC 9575F, both with AVX-512). `--ssh` works for GPU pods too: their
  hosts are other x86 processors (an RTX 3070 community pod ran on a Threadripper PRO 5995WX and on an EPYC 7B12, an
  RTX 4090 on an Intel Xeon Platinum 8352V); the host is random per launch, so read `/proc/cpuinfo` first.
- `--ssh`: no script and no clone; the container installs sshd, trusts the public key from
  `~/.ssh/id_ed25519.pub` (`THETA_SSH_PUBKEY=FILE`; only the key type and key go into the pod, not the comment) and
  waits `--minutes`, then exits, so Runpod terminates it; `touch /root/stop` ends it earlier. The three stops above
  hold as for any launch.
- Some community hosts publish no TCP port: `ssh POD` then keeps answering "no direct ssh yet". Such a pod can still be
  driven through the v2 exec API (`POST /v2/pods/{id}/exec`: a command of up to 256 arguments of 4096 characters,
  25 s, 1 MiB of output): files go in as base64 arguments, long jobs run under `nohup`, results come back as base64.
- In a container `perf` is not allowed (`perf_event_paranoid` 4); valgrind's callgrind works (no AVX-512 code).

## The web console instead of the script

Deploy a pod (Pods > Deploy, GPU e.g. L4, secure cloud) with a custom template / "Edit template":

| setting | value |
|---|---|
| Container image | `ubuntu:24.04` |
| Container disk | 40 GB |
| Volume disk | 5 GB at `/workspace` (keeps the done marker, so a restarted container only reprints the results) |
| Exposed ports | none needed (remove the HTTP / TCP defaults) |
| Environment | `NVIDIA_DRIVER_CAPABILITIES=all`, `THETA_COMMIT=<mirror commit>`, `THETA_BENCH_MINUTES=60` (optional: `THETA_IDLE_MINUTES=10`, `THETA_BENCH_QUICK=1`, `THETA_BENCH_TUNE=0`) |
| Container start command | the output of `runpod.sh start-command` (below) |

    bash -c "export DEBIAN_FRONTEND=noninteractive; rm -rf /opt/theta; apt-get update -qq && apt-get install -y -qq git ca-certificates curl >/dev/null && git clone -q https://github.com/kkhuong/theta /opt/theta && git -C /opt/theta checkout -q $THETA_COMMIT && exec bash /opt/theta/scripts/gpu-cloud/bench_gpu.sh"

Nothing inside the container can stop billing (it has no key): terminate the pod in the console when the END marker
is in the logs (or after `THETA_BENCH_MINUTES` + 15 minutes at most), then record the cost with `ledger-add`.

`NVIDIA_DRIVER_CAPABILITIES=all` should make the NVIDIA container toolkit mount the driver's graphics libraries, but
Runpod's runtime did not (phase 0); `nvidia_vulkan.sh` adds them either way. bench_gpu.sh records the ICD in
machine.txt and pins `THETA_GPU_ADAPTER=nvidia`, so it never times Mesa's llvmpipe by mistake.

## Checked for free first

`.github/workflows/gpu.yml` job `bench-script` runs the pod's start command in an `ubuntu:24.04` container on GitHub
(lavapipe, quick mode) and decodes the log with `fetch-from-text`, after installing driver 595.112.13's graphics
libraries with `nvidia_vulkan.sh --extract-only` (no GPU there, so only the install is checked), on pushes to `gpu/**`:
`scripts/ci-branch.sh REF --prefix gpu`.
