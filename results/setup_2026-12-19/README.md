# One-command setup with GPU dependencies (2026-12-19)

Kevin: "when we set up/build theta, we also install the right dependencies like Vulkan". The case that started it: a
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

(Measured by setup.yml's `feature-cost` job: clean `cargo build --release` of theta-cli and theta-server, fat LTO,
on GitHub's 4-vCPU runners.)

PENDING
