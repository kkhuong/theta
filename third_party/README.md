# third_party: outside code Theta builds with a change

Each folder is a copy of an outside crate with a small change Theta needs and the upstream crate does not offer yet.
Cargo uses the copy through `[patch.crates-io]` in the workspace `Cargo.toml`. The folders keep their own licence
files, and every copy is listed in `NOTICE`. Unlike `vendor/` (read-only reference clones, never built), these are
part of Theta's build and are committed. Edit only the lines marked as Theta's change.

## wgpu-hal (31.0.1)

- **Source.** crates.io `wgpu-hal` 31.0.1 (gfx-rs/wgpu at c1581b33f57e9fa48a2fa9dcaa2f7d367abd4951, path `wgpu-hal`),
  copied whole as published.
- **Licence.** MIT OR Apache-2.0 (`LICENSE.MIT`, `LICENSE.APACHE`).
- **Theta's change.** One block in `src/metal/device.rs`, `compile_msl_library`. Metal libraries are compiled with
  IEEE math: `MTLMathMode::Safe` on macOS 15 and later, `setFastMathEnabled(false)` before that. Stock wgpu-hal leaves
  Metal's default, fast math, and has no setting to change it. Only the Metal backend is affected.
  `THETA_WGPU_MATH=fast` gives the stock behaviour and `THETA_WGPU_MATH=relaxed` gives `MTLMathMode::Relaxed`, for A/B
  runs.
- **Why.** Under fast math, the portable kernel's last-iterate (low_memory) turn drifted to exploitability 0.493
  against the CPU's 0.145. With IEEE math it gives 0.143, the native Metal kernels' answers, at a cost of 1-4 % speed
  (results/gpu_wgpu_vs_metal_2026-12-20). The native Metal kernels already call `setFastMathEnabled(false)`.
- **Why a copy and not a rewrite.** The setting sits inside wgpu-hal's private shader compile. No public API reaches
  it, and the alternative (MSL passthrough shaders) would mean re-implementing wgpu's binding layout for Metal.
- **Upstream.** A wgpu issue or PR that exposes the math mode (for example a field in `ShaderRuntimeChecks` or in the
  Metal backend options) is still to be filed. Once wgpu ships one, delete this folder and the `[patch.crates-io]` entry.
- **Upgrading wgpu.** Copy the new wgpu-hal release here, apply the same block, and keep the version in step with
  `wgpu` in `crates/theta-postflop/Cargo.toml`. Otherwise Cargo ignores the patch and warns.
