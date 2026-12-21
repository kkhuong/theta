# One-command setup with GPU dependencies (2026-12-19)

The decision: setting up or building theta also installs the right dependencies, such as Vulkan. The case that started it: a
Runpod container with an NVIDIA L4 (driver 595.112.13) had no Vulkan ICD or user-space graphics libraries, so wgpu found
no adapter and every GPU solve ran on the CPU without anyone noticing (results/gpu_cloud_2026-12-19_nvidia_l4_phase0).

What was built: `scripts/setup.sh` (macOS, Linux, FreeBSD; POSIX sh, so it runs under dash, busybox ash and
macOS's bash 3.2 alike) and `scripts/setup.ps1` (Windows PowerShell 5.1 and pwsh). What they do per OS and GPU, the
options and exit codes: docs/PLATFORMS.md, "Setup". `scripts/setup.sh --deps-only --yes` is the shared piece for
the GPU pods (scripts/gpu-cloud): the driver and its check, no build, exit 0 only when Vulkan sees the GPU.

## Decisions

- **NVIDIA in containers: extract NVIDIA's installer, don't run it, don't use distro packages.** The container
  runtime bind-mounts the host driver's compute libraries (libcuda, libnvidia-ml, ...). Distribution packages
  (`libnvidia-gl-<major>`) and the full `.run --no-kernel-module` install would both try to write over those mounts and
  can fail or shadow them. Extracting the `.run` of exactly the host driver's version and copying only the
  `lib*nvidia*.so.<version>` files that are missing (not glvnd's libEGL / libGL copies) is what scripts/gpu-cloud/nvidia_vulkan.sh
  proved on the L4. setup.sh reuses that method, generalised (x86_64 and aarch64, Debian, Fedora, Arch and openSUSE
  library directories, the directory where the runtime mounted libcuda).
- **On a normal host, only the distribution's package of exactly the running version.** If the package manager has no
  package of that version, setup says so and stays on the CPU: a mismatched user-space driver does not work with the
  loaded kernel module.
- **Build with the GPU feature whenever a GPU is found, even if its driver is not working yet.** Fixing the driver later
  then needs no rebuild, and `auto` stays on the CPU until `theta tune` measured the GPU faster, so the feature alone
  changes no answer and no speed.
- **Windows: DXC downloaded, not bundled.** Microsoft's v1.8.2502 archive, SHA-256 of the zip and of each DLL pinned in
  setup.ps1, copied next to the binaries (wgpu loads `dxcompiler.dll` from the program's folder first) with DXC's licence
  files. dxcompiler.dll is LLVM/MIT; dxil.dll is under Microsoft's licence, whose "Distributable Code" clause allows
  shipping it with an application (NOTICE). Vulkan and DX12 come with the GPU driver on Windows, so nothing else is
  installed there.

## Should `gpu-wgpu` be a default feature?

Measured by setup.yml's `feature-cost` job: clean `cargo build --release --locked -p theta-cli -p theta-server` (fat
LTO, the shipped profile), each in its own empty target folder, crates fetched beforehand, on GitHub's 4-vCPU runners
(CI runs 50583723838, setup3, setup4).

| Runner | Without | With `gpu-wgpu` | Build time | `theta` size |
|---|---|---|---|---|
| ubuntu-24.04 (3 runs) | 200 / 255 / 198 s | 234 / 300 / 235 s | +17-18 % (+35-45 s) | 116.0 -> 120.7 MB (+4.0 %) |
| windows-2025 (2 runs) | 402 / 396 s | 528 / 517 s | +30-31 % (+121-126 s) | 118.7 -> 124.3 MB (+4.7 %) |

**Decision: not flipped.** The cost is modest for a single build, but the goal (users get the GPU path without knowing
features) is met by setup, which picks `gpu-wgpu` whenever it finds a GPU. Flipping it would instead charge every build
that does not need it: every CI test shard (Linux x86_64 / aarch64, macOS, Windows, 3 shards each) and every agent's
slot build would compile wgpu and naga, about +18 % on Linux and +31 % on Windows, and Cargo cannot make a default
feature per OS, so macOS builds would compile wgpu's Metal backend too, which is not the Mac's GPU path (the native
Metal kernel is). `auto` would stay on the CPU either way, so neither choice risks correctness or speed. To flip later:
`default = [..., "gpu-wgpu"]` in theta-cli's and theta-server's Cargo.toml, and gpu.yml's separate builds become
redundant.

## The processor-tuned build by default (decided 2026-12-19, after GTOpen 1.51)

Idea credited to GTOpen (github.com/MatthewPDingle/GTOpen, v1.51.0): it now builds for the user's own processor by
default (CPU solves 37 -> 31 s on a Ryzen). setup.sh / setup.ps1 now run scripts/build-native.sh / .ps1 after the
portable build (same features through THETA_FEATURES, the new hook in both scripts), keep its same-bits check
(scripts/same-bits.sh: every model and storage, byte-identical answers) and use the portable build if the tuned
one fails to build or differs. `--portable` / `-Portable` skips it; it runs only for the release profile.

Extra build time (the tuned build and its check, after the portable build; the same feature-cost job):

| Runner | Portable (gpu-wgpu) | + tuned build and same-bits check | Chosen |
|---|---|---|---|
| ubuntu-24.04 | 235 s | +288 s | target-native (same bits) |
| windows-2025 | 517 s | +580 s | target-native (same bits) |

So a first setup takes about twice as long (Linux 235 -> 523 s, Windows 517 -> 1097 s on 4 vCPUs). On Apple silicon the portable build already targets the M1 and later
(docs/PLATFORMS.md); the tuned copy matters most on x86_64 (AVX2, FMA, AVX-512). Its speed was not measured here
(GTOpen's number is theirs; theta's own x86 A/B is `scripts/x86-ab.sh`).

## Tested

- macOS (this Mac, M3 Pro): `scripts/setup.sh --dry-run`, and a real run in slot a with `--profile fast-test`: nothing
  to install, `--features gpu` build (1m06s incremental), the verification solve ran on the GPU (Metal). Nothing was
  installed on the Mac (no sudo).
- CI, setup.yml: containers debian:12, ubuntu:24.04, fedora:41, archlinux, opensuse/tumbleweed, alpine:3.21 (dry runs for
  none / AMD / Intel / NVIDIA host / NVIDIA container; real installs of the loader, vulkaninfo and lavapipe, a second run
  installing nothing; AMD without a GPU exits 3; in Ubuntu the NVIDIA 595.112.13 libraries extracted from NVIDIA's
  installer, libGLX_nvidia.so.0 and the ICD in place); the Ubuntu runner (install, gpu-wgpu build, the solve ran on
  lavapipe, idempotent second run); the Windows runner (DXC downloaded and SHA-256 checked, gpu-wgpu build, the solve ran
  on WARP through DX12); macOS dry run.
- Bugs CI found and fixed: lspci's "Non-VGA unclassified device" (an Intel PIIX4 bridge) counted as an Intel GPU, now
  matched by PCI display class 0300 / 0302 / 0380; an empty `WGPU_BACKEND` (a CI matrix setting it for one OS) makes wgpu
  enable no backend, so setup unsets an empty one; openSUSE's minimal image has no awk, so vulkaninfo is parsed in plain
  sh; the verification river was cut to one bet size (WARP compiled the bigger tree's kernel for 20 minutes).
- Not tested: real NVIDIA, AMD or Intel GPUs on Linux hosts (the distribution-package path for NVIDIA), NVIDIA's
  extraction on a real GPU through setup.sh (the method itself is proven by nvidia_vulkan.sh on the L4), Windows with a
  real GPU (Vulkan through the vendor driver), Windows on ARM, FreeBSD, rustup and the Visual Studio build tools install
  (CI runners have both).
