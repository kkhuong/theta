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
pub(crate) mod betting_rules;
pub mod bunching;
#[cfg(test)]
mod bunching_spots;
/// When a solve checks its exploitability (the plain spacing as a grid, checks before the predicted target left out).
pub mod check_timing;
pub mod deals;
/// Convergence read from a solve's exploitability checks; the spike guard of the last-iterate modes.
pub mod convergence;
pub mod estimate;
/// What a GPU run holds in memory, before it is started.
pub mod gpu_commands;
pub mod gpu_need;
/// 8-bit regrets of the compact storage's river decisions (`tree::build_compact`).
pub mod fp8;
/// EV, EQ and EQR of hands and ranges at a node (GTO Wizard's definitions).
pub mod eqr;
/// Exploit view, trust levels, the least-exploitable fit.
pub mod exploit;
pub mod payoff;
/// An independent, deliberately slow reference solver the fast walks are checked against (tests and the `reference` feature).
#[cfg(any(test, feature = "reference"))]
pub mod reference;
/// The 3-player mode (2 to 4 players; was theta-multiway, refactor phase 2).
pub mod multiway;
/// What a spot is built from, and its game.
pub mod inputs;
/// How many raises a street can hold.
pub mod raises;
/// One 2-way flop with postflop and check-down EVs per hand, for theta-preflop's equity realization.
pub mod realize;
/// The device of the label and realization flop solves (the shared decision, classes label/ and realize/).
pub mod flop_device;
pub mod realize3;
/// The one solve-and-stop loop.
pub mod run;
/// The compact storage's shared river subtrees: one shape per river deal, each card's rows.
pub mod rivers;
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu;
/// Commits Metal command buffers and waits for them, their status and error checked (the only place that does).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub(crate) mod gpu_submit;
/// A failed GPU step never passes for one that ran: the proof-of-work marks, and injected failures for the tests.
/// Built with every kernel family: Metal and CubeCL.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub mod gpu_fault;
/// The split terminal sums' acceptance test (a hand whose compatible mass turns tiny inside the tree), every GPU kernel.
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod df_accept_tests;
/// Subtree-major Metal kernel (a depth-first walk per threadgroup; ROADMAP item 4).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu_subtree;
/// When the GPU kernels last changed speed enough to move `auto`'s choices. In the tuning file's fingerprint: a CPU / GPU
/// measurement made with older kernels is taken again (2026-12-24: results/gpu_speed_2026-12-24; 2026-12-25: 16-bit trees are suit-reduced and suited
/// boards wait less, results/sixteen_bit_reduced_2026-12-25: that also changes the size, and so the class, of a suited 16-bit spot).
pub const GPU_SPEED_SINCE: &str = "2026-12-25";

pub mod dead_rivers;
/// Which kernel runs a `device: "gpu"` solve: on macOS the Metal subtree kernel, else the breadth-first fallback, and
/// why; elsewhere the CubeCL kernel (feature `gpu-cubecl`).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub mod gpu_kernel;
/// The shared test harness of the GPU routes (`each_device`): every kernel here against the CPU.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub mod each_device;
/// `device: "both"`: the subtree kernel's units split between the GPU and the CPU each pass.
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu_split;
/// What nodelocks a game holds.
pub mod locks;
/// The subtree-major kernel's host side (the cut into units, the sweep layouts), shared by the Metal and CubeCL kernels.
#[cfg(any(feature = "gpu", feature = "gpu-cubecl"))]
pub mod subtree_plan;
/// The subtree kernel written once in CubeCL (feature `gpu-cubecl`): the GPU path off macOS (results/gpu_cubecl_2026-12-20).
#[cfg(feature = "gpu-cubecl")]
// `let mut x = 0` before the branches that set it: a `#[cube]` function has no uninitialised variables.
#[allow(unused_assignments)]
pub mod gpu_cubecl;
/// What a device's double-float arithmetic must return (sums and products), shared by the GPU backends.
#[cfg(any(feature = "gpu", feature = "gpu-cubecl", test))]
pub mod gpu_df_check;
/// Double-float arithmetic for CubeCL kernels (feature `gpu-cubecl`; the Metal twin is `gpu_df.metal`).
#[cfg(feature = "gpu-cubecl")]
pub mod gpu_df_cube;
/// The 3-player kernels in CubeCL (feature `gpu-cubecl`) over the native Metal 3-way solver's host plan (2026-12-21).
#[cfg(feature = "gpu-cubecl")]
pub mod gpu_multiway_cubecl;
/// Tests: one iteration of a GPU kernel against the CPU's from the same state (2026-12-24).
#[cfg(test)]
pub(crate) mod gpu_step_check;
/// Node locks on the GPU kernels against the CPU (Metal, CubeCL; 2026-12-21).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod gpu_lock_tests;
/// Strategy sums below pruned subtrees on the GPU kernels against the CPU (2026-12-23).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod gpu_unreached_tests;
/// Tests: the shared GPU-vs-CPU comparison (every kernel against a CPU solve, gaps per class; 2026-12-21).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) mod gpu_check;
/// Tests: the Metal kernels' sources, read as text on every machine (2026-12-25).
#[cfg(test)]
mod metal_source_tests;
/// The 3-player GPU solve's host plan, backend-free (flattening, tables, pass order; Metal and CubeCL; 2026-12-21).
pub mod gpu_multiway_route;
pub mod gpu_multiway_plan;
/// 3-player postflop DCFR on Metal (results/gpu_3way_2026-12-21; ICM, bounties, FGS: results/3way_icm_gpu_2026-12-24).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu_multiway;
/// Tests: the 3-way GPU kernels against the CPU engine (every terminal, solves), backend-agnostic (Metal, CubeCL).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) mod gpu_multiway_check;
/// Tests: dead-card rivers (`tree::IDENTITY_PAIR` mirrors) on every GPU kernel against the CPU (2026-12-23).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) mod gpu_dead_rivers_tests;
/// Tests: payoffs, dead-card rivers, reduced suits, nodelocks and storages together on every GPU kernel (2026-12-24).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod gpu_feature_pairs_tests;
/// Tests: the same kernels under payoffs that are not chip EV (ICM, tournament ICM, bounties, any).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) mod gpu_multiway_pays;
/// Tests: injected GPU failures on every kernel (`gpu_fault`; 2026-12-21).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod gpu_fault_tests;
pub mod kernel;
pub mod method;
pub mod line;
pub mod lock_error;
pub mod other_game;
pub mod unbeaten;
pub mod decision_numbers;
pub mod file_words;
pub mod save;
/// The settled-root check: a solve's first decisions have stopped moving (reports, Play reviews).
pub mod settle;
pub mod simd;
pub mod solver;
pub(crate) mod street;
pub mod street_sizes;
pub mod tree;
pub mod tree_error;
/// What each solver can do: one list for the kernels, theta-study and theta-api.
pub mod support;
#[cfg(test)]
mod support_tests;
/// Suit twins: what a reduced tree reads through a suit swap, checked by whoever reads it.
pub(crate) mod twins;
#[cfg(test)]
extern crate self as theta_postflop;
/// A 2-way game solved by the loop, as the tests in `tests/` do.
#[cfg(test)]
#[path = "../tests/common/two_way.rs"]
mod two_way;
#[cfg(test)]
mod twins_tests;
/// Tests: a player without reach, on the fast walk and on the f64 one.
#[cfg(test)]
mod zero_opponent_reach_tests;
/// Warm start from a coarse solve: a lighter tree's regrets and strategy sums mapped onto the full tree.
pub mod warm;

// The foundations, from theta-cards (refactor phase 1), under the paths this crate and its users had.
pub use theta_cards::{cards, iso, pots};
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

/// The GPU tests' bar for a GPU answer against the CPU's (`gpu`, `gpu_subtree`), f32 with sums: after the
/// same iterations, exploitability and both EVs within 0.2 % of the pot.
#[cfg(all(
    test,
    any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")
))]
pub(crate) fn gpu_answer_agrees(gpu: &Game, cpu: &Game) -> Result<String, theta_runtime::error::Error> {
    let (eg, ec) = (gpu.exploitability_fast().0, cpu.exploitability_fast().0);
    let (vg, vc) = (gpu.ev_fast(), cpu.ev_fast());
    let pot = cpu.cfg.pot;
    let what = format!("exploitability {eg:.5} vs {ec:.5}, EV {vg:?} vs {vc:?}");
    if (eg - ec).abs() < 2e-3 * pot && (0..2).all(|p| (vg[p] - vc[p]).abs() < 2e-3 * pot) {
        Ok(what)
    } else {
        Err(theta_runtime::error::Error::new(what))
    }
}

/// The last iterate (DCFR+, no sums): its path forks at an exact tie f32 breaks and then oscillates on its own (on
/// KsKd5h the retired wgpu kernel's full tree measured 2.9x the CPU's exploitability at iteration 800 and the CPU itself
/// jumped from 0.0056 to 0.0204 % pot between 1200 and 1600).
/// So the bar is on the best of the checkpoints 400, 500, ..., 800 (`step(game, n)` runs n more iterations and leaves
/// the game readable): the GPU's best within 1.5x the CPU's best plus 0.02 % of the pot. Returns (best, last).
#[cfg(all(test, feature = "gpu", target_os = "macos"))]
pub(crate) fn li_best(game: &mut Game, mut step: impl FnMut(&mut Game, u32)) -> (f64, f64) {
    step(game, 400);
    let mut best = f64::INFINITY;
    let mut last = 0.0;
    for k in 0..5 {
        if k > 0 {
            step(game, 100);
        }
        last = game.exploitability_fast().0;
        best = best.min(last);
    }
    (best, last)
}

// (For theta-api and theta-study, until they have `Error`: see theta-runtime's error/bridge.rs.)
theta_runtime::as_text!(deals::NoDeal, lock_error::LockError, multiway::tree::NoLine, other_game::OtherGame, tree::NoNode, tree_error::TreeError);
