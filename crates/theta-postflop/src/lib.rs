//! theta's exact postflop engine for 2 and 3 players (see the README). Pio compatibility (UPI, `.cfr`,
//! PioSOLVER's own walks) is theta-pio, on top of this crate.

/// The solver's memory: theta's arenas (`arena.rs`, `unsafe`, safety/unsafe_sites.toml) and their safe variant
/// (`arena_checked.rs`); `arena` is the first, or the second with the `checked-kernels` feature.
#[path = "arena.rs"]
pub mod arena_fast;
pub mod arena_checked;
#[cfg(not(feature = "checked-kernels"))]
pub use arena_fast as arena;
#[cfg(feature = "checked-kernels")]
pub use arena_checked as arena;
pub mod bunching;
/// Convergence read from a solve's exploitability checks; the spike guard of the last-iterate modes.
pub mod convergence;
pub mod estimate;
/// 8-bit regrets of the compact storage's river decisions (`tree::build_compact`).
pub mod fp8;
/// EV, EQ and EQR of hands and ranges at a node (GTO Wizard's definitions).
pub mod eqr;
/// Exploit view, trust levels, the WHY split by kind of hand, the least-exploitable fit (was in theta-api).
pub mod exploit;
pub mod payoff;
/// The 3-player mode (2 to 4 players; was theta-multiway, refactor phase 2).
pub mod multiway;
/// One heads-up flop with postflop and check-down EVs per hand, for theta-preflop's equity realization.
pub mod realize;
/// The compact storage's shared river subtrees: one shape per river deal, each card's rows.
pub mod rivers;
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu;
/// Subtree-major Metal kernel (a depth-first walk per threadgroup; ROADMAP item 4).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu_subtree;
/// Which kernel runs a `device: "gpu"` solve: on macOS the Metal subtree kernel, else the breadth-first fallback, and
/// why; elsewhere the CubeCL kernel (feature `gpu-cubecl`), or the hand-written WGSL kernel (`gpu-wgpu`,
/// `THETA_GPU_KERNEL=wgsl`).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl"))]
pub mod gpu_kernel;
/// `device: "both"`: the subtree kernel's units split between the GPU and the CPU each pass.
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu_split;
/// CUDA / HIP runtime layer for Linux and Windows GPUs (feature `gpu-rt`; untested on hardware).
#[cfg(feature = "gpu-rt")]
pub mod gpu_rt;
/// The subtree-major kernel's host side (the cut into units, the sweep layouts), shared by the Metal and wgpu kernels.
#[cfg(any(feature = "gpu", feature = "gpu-wgpu", feature = "gpu-cubecl"))]
pub mod subtree_plan;
/// The subtree-major DCFR kernel on any GPU through wgpu (feature `gpu-wgpu`; Vulkan, DX12, Metal).
#[cfg(feature = "gpu-wgpu")]
pub mod gpu_wgpu;
/// The subtree kernel written once in CubeCL (feature `gpu-cubecl`): the GPU path off macOS (results/gpu_cubecl_2026-12-20).
#[cfg(feature = "gpu-cubecl")]
pub mod gpu_cubecl;
pub mod kernel;
pub mod save;
/// The settled-root check: a solve's first decisions have stopped moving (reports, Play reviews).
pub mod settle;
pub mod simd;
pub mod solver;
pub mod tree;
/// Warm start from a coarse solve: a lighter tree's regrets and strategy sums mapped onto the full tree.
pub mod warm;

// The foundations, from theta-cards (refactor phase 1), under the paths this crate and its users had.
pub use theta_cards::{cards, iso};
/// The evaluator (theta-cards). Pio's river showdown order on top of it is theta-pio's (`river_order`).
pub mod eval {
    pub use theta_cards::eval::*;
}
/// Ranges: theta-cards' combo range (`ComboRange`, here `Range`) and the 13x13 grid order.
pub mod range {
    pub use theta_cards::combo_range::*;
    pub use theta_cards::combo_range::ComboRange as Range;
}

pub use solver::Game;
pub use tree::{Action, Node, StreetSizes, TreeConfig, IP, OOP};
