# Phase 0 on a rented NVIDIA L4 (Runpod, 2026-12-19): no Vulkan in the container

The first real-GPU session for the wgpu kernel (results/gpu_xplat_2026-12-19), deployed from the Runpod web console
with `runpod_phase0.sh` as the start command (public mirror's main; no key in the pod). Pod `6oqbfzxt5y7yd8`,
secure cloud, about 9 minutes, **about $0.11** (results/gpu_cloud/ledger.tsv). Full log: `pod_log.txt`.

**Ante structure**: none; postflop spots, no ante; the dead money is in the pot.

Machine: NVIDIA L4 (23 GB), driver 595.112.13, CUDA 13.2; AMD EPYC 9554, 15 cores; image
`runpod/pytorch:3.1.0-cu1320-torch280-ubuntu2404`; env `NVIDIA_DRIVER_CAPABILITIES=all`.

## What happened

- **wgpu found no adapter.** `THETA_GPU_TEST=1` turned that into 4 failed tests of 7 (the 3 that passed need no
  adapter: shader validation, refusals, the cut). Every `device: "gpu"` solve ran on the CPU ("solved on the CPU: no
  GPU adapter"). The script's fallback ICD file pointing at `libGLX_nvidia.so.0` did not help: the library is most
  likely not in the container. Runpod's runtime appears to mount only the compute and utility parts of the driver,
  whatever `NVIDIA_DRIVER_CAPABILITIES` says; Mesa was not installed, so there was not even llvmpipe.
- CPU timings (theta `postflop_solve`, river 1000 iterations about 0.14 s, turn 200 iterations about 0.66 s, 15
  threads) and `theta tune --thorough` (217 s; postflop threads 15, turn 0.018 s per iteration on one thread,
  `postflop_estimate_scale` 0.735) are in the log; they are CPU-only numbers for this EPYC container.
- `theta tune` said "no GPU path in this build or machine (cargo build --release --features gpu, macOS)" in a
  `gpu-wgpu` build: misleading. tune does measure the wgpu device (`gpu_ready`: built and an adapter found); here the
  adapter was missing. Fixed on 2026-12-19 (theta-study `spots::gpu_unready_reason`): tune, `postflop_report`'s
  both-device refusal and the device note now say whether the build lacks the GPU or the machine lacks an adapter,
  and tune's header names the wgpu adapter off macOS.

## Fix for the next session

`scripts/gpu-cloud/nvidia_vulkan.sh` (run by bench_gpu.sh before anything is built): diagnose what the container has
(`/proc/driver/nvidia/version`, the `*nvidia*` libraries, `ldconfig -p`, the ICD files, the mounts), then add the
missing user-space graphics libraries of the host's exact driver version from NVIDIA's own installer
(`NVIDIA-Linux-x86_64-595.112.13.run`, 423 MB, extracted with `-x`, never run: no kernel module, nothing the runtime
mounted is replaced), write the ICD file from the installer's template, and require `vulkaninfo --summary` to show the
NVIDIA GPU. Without it bench_gpu.sh stops before the Rust build (fail fast: a few minutes, cents) and prints the
diagnosis. `THETA_BENCH_VULKAN_ONLY=1` runs only that probe.
