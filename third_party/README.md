# third_party: outside code Theta builds with a change

Each folder is a copy of an outside crate with a small change Theta needs and the upstream crate does not offer yet.
Cargo uses the copy through `[patch.crates-io]` in the workspace `Cargo.toml`. The folders keep their own licence
files, and every copy is listed in `NOTICE`. Unlike `vendor/` (read-only reference clones, never built), these are
part of Theta's build and are committed. Edit only the lines marked as Theta's change.

## wgpu-hal (31.0.1): removed 2026-12-22

A copy of `wgpu-hal` 31.0.1 lived here from 2026-12-20, with one change: Metal libraries compiled with IEEE math
instead of fast math (under fast math the hand-written WGSL kernel's low_memory turn drifted to exploitability 0.493
against the CPU's 0.145 on wgpu's Metal backend; results/gpu_wgpu_fixes_2026-12-20, gpu_wgpu_vs_metal_2026-12-20).
Only that kernel used wgpu 31, so the copy and its `[patch.crates-io]` entry went with it when it was retired
(2026-12-22). CubeCL uses its own wgpu (30) unpatched, on Linux and Windows only (2026-12-24); on the Mac its native Metal runtime, or the native Metal kernel,
is the path. No folder is here now.

`GTOpen-LICENSE-2.0.txt`: the licence of GTOpen (github.com/MatthewPDingle/GTOpen), whose methods Theta follows for showdowns of four players and from whose code `three_way.rs`, `by_order.rs` and a part of `pairs.rs` are made (`NOTICE`).
