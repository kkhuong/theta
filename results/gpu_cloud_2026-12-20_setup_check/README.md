# Theta's one-command setup on a clean real-NVIDIA Linux machine (2026-12-20)

The question: does `scripts/setup.sh --yes`, run as a user runs it, take a bare Linux box with an NVIDIA GPU to a
working GPU path? It was tested in CI containers and on GitHub's runners (lavapipe, WARP) only
(results/setup_2026-12-19). Here it runs on rented RTX 4090 pods.

Made by `scripts/gpu-cloud/runpod.sh run --gpu "NVIDIA GeForce RTX 4090" --cloud community --minutes 35
--script scripts/gpu-cloud/setup_check.sh --commit <mirror commit> --yes`. The pod uses the image runpod.sh always
uses (`ubuntu:24.04`, 40 GB container disk, `NVIDIA_DRIVER_CAPABILITIES=all`). Its start command installs only git,
ca-certificates and curl and clones the public mirror at the commit. `setup_check.sh` then runs
`scripts/setup.sh --yes` with every line stamped with the seconds since it started, then `theta tune --quick`, then a
river `postflop_solve` with `device: "gpu_only"` (the GPU or an error) and the same on the CPU. It packs this folder
into the pod's log. The pod terminates when the script exits.

**Ante structure**: none. The check solve is a river spot (Kh7d2c5s9h, pot 100, stack 200, bets 33/75 %, raise 100 %,
300 iterations max, accuracy 0.1 %), postflop with no ante; the dead money is in the pot.

## Result (run 2, the fixed setup.sh, commit f951391 on the mirror)

**It works end to end.** The run took 11 min 4 s from the bare image to the binaries. Vulkan saw the RTX 4090. The
tuned build was used. Setup's own GPU solve ran on the GPU (wgpu kernel). `theta tune --quick` measured the GPU
(26 s). The `gpu_only` solve ran on the GPU, with exploitability 0.0849 % against 0.0849 % on the CPU and game value
43.3643 / 56.6357 on both.

Machine: Runpod community pod `pv7ngc8wpbhp7b`, NVIDIA GeForce RTX 4090 (24 GB), driver 580.196.07, Intel Xeon
Platinum 8352V (144 threads visible, 2.1 GHz), 755 GB RAM, kernel 6.8.0-139, Ubuntu 24.04.5 (`machine.txt`).

| step (setup.sh's own lines) | start | took |
|---|---|---|
| detection; Rust via rustup (minimal profile, 1.100.1) | 0 s | 14 s |
| `apt-get update` | 14 s | 2 s |
| C compiler (`build-essential pkg-config`) | 16 s | 25 s |
| Vulkan loader (`libvulkan1 vulkan-tools`) | 41 s | 4 s |
| NVIDIA libraries' dependencies (`libglvnd0 libegl1`), **new** | 45 s | 17 s |
| NVIDIA: the 580.196.07 libraries and the ICD were already mounted; Vulkan sees the GPU | 62 s | 1 s |
| Python for the tuned build's check (`python3`), **new** | 63 s | 8 s |
| portable build (`cargo build --release --locked -p theta-cli -p theta-server -p theta-pio`, gpu-wgpu, fat LTO) | 71 s | 4 m 32 s |
| tuned build (`-C target-cpu=native`: avx2, avx512f, fma) + same-bits check: same answers, used | 343 s | 5 m 19 s |
| setup's GPU solve, summary | 664 s | 0 s |

Total build time was 9 m 51 s of the 11 m 4 s. apt added 92 packages (`raw/apt_packages_added.txt`). libegl1 pulls in
Mesa's EGL (libllvm20, mesa-libgallium), which accounts for most of them besides gcc and python3. Disk used: 1.2 GB
`target/`, 1.2 GB `target-native/`, 0.8 GB Rust. `theta tune --quick` on this machine chose the GPU for
river/small/chipev and river/small/payoffs, and the CPU for river/small/exact and turn/medium/exact (`raw/tune.json`).
Its 2.1 GHz Xeon threads make a weak CPU baseline. The RTX 4090 run on an i5-13600K
(results/gpu_cloud_2026-12-20_nvidia_geforce_rtx_4090_b) kept every class on the CPU. The `gpu_only` solve took
2.2 s wall time against 47 ms on the CPU: a tiny river, so most of it is the GPU's start-up.

## Run 1 (as merged on main, commit 542ad1d on the mirror): two bugs (`run1_before_fixes/`)

Same pod type, same driver (pod `bnibvdqpavc72n`). setup.sh exited 3 after 7 m 54 s:

1. **Vulkan listed no device.** In this pod the runtime mounts NVIDIA's graphics libraries (`libGLX_nvidia.so.0`,
   `libnvidia-glvkspirv`) and `/etc/vulkan/icd.d/nvidia_icd.json`. setup.sh took the "libraries and ICD present" branch
   and installed nothing more. But `libGLX_nvidia` links against libglvnd's `libGLdispatch`, which the bare image lacks.
   The loader therefore skipped the ICD, and every solve fell back to the CPU. The two earlier RTX 4090 benchmark
   pods worked only because bench_gpu.sh / nvidia_vulkan.sh install `libglvnd0` themselves.
   **Fix**: when the libraries are present (mounted, or from a `.run` install), setup.sh now installs the same
   dependencies as on the extraction path (`nv_runtime_pkgs`: `libglvnd0 libx11-6 libxext6 libegl1`). In run 2,
   `libglvnd0 libegl1` were the missing ones, and Vulkan then showed the RTX 4090.
2. **The tuned build was built and then thrown away.** `scripts/same-bits.sh` compares the answers with Python. The
   bare image has none, so every case printed `: command not found` / `NO OUTPUT`, and setup fell back to the
   portable build after 3 m 55 s of building. **Fix**: setup.sh installs `python3` (asked; `python` on Arch) before the
   builds when neither `snake`, `python3` nor `python` exists. If that is declined or fails, it skips the tuned build
   before building it. same-bits.sh now stops at once with "needs Python" instead of reporting 17 empty answers.

Also improved: when Vulkan lists no device, setup.sh prints the loader's own errors. Before, it printed only the part
after `Devices`, which was empty here. setup_check.sh records the full `vulkaninfo --summary` and `ldd` of
`libGLX_nvidia` in `raw/after.txt`.

Unrelated: gpu.yml's `bench-script` job had failed since 09:16 in its tune step (`cargo: command not found`:
rustup's cargo was not on that step's PATH). It was fixed here and, at the same time, on main. Main's fix was kept
in the merge.

## Cost

| run | pod | minutes billed | cost |
|---|---|---|---|
| 1 (before the fixes) | bnibvdqpavc72n | 10 | $0.057 |
| 2 (fixed) | pv7ngc8wpbhp7b | 14 | $0.079 |

Both runs were RTX 4090 community pods at $0.34/h: $0.136 in all (runpod.sh's rate × minutes estimate, in
`results/gpu_cloud/ledger.tsv`). One launch attempt got "no instances available" and cost nothing.

## Files

`summary.txt` (what the pod printed), `step_times.txt`, `setup_summary.txt` (setup's own summary), `machine.txt`;
`raw/setup.txt` (setup.sh's full output, stamped), `raw/before.txt` / `raw/after.txt` (tools, ICD files, mounted
NVIDIA libraries, vulkaninfo, disk), `raw/apt_packages_added.txt`, `raw/tune.json`, `raw/solve_{gpu_only,cpu}.json`.
